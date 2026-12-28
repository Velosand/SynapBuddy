use super::{BlockView, Target};
use crate::design::{Theme, button, row, tr};
use gpui::{
    Bounds, Context, CursorStyle, Div, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    PathBuilder, Pixels, Point, Window, canvas, div, fill, point, prelude::*, px, relative, rgb,
    size,
};
use synapbuddy_core::rich::{Board, Body, Card, Stroke};
use uuid::Uuid;

const CARD_W: f32 = 0.30;
const CARD_H: f32 = 0.25;
const HEIGHT: f32 = 288.;
const INKS: [u32; 5] = [0x7756e8, 0x188ed8, 0x169d81, 0xda5b79, 0xe59a33];

fn normalized(bounds: Bounds<Pixels>, pos: Point<Pixels>) -> [f32; 2] {
    let delta = pos - bounds.origin;
    [
        (delta.x / bounds.size.width.max(px(1.))).clamp(0., 1.),
        (delta.y / bounds.size.height.max(px(1.))).clamp(0., 1.),
    ]
}

fn project(bounds: Bounds<Pixels>, x: f32, y: f32) -> Point<Pixels> {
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

fn paint_strokes(strokes: &[Stroke], bounds: Bounds<Pixels>, window: &mut Window) {
    for stroke in strokes {
        let Some(([x, y], rest)) = stroke.points.split_first() else {
            continue;
        };
        let color = rgb(stroke.rgb().expect("validated color"));
        let start = project(bounds, *x, *y);
        let width = px(stroke.width);
        if rest.is_empty() {
            let d = width * 0.5;
            window.paint_quad(
                fill(Bounds::new(start - point(d, d), size(width, width)), color).corner_radii(d),
            );
        } else {
            let mut path = PathBuilder::stroke(width);
            path.move_to(start);
            for &[x, y] in rest {
                path.line_to(project(bounds, x, y));
            }
            if let Ok(path) = path.build() {
                window.paint_path(path, color);
            }
        }
    }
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
    fn panel(&self, t: &Theme, cx: &mut Context<Self>) -> Div {
        let parent = cx.entity();
        let dims = self.surface.clone();
        let (grid, accent) = (t.border, t.accent);
        div()
            .relative()
            .w_full()
            .h(px(HEIGHT))
            .overflow_hidden()
            .on_mouse_move(cx.listener(Self::pointer_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::pointer_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::pointer_up))
            .child(
                canvas(
                    |_, _, _| (),
                    move |area, _, window, cx| {
                        dims.set(area);
                        for ix in 0..(area.size.width.as_f32() / 22.) as usize {
                            for iy in 0..(area.size.height.as_f32() / 22.) as usize {
                                let pos = area.origin
                                    + point(px(11. + ix as f32 * 22.), px(11. + iy as f32 * 22.));
                                window.paint_quad(fill(
                                    Bounds::new(pos, size(px(1.5), px(1.5))),
                                    rgb(grid),
                                ));
                            }
                        }
                        if let Some(asset) = parent.read(cx).asset.as_ref() {
                            match &asset.body {
                                Body::Drawing { strokes } => paint_strokes(strokes, area, window),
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
            return;
        };
        if !e.dragging() {
            return;
        }
        let Some(asset) = &mut self.asset else { return };
        let bounds = self.surface.get();
        match (&mut asset.body, &before.body) {
            (Body::Drawing { strokes }, _) => {
                let Some(stroke) = strokes.last_mut() else {
                    return;
                };
                let next = normalized(bounds, e.position);
                if stroke.points.last() != Some(&next) {
                    stroke.points.push(next);
                }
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

    fn pointer_up(&mut self, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        // A gesture is one undo step and one disk write, regardless of pointer frequency.
        if let Some((_, before)) = self.drag.take() {
            self.save(before, cx);
        }
    }

    pub(super) fn drawing(
        &self,
        strokes: &[Stroke],
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> (Div, Div) {
        let mut tools = row().min_h(px(t.ui_size + 18.));
        for (i, color) in [t.accent, t.ink].into_iter().chain(INKS).enumerate() {
            tools = tools.child(
                row()
                    .id(("ink", i))
                    .size(px(24.))
                    .justify_center()
                    .rounded_full()
                    .aria_label(format!("#{color:06X}"))
                    .cursor_pointer()
                    .when(self.ink == color, |s| s.border_1().border_color(rgb(t.ink)))
                    .child(div().size(px(16.)).rounded_full().bg(rgb(color)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.ink = color;
                        cx.notify();
                    })),
            );
        }
        if !strokes.is_empty() {
            tools = tools.child(
                button("clear", tr(cx, "block-clear"), t).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.change(cx, |body| {
                            if let Body::Drawing { strokes } = body {
                                strokes.clear();
                            }
                        })
                    },
                )),
            );
        }
        let panel = self
            .panel(t, cx)
            .cursor(CursorStyle::Crosshair)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &MouseDownEvent, _, cx| {
                    let Some(asset) = &mut this.asset else { return };
                    this.drag = Some((e.position, asset.clone()));
                    if let Body::Drawing { strokes } = &mut asset.body {
                        strokes.push(Stroke {
                            id: Uuid::new_v4(),
                            color: format!("#{:06X}", this.ink),
                            width: 3.,
                            points: vec![normalized(this.surface.get(), e.position)],
                        });
                        cx.notify();
                    }
                }),
            );
        (tools, panel)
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
