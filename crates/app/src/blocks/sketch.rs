//! Pointer gestures are previews until release. All tools operate on the same
//! ordered list, including freehand strokes from the original drawing format.
mod geometry;
use super::{BlockView, Target, surface::normalized};
use crate::design::{Theme, button, control, icon, row, theme, tr};
pub(super) use geometry::paint;
use gpui::{
    Bounds, Context, CursorStyle, Div, FocusHandle, KeyDownEvent, MouseButton, MouseDownEvent,
    Pixels, Point, Stateful, Window, div, prelude::*, px, relative, rgb,
};
use synapbuddy_core::rich::{Body, Shape, Stroke};
use uuid::Uuid;

type Position = Point<Pixels>;
const INKS: [u32; 5] = [0x1680CC, 0x138A7B, 0xDC4679, 0xE98B26, 0x8B56EE];
const TOOLS: [(&str, Option<Shape>, &str); 8] = [
    ("sketch-select", None, "M5 3L20 13L13 14L10 21Z"),
    (
        "sketch-pen",
        Some(Shape::Pen),
        "M3 19C9 4 14 2 10 11S6 24 13 15S15 22 21 15",
    ),
    ("sketch-rectangle", Some(Shape::Rectangle), "M4 5H20V19H4Z"),
    (
        "sketch-ellipse",
        Some(Shape::Ellipse),
        "M21 12A9 8 0 1 1 3 12A9 8 0 1 1 21 12",
    ),
    (
        "sketch-diamond",
        Some(Shape::Diamond),
        "M12 2L22 12L12 22L2 12Z",
    ),
    ("sketch-line", Some(Shape::Line), "M4 20L20 4"),
    ("sketch-arrow", Some(Shape::Arrow), "M4 20L20 4M10 4H20V14"),
    (
        "sketch-label",
        Some(Shape::Text),
        "M5 8V4H19V8M12 4V20M8 20H16",
    ),
];

pub(super) struct Sketch {
    focus: FocusHandle,
    tool: Option<Shape>,
    // Until the first explicit pick, follow appearance changes for new strokes.
    ink: Option<u32>,
    width: f32,
    handle: Option<usize>,
}

impl Sketch {
    pub(super) fn new(cx: &mut Context<BlockView>) -> Self {
        Self {
            focus: cx.focus_handle(),
            tool: Some(Shape::Pen),
            ink: None,
            width: 3.,
            handle: None,
        }
    }

    pub(super) fn drag(
        &self,
        strokes: &mut [Stroke],
        start: &[Stroke],
        selected: Option<Uuid>,
        area: Bounds<Pixels>,
        origin: Position,
        pos: Position,
    ) {
        let next = normalized(area, pos);
        if let Some(shape) = self.tool {
            let Some(stroke) = strokes.last_mut() else {
                return;
            };
            if shape == Shape::Pen {
                if stroke.points.last() != Some(&next) {
                    stroke.points.push(next);
                }
            } else {
                stroke.points[1] = next;
            }
        } else if let Some(i) = start.iter().position(|s| Some(s.id) == selected) {
            let stroke = &mut strokes[i];
            if let Some(index) = self.handle {
                if !matches!(stroke.shape, Shape::Arrow | Shape::Line) {
                    let (lo, hi) = start[i].extents();
                    stroke.points[1 - index] = [lo, hi][1 - index];
                }
                stroke.points[index] = next;
            } else {
                let [x, y] = normalized(area, origin);
                stroke.points.clone_from(&start[i].points);
                stroke.translate([next[0] - x, next[1] - y]);
            }
        }
    }
}

use crate::design::Tooltip;

fn tool_button(key: &'static str, t: &Theme, cx: &Context<BlockView>) -> Stateful<Div> {
    let label = tr(cx, key);
    control(key, label.clone(), t)
        .size(px(t.ui_size + 18.))
        .px_0()
        .tooltip(move |_, cx| cx.new(|_| Tooltip(label.clone())).into())
}

impl BlockView {
    fn sketch_down(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.draft.is_some() || self.drag.is_some() {
            return;
        }
        self.sketch.focus.focus(window, cx);
        self.sketch.handle = None;
        let area = self.surface.get();
        let pos = normalized(area, e.position);
        let Some(asset) = &mut self.asset else {
            return;
        };
        let before = asset.clone();
        let Body::Drawing { strokes } = &mut asset.body else {
            return;
        };
        if let Some(shape) = self.sketch.tool {
            let id = Uuid::new_v4();
            let ink = self.sketch.ink.unwrap_or_else(|| theme(cx).accent);
            self.selected = None;
            let mut points = vec![pos];
            if shape != Shape::Pen {
                // A click without dragging creates a useful object.
                let offset = |v: f32, d: f32| if v + d > 1. { v - d } else { v + d };
                let dx = (120. / area.size.width.as_f32().max(1.)).min(0.45);
                let dy = if shape == Shape::Text { 0.15 } else { 0.25 };
                let end = [offset(pos[0], dx), offset(pos[1], dy)];
                if shape == Shape::Text {
                    self.sketch.tool = None;
                    self.start_edit(
                        Target::NewLabel {
                            points: [pos, end],
                            ink,
                            width: self.sketch.width,
                        },
                        window,
                        cx,
                    );
                    return;
                }
                points.push(end);
            }
            strokes.push(Stroke {
                id,
                text: String::new(),
                shape,
                points,
                width: self.sketch.width,
                color: format!("#{ink:06X}"),
            });
        } else {
            // Prefer a selected object's handles to any overlapping shapes.
            if let Some(s) = strokes
                .iter()
                .find(|s| Some(s.id) == self.selected && s.shape != Shape::Pen)
            {
                self.sketch.handle = geometry::handles(s, area).iter().position(|p| {
                    let d = *p - e.position;
                    d.x.as_f32().abs() < 9. && d.y.as_f32().abs() < 9.
                });
            }
            if self.sketch.handle.is_none() {
                let Some(stroke) = strokes
                    .iter()
                    .rev()
                    .find(|s| geometry::hit(s, area, e.position))
                else {
                    self.selected = None;
                    cx.notify();
                    return;
                };
                self.selected = Some(stroke.id);
                self.sketch.ink = stroke.rgb();
                self.sketch.width = stroke.width;
                if stroke.shape == Shape::Text && e.click_count >= 2 {
                    let id = stroke.id;
                    self.start_edit(Target::Label(id), window, cx);
                    return;
                }
            }
        }
        self.drag = Some((e.position, before));
        cx.notify();
    }

    fn remove_selection(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.selected.take() else {
            return;
        };
        self.change(cx, |body| {
            if let Body::Drawing { strokes } = body {
                strokes.retain(|s| s.id != id);
            }
        });
    }

    fn sketch_key(&mut self, e: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.draft.is_some() {
            return;
        }
        let mods = e.keystroke.modifiers;
        match e.keystroke.key.as_str() {
            "escape" => {
                if let Some((_, before)) = self.drag.take() {
                    self.asset = Some(before);
                }
                self.sketch.tool = None;
                self.selected = None;
                cx.notify();
            }
            _ if self.drag.is_some() => return,
            "delete" | "backspace" => self.remove_selection(cx),
            "z" if mods.secondary(cx) => self.history(mods.shift, cx),
            "y" if mods.secondary(cx) => self.history(true, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    fn update_selected(&mut self, cx: &mut Context<Self>, edit: impl FnOnce(&mut Stroke)) {
        let Some(id) = self.selected else {
            cx.notify();
            return;
        };
        self.change(cx, |body| {
            if let Body::Drawing { strokes } = body
                && let Some(s) = strokes.iter_mut().find(|s| s.id == id)
            {
                edit(s);
            }
        });
    }

    pub(super) fn drawing(
        &self,
        strokes: &[Stroke],
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> (Div, Div) {
        let mut tools = row().min_h(px(t.ui_size + 18.));
        let mut shapes = row().flex_wrap().gap_1();
        for (key, tool, path) in TOOLS {
            let active = self.sketch.tool == tool;
            let svg = format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><path d="{path}" fill="none" stroke="black" stroke-width="1.85" stroke-linecap="round" stroke-linejoin="round"/></svg>"#
            );
            shapes = shapes.child(
                tool_button(key, t, cx)
                    .when(active, |s| s.bg(rgb(t.selected)))
                    .child(
                        gpui::svg()
                            .data(svg.as_bytes())
                            .size(px(19.))
                            .text_color(rgb(if active { t.accent } else { t.ink })),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.sketch.tool = tool;
                        this.selected = None;
                        this.sketch.focus.focus(window, cx);
                        cx.notify();
                    })),
            );
        }
        let mut history = row().gap_1();
        for (key, enabled, redo) in [
            ("undo", !self.undo.is_empty(), false),
            ("redo", !self.redo.is_empty(), true),
        ] {
            history = history.child(
                tool_button(key, t, cx)
                    .child(icon(key, t.muted))
                    .when(!enabled, |s| s.opacity(0.35).cursor_default())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.history(redo, cx);
                        this.sketch.focus.focus(window, cx);
                    })),
            );
        }
        let first = row()
            .w_full()
            .flex_wrap()
            .gap(px(t.gap))
            .justify_between()
            .child(shapes)
            .child(history);
        let mut palette = row().gap_1().flex_wrap();
        for (i, color) in [t.accent, t.ink].into_iter().chain(INKS).enumerate() {
            palette = palette.child(
                row()
                    .id(("ink", i))
                    .size(px(23.))
                    .rounded_full()
                    .justify_center()
                    .cursor_pointer()
                    .aria_label(format!("#{color:06X}"))
                    .when(self.sketch.ink.unwrap_or(t.accent) == color, |s| {
                        s.border_1().border_color(rgb(t.ink))
                    })
                    .child(div().size(px(16.)).rounded_full().bg(rgb(color)))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.sketch.ink = Some(color);
                        this.update_selected(cx, |s| s.color = format!("#{color:06X}"));
                        this.sketch.focus.focus(window, cx);
                    })),
            );
        }
        let mut weights = row().gap_1();
        for (key, width) in [
            ("sketch-thin", 1.5),
            ("sketch-medium", 3.),
            ("sketch-thick", 6.),
        ] {
            let selected = self.sketch.width == width;
            weights = weights.child(
                tool_button(key, t, cx)
                    .when(selected, |s| s.bg(rgb(t.selected)))
                    .child(
                        div()
                            .w(px(18.))
                            .h(px(width))
                            .rounded_full()
                            .bg(rgb(if selected { t.accent } else { t.muted })),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.sketch.width = width;
                        this.update_selected(cx, |s| s.width = width);
                        this.sketch.focus.focus(window, cx);
                    })),
            );
        }
        let mut actions = row().gap_1().flex_wrap();
        if let Some(id) = self.selected {
            if strokes.iter().any(|s| s.id == id && s.shape == Shape::Text) {
                actions = actions.child(button("edit-label", tr(cx, "block-edit"), t).on_click(
                    cx.listener(move |this, _, window, cx| {
                        this.start_edit(Target::Label(id), window, cx)
                    }),
                ));
            }
            actions = actions.child(
                button("remove", tr(cx, "block-remove"), t)
                    .text_color(rgb(t.danger))
                    .on_click(cx.listener(|this, _, _, cx| this.remove_selection(cx))),
            );
        } else {
            actions = actions.child(
                button("clear", tr(cx, "block-clear"), t)
                    .text_color(rgb(t.muted))
                    .when(strokes.is_empty(), |s| s.opacity(0.45).cursor_default())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.change(cx, |body| {
                            if let Body::Drawing { strokes } = body {
                                strokes.clear();
                            }
                        })
                    })),
            );
        }
        let second = row()
            .w_full()
            .flex_wrap()
            .gap(px(t.gap))
            .child(palette)
            .child(weights)
            .child(div().flex_1())
            .child(actions);
        tools = tools.child(first).child(second);
        let mut panel = self
            .panel(t, cx)
            .track_focus(&self.sketch.focus)
            .cursor(if self.sketch.tool.is_none() {
                CursorStyle::Arrow
            } else {
                CursorStyle::Crosshair
            })
            .on_key_down(cx.listener(Self::sketch_key))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::sketch_down));
        for label in strokes.iter().filter(|s| s.shape == Shape::Text) {
            let ([x, y], [u, v]) = label.extents();
            panel = panel.child(
                div()
                    .absolute()
                    .left(relative(x))
                    .top(relative(y))
                    .w(relative(u - x))
                    .h(relative(v - y))
                    .overflow_hidden()
                    .text_size(px(t.ui_size + label.width))
                    .text_color(rgb(label.rgb().expect("validated color")))
                    .child(label.text.clone()),
            );
        }
        (tools, panel)
    }
}
