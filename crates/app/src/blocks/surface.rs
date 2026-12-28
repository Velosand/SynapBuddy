use super::{BlockView, PAGE_HEIGHT, Target};
use crate::design::{Theme, button, row, tr};
use gpui::{
    Bounds, Context, CursorStyle, Div, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    PathBuilder, Pixels, Point, Window, canvas, div, fill, point, prelude::*, px, relative, rgb,
    size,
};
use synapbuddy_core::rich::{Asset, Board, Body, Card};
use uuid::Uuid;

const CARD_W: f32 = 0.30;
const CARD_H: f32 = 0.25;
const HEIGHT: f32 = 288.;
pub(super) fn normalized(bounds: Bounds<Pixels>, pos: Point<Pixels>) -> [f32; 2] {
    let delta = pos - bounds.origin;
    [
        (delta.x / bounds.size.width.max(px(1.))).clamp(0., 1.),
        (delta.y / bounds.size.height.max(px(1.))).clamp(0., 1.),
    ]
}

pub(super) fn project(bounds: Bounds<Pixels>, x: f32, y: f32) -> Point<Pixels> {
    bounds.origin + point(bounds.size.width * x, bounds.size.height * y)
}

#[test]
fn point_coordinates_are_independent_of_scroll_offset_and_panel_size() {
    let area = Bounds::new(point(px(84.), px(-40.)), size(px(600.), px(280.)));
    assert_eq!(normalized(area, point(px(234.), px(100.))), [0.25, 0.5]);
    assert_eq!(normalized(area, point(px(24.), px(400.))), [0., 1.]);
    let resized = Bounds::new(point(px(10.), px(20.)), size(px(200.), px(280.)));
    assert_eq!(project(resized, 0.25, 0.5), point(px(60.), px(160.)));
}

fn paint_links(board: &Board, bounds: Bounds<Pixels>, color: u32, window: &mut Window) {
    let center = |id| {
        let c = board.cards.iter().find(|c| c.id == id)?;
        Some(project(
            bounds,
            c.x * (1. - CARD_W) + CARD_W / 2.,
            c.y * (1. - CARD_H) + CARD_H / 2.,
        ))
    };
    for &[a, b] in &board.links {
        if let (Some(a), Some(b)) = (center(a), center(b)) {
            let mut path = PathBuilder::stroke(px(2.));
            path.move_to(a);
            path.line_to(b);
            if let Ok(path) = path.build() {
                window.paint_path(path, rgb(color));
            }
        }
    }
}

impl BlockView {
    pub(super) fn panel(&self, t: &Theme, cx: &mut Context<Self>) -> Div {
        let parent = cx.entity();
        let dims = self.surface.clone();
        let (grid, accent) = (t.border, t.accent);
        let page = self.sketch.page;
        let interactive = page != Some(false);
        div()
            .relative()
            .w_full()
            .map(|s| {
                if page.is_some() {
                    s.h_full()
                } else {
                    s.h(px(HEIGHT))
                }
            })
            .overflow_hidden()
            .when(interactive, |s| {
                s.on_mouse_move(cx.listener(Self::pointer_move))
                    .on_mouse_up(MouseButton::Left, cx.listener(Self::pointer_up))
                    .on_mouse_up_out(MouseButton::Left, cx.listener(Self::pointer_up))
            })
            .child(
                canvas(
                    |_, _, _| (),
                    move |area, _, window, cx| {
                        let mut geometry = area;
                        if page.is_some() {
                            geometry.size.height = px(PAGE_HEIGHT);
                        }
                        if dims.replace(geometry).size != geometry.size
                            && let Some(Asset {
                                body: Body::Drawing { strokes },
                                ..
                            }) = parent.read(cx).asset.as_ref()
                            && strokes.iter().any(|s| s.bindings != [None; 2])
                        {
                            let view = parent.downgrade();
                            window.on_next_frame(move |_, cx| {
                                let _ = view.update(cx, |v, cx| {
                                    if let Some(Asset {
                                        body: Body::Drawing { strokes },
                                        ..
                                    }) = &mut v.asset
                                    {
                                        super::sketch::sync(strokes, v.surface.get());
                                        cx.notify();
                                    }
                                });
                            });
                        }
                        if page.is_none() {
                            for ix in 0..(area.size.width.as_f32() / 22.) as usize {
                                for iy in 0..(area.size.height.as_f32() / 22.) as usize {
                                    let pos = area.origin
                                        + point(
                                            px(11. + ix as f32 * 22.),
                                            px(11. + iy as f32 * 22.),
                                        );
                                    window.paint_quad(fill(
                                        Bounds::new(pos, size(px(1.5), px(1.5))),
                                        rgb(grid),
                                    ));
                                }
                            }
                        }
                        if let Some(asset) = parent.read(cx).asset.as_ref() {
                            match &asset.body {
                                Body::Drawing { strokes } => super::sketch::paint(
                                    strokes,
                                    if interactive {
                                        parent.read(cx).selected
                                    } else {
                                        None
                                    },
                                    parent.read(cx).drag.is_some(),
                                    geometry,
                                    accent,
                                    window,
                                ),
                                Body::Canvas(board) => paint_links(board, area, accent, window),
                                _ => {}
                            }
                        }
                    },
                )
                .absolute()
                .inset_0(),
            )
    }

    fn pointer_move(&mut self, e: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some((origin, before)) = &self.drag else {
            self.hover_sketch(e.position, cx);
            return;
        };
        if !e.dragging() {
            return;
        }
        let Some(asset) = &mut self.asset else { return };
        let bounds = self.surface.get();
        match (&mut asset.body, &before.body) {
            (Body::Drawing { strokes }, Body::Drawing { strokes: start }) => {
                self.sketch
                    .drag(strokes, start, self.selected, bounds, *origin, e);
                super::sketch::sync(strokes, bounds);
            }
            (Body::Canvas(board), Body::Canvas(start)) => {
                let Some(index) = board.cards.iter().position(|c| Some(c.id) == self.selected)
                else {
                    return;
                };
                let delta = e.position - *origin;
                let dx = delta.x / (bounds.size.width * (1. - CARD_W)).max(px(1.));
                let dy = delta.y / (bounds.size.height * (1. - CARD_H)).max(px(1.));
                let card = &mut board.cards[index];
                card.x = (start.cards[index].x + dx).clamp(0., 1.);
                card.y = (start.cards[index].y + dy).clamp(0., 1.);
            }
            _ => return,
        }
        cx.notify();
    }

    fn pointer_up(&mut self, event: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        // A gesture is one undo step and one disk write, regardless of pointer frequency.
        if let Some((origin, before)) = self.drag.take() {
            if let Some(Asset {
                body: Body::Drawing { strokes },
                ..
            }) = &self.asset
                && self.sketch.should_select()
            {
                let d = event.position - origin;
                if d.x.as_f32().hypot(d.y.as_f32()) < 3.
                    || strokes.last().is_some_and(|s| s.points[0] == s.points[1])
                {
                    self.asset = Some(before);
                    cx.notify();
                    return;
                }
                self.selected = strokes.last().map(|s| s.id);
                self.sketch.after_draw();
            }
            self.hover_sketch(event.position, cx);
            self.save(before, cx);
        }
    }

    fn select_card(
        &mut self,
        id: Uuid,
        e: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.draft.is_some() {
            return;
        }
        if self.linking
            && let Some(from) = self.selected
        {
            self.linking = false;
            self.change(cx, |body| {
                if let Body::Canvas(board) = body {
                    board.toggle_link(from, id);
                }
            });
            return;
        }
        self.selected = Some(id);
        if e.click_count == 2 {
            self.start_edit(Target::Card(id), window, cx);
        } else if let Some(asset) = &self.asset {
            self.drag = Some((e.position, asset.clone()));
        }
        cx.notify();
    }

    pub(super) fn board(&self, board: &Board, t: &Theme, cx: &mut Context<Self>) -> (Div, Div) {
        let add = button("add-card", tr(cx, "block-add-card"), t).on_click(cx.listener(
            |this, _, _, cx| {
                let id = Uuid::new_v4();
                let text = tr(cx, "block-new-card");
                this.selected = Some(id);
                this.linking = false;
                this.change(cx, |body| {
                    if let Body::Canvas(board) = body {
                        let n = board.cards.len() as f32;
                        board.cards.push(Card {
                            id,
                            text,
                            x: 0.03 + (n % 3.) * 0.47,
                            y: 0.03 + ((n / 3.).floor() % 3.) * 0.47,
                        });
                    }
                });
            },
        ));
        let mut tools = row().child(add);
        if self.linking {
            tools = tools
                .child(
                    button("cancel-link", tr(cx, "block-cancel"), t).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.linking = false;
                            cx.notify();
                        },
                    )),
                )
                .child(
                    div()
                        .text_color(rgb(t.muted))
                        .child(tr(cx, "block-connect-hint")),
                );
        } else if let Some(id) = self.selected {
            tools = tools
                .child(
                    button("edit", tr(cx, "block-edit"), t).on_click(cx.listener(
                        move |this, _, window, cx| this.start_edit(Target::Card(id), window, cx),
                    )),
                )
                .when(board.cards.len() > 1, |s| {
                    s.child(
                        button("connect", tr(cx, "block-link"), t).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.linking = true;
                                cx.notify();
                            },
                        )),
                    )
                })
                .child(
                    button("remove", tr(cx, "block-remove"), t)
                        .text_color(rgb(t.danger))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.selected = None;
                            this.change(cx, |body| {
                                if let Body::Canvas(board) = body {
                                    board.remove(id);
                                }
                            });
                        })),
                );
        }
        let mut panel = self.panel(t, cx);
        for card in &board.cards {
            let id = card.id;
            let selected = Some(id) == self.selected;
            panel = panel.child(
                div()
                    .absolute()
                    .left(relative(card.x * (1. - CARD_W)))
                    .top(relative(card.y * (1. - CARD_H)))
                    .w(relative(CARD_W))
                    .h(relative(CARD_H))
                    .bg(rgb(if selected { t.selected } else { t.raised }))
                    .border_1()
                    .border_color(rgb(if selected { t.accent } else { t.border }))
                    .rounded(px(t.radius))
                    .shadow_sm()
                    .pt(px(t.gap))
                    .px(px(t.gap))
                    .overflow_hidden()
                    .cursor(if self.linking {
                        CursorStyle::PointingHand
                    } else {
                        CursorStyle::OpenHand
                    })
                    .child(card.text.clone())
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, e, window, cx| {
                            this.select_card(id, e, window, cx);
                        }),
                    ),
            );
        }
        (tools, panel)
    }
}
