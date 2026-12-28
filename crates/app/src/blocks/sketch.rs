//! Pointer gestures are previews until release. All tools operate on the same
//! ordered list, including freehand strokes from the original drawing format.
mod geometry;
use super::{BlockView, PAGE_HEIGHT, Target, surface::normalized};
use crate::design::{Theme, button, column, control, icon, row, theme, tr};
pub(super) use geometry::{paint, sync};
use gpui::{
    Bounds, Context, CursorStyle, Div, FocusHandle, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, Pixels, Point, Stateful, Window, div, prelude::*, px, relative, rgb,
};
use synapbuddy_core::rich::{Body, Shape, Stroke, StrokeStyle};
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
    pub(super) focus: FocusHandle,
    pub(super) page: Option<bool>,
    pub(super) style: StrokeStyle,
    tool: Option<Shape>,
    // Until the first explicit pick, follow appearance changes for new strokes.
    pub(super) ink: Option<u32>,
    width: f32,
    handle: Option<usize>,
    cursor: CursorStyle,
}

impl Sketch {
    pub(super) fn new(cx: &mut Context<BlockView>) -> Self {
        Self {
            focus: cx.focus_handle(),
            page: None,
            style: Default::default(),
            tool: Some(Shape::Pen),
            ink: None,
            width: 3.,
            handle: None,
            cursor: CursorStyle::Arrow,
        }
    }

    pub(super) fn should_select(&self) -> bool {
        self.tool.is_some_and(|s| s != Shape::Pen)
    }
    pub(super) fn after_draw(&mut self) {
        self.tool = None;
        self.handle = None;
    }

    pub(super) fn drag(
        &self,
        strokes: &mut [Stroke],
        start: &[Stroke],
        selected: Option<Uuid>,
        area: Bounds<Pixels>,
        origin: Position,
        event: &MouseMoveEvent,
    ) {
        let pos = event.position;
        let mut next = normalized(area, pos);
        if let Some(shape) = self.tool {
            let Some(stroke) = strokes.last_mut() else {
                return;
            };
            if shape == Shape::Pen {
                if stroke.points.last() != Some(&next) {
                    stroke.points.push(next);
                }
            } else {
                if event.modifiers.shift {
                    let d = pos - origin;
                    let (x, y) = (d.x.as_f32(), d.y.as_f32());
                    let (x, y) = if matches!(shape, Shape::Arrow | Shape::Line) {
                        let step = std::f32::consts::FRAC_PI_4;
                        let angle = (y.atan2(x) / step).round() * step;
                        let r = x.hypot(y);
                        (r * angle.cos(), r * angle.sin())
                    } else {
                        let r = x.abs().max(y.abs());
                        (x.signum() * r, y.signum() * r)
                    };
                    next = normalized(area, origin + gpui::point(px(x), px(y)));
                }
                stroke.points[1] = next;
                if stroke.connector() {
                    stroke.bindings[1] = None;
                    let free = event.modifiers.control || event.modifiers.platform;
                    geometry::attach(stroke, 0, start, area, origin, true, free);
                    geometry::attach(stroke, 1, start, area, pos, true, free);
                }
            }
        } else if let Some(i) = start.iter().position(|s| Some(s.id) == selected) {
            let stroke = &mut strokes[i];
            if let Some(index) = self.handle {
                geometry::transform(stroke, &start[i], area, index, pos);
                if stroke.connector() {
                    geometry::attach(
                        stroke,
                        index,
                        start,
                        area,
                        pos,
                        false,
                        event.modifiers.control || event.modifiers.platform,
                    );
                }
            } else {
                let [x, y] = normalized(area, origin);
                stroke.bindings = [None; 2];
                stroke.anchors = [None; 2];
                stroke.points.clone_from(&start[i].points);
                stroke.translate([next[0] - x, next[1] - y]);
            }
        }
    }
}

use crate::design::Tooltip;

// Both inline drawings and page layers store normalized positions. Defaults
// and keyboard nudges are specified in logical pixels, independent of the
// very different vertical spans of these surfaces.
fn default_endpoint(pos: [f32; 2], shape: Shape, size: gpui::Size<Pixels>) -> [f32; 2] {
    let offset = |v: f32, d: f32| if v + d > 1. { v - d } else { v + d };
    let dx = (120. / size.width.as_f32().max(1.)).min(0.45);
    let dy =
        ((if shape == Shape::Text { 44. } else { 90. }) / size.height.as_f32().max(1.)).min(0.45);
    [offset(pos[0], dx), offset(pos[1], dy)]
}

fn nudge(size: gpui::Size<Pixels>, key: &str, amount: f32) -> [f32; 2] {
    let dx = amount / size.width.as_f32().max(1.);
    let dy = amount / size.height.as_f32().max(1.);
    match key {
        "left" => [-dx, 0.],
        "right" => [dx, 0.],
        "up" => [0., -dy],
        _ => [0., dy],
    }
}

fn tool_button(key: &'static str, t: &Theme, cx: &Context<BlockView>) -> Stateful<Div> {
    let label = tr(cx, key);
    control(key, label.clone(), t)
        .size(px(t.ui_size + 18.))
        .px_0()
        .tooltip(move |_, cx| cx.new(|_| Tooltip(label.clone())).into())
}

impl BlockView {
    pub(super) fn hover_sketch(&mut self, pos: Position, cx: &mut Context<Self>) {
        if self.sketch.tool.is_some() {
            return;
        }
        let area = self.surface.get();
        let selected = self.strokes().iter().find(|s| Some(s.id) == self.selected);
        let grip = selected.and_then(|s| geometry::grip(s, area, pos));
        let cursor = match grip {
            Some(8) => CursorStyle::Crosshair,
            Some(i) => {
                let s = selected.unwrap();
                let p = geometry::handles(s, area)[i];
                let (lo, hi) = s.extents();
                let d =
                    p - super::surface::project(area, (lo[0] + hi[0]) / 2., (lo[1] + hi[1]) / 2.);
                match ((d.y.as_f32().atan2(d.x.as_f32()) / std::f32::consts::FRAC_PI_4).round()
                    as i32)
                    .rem_euclid(4)
                {
                    0 => CursorStyle::ResizeLeftRight,
                    2 => CursorStyle::ResizeUpDown,
                    // GPUI 0.3 maps the two CSS diagonals in reverse.
                    1 if cfg!(target_family = "wasm") => CursorStyle::ResizeUpRightDownLeft,
                    1 => CursorStyle::ResizeUpLeftDownRight,
                    _ if cfg!(target_family = "wasm") => CursorStyle::ResizeUpLeftDownRight,
                    _ => CursorStyle::ResizeUpRightDownLeft,
                }
            }
            None if self.strokes().iter().any(|s| geometry::hit(s, area, pos)) => {
                CursorStyle::OpenHand
            }
            _ => CursorStyle::Arrow,
        };
        if self.sketch.cursor != cursor {
            self.sketch.cursor = cursor;
            cx.notify();
        }
    }

    fn sketch_down(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.inline_label() {
            self.finish_edit(window, cx);
            cx.stop_propagation();
            return;
        }
        if self.draft.is_some() || self.drag.is_some() {
            return;
        }
        window.prevent_default();
        cx.stop_propagation();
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
                // Only a text box has an initial size.
                if shape == Shape::Text {
                    let end = default_endpoint(pos, shape, area.size);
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
                points.push(pos);
            }
            strokes.push(Stroke {
                anchors: [None; 2],
                bindings: [None; 2],
                id,
                text: String::new(),
                shape,
                style: self.sketch.style.clone(),
                points,
                width: self.sketch.width,
                color: format!("#{ink:06X}"),
            });
        } else {
            // Prefer a selected object's handles to any overlapping shapes.
            if let Some(s) = strokes.iter().find(|s| Some(s.id) == self.selected) {
                self.sketch.handle = geometry::grip(s, area, e.position);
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
                if stroke.connector() {
                    self.sketch.handle = geometry::grip(stroke, area, e.position);
                }
                self.selected = Some(stroke.id);
                self.sketch.ink = stroke.rgb();
                self.sketch.width = stroke.width;
                self.sketch.style = stroke.style.clone();
                self.sketch.style.rotation = 0.;
                if stroke.shape != Shape::Pen && e.click_count >= 2 {
                    let id = stroke.id;
                    self.start_edit(Target::Label(id), window, cx);
                    return;
                }
            }
        }
        if self.sketch.tool.is_none() && self.sketch.handle.is_none() {
            self.sketch.cursor = CursorStyle::ClosedHand;
        }
        self.drag = Some((e.position, before));
        cx.notify();
    }

    fn remove_selection(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.selected.take() else {
            return;
        };
        self.draft = None;
        self.change(cx, |body| {
            if let Body::Drawing { strokes } = body {
                strokes.retain(|s| s.id != id);
            }
        });
    }

    fn sketch_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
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
            "d" if mods.secondary(cx) => self.duplicate(cx),
            "[" | "]" => self.reorder(e.keystroke.key.as_str() == "]", mods.shift, cx),
            "up" | "down" | "left" | "right" => {
                let amount = if mods.shift { 10. } else { 1. };
                let bounds = self.surface.get();
                let delta = nudge(bounds.size, e.keystroke.key.as_str(), amount);
                self.update_selected(cx, |s| {
                    s.bindings = [None; 2];
                    s.anchors = [None; 2];
                    s.translate(delta)
                });
            }
            "enter" if self.selected_shape().is_some_and(|s| s != Shape::Pen) => {
                if let Some(id) = self.selected {
                    self.start_edit(Target::Label(id), window, cx);
                }
            }
            "delete" | "backspace" => self.remove_selection(cx),
            "z" if mods.secondary(cx) => self.history(mods.shift, cx),
            "y" if mods.secondary(cx) => self.history(true, cx),
            key if !mods.secondary(cx) && !mods.alt => {
                let Some(i) = ["v", "p", "r", "o", "d", "l", "a", "t"]
                    .iter()
                    .position(|k| *k == key)
                else {
                    return;
                };
                self.choose(TOOLS[i].1, window, cx);
            }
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

    pub fn set_page(&mut self, interactive: bool, window: &mut Window, cx: &mut Context<Self>) {
        // Reopening an existing sketch should let the first drag move an object.
        if interactive && self.sketch.page != Some(true) && !self.strokes().is_empty() {
            self.sketch.tool = None;
        }
        self.sketch.page = Some(interactive);
        if interactive {
            self.sketch.focus.focus(window, cx);
        } else {
            self.selected = None;
            self.sketch.handle = None;
        }
        cx.notify();
    }

    pub(super) fn inline_label(&self) -> bool {
        self.draft
            .as_ref()
            .is_some_and(|d| matches!(d.target, Target::Label(_) | Target::NewLabel { .. }))
    }

    pub(super) fn label_style(&self, target: Target, t: &Theme) -> Option<(f32, u32)> {
        let height = if self.sketch.page.is_some() {
            PAGE_HEIGHT
        } else {
            288.
        };
        match target {
            Target::Label(id) => {
                let s = self.strokes().iter().find(|s| s.id == id)?;
                let (lo, hi) = s.extents();
                let size = if s.shape == Shape::Text {
                    ((hi[1] - lo[1]) * height / 44. * (t.ui_size + s.width)).clamp(9., 96.)
                } else {
                    t.ui_size
                };
                Some((size, s.rgb()?))
            }
            Target::NewLabel { ink, width, .. } => Some((t.ui_size + width, ink)),
            _ => None,
        }
    }

    pub fn editing_properties(&self) -> bool {
        self.draft.is_some() && !self.inline_label()
    }

    fn strokes(&self) -> &[Stroke] {
        match self.asset.as_ref().map(|a| &a.body) {
            Some(Body::Drawing { strokes }) => strokes,
            _ => &[],
        }
    }

    pub fn page_extent(&self) -> f32 {
        self.strokes()
            .iter()
            .map(|s| s.extents().1[1] * PAGE_HEIGHT + 100.)
            .fold(0., f32::max)
    }

    fn selected_shape(&self) -> Option<Shape> {
        self.strokes()
            .iter()
            .find(|s| Some(s.id) == self.selected)
            .map(|s| s.shape)
    }

    fn duplicate(&mut self, cx: &mut Context<Self>) {
        let Some(mut item) = self
            .strokes()
            .iter()
            .find(|s| Some(s.id) == self.selected)
            .cloned()
        else {
            return;
        };
        item.id = Uuid::new_v4();
        item.bindings = [None; 2];
        item.anchors = [None; 2];
        let size = self.surface.get().size;
        let delta = |extent: f32, last: f32| {
            let v = 18. / extent.max(1.);
            if last + v > 1. { -v } else { v }
        };
        let (_, hi) = item.extents();
        item.translate([
            delta(size.width.as_f32(), hi[0]),
            delta(size.height.as_f32(), hi[1]),
        ]);
        self.selected = Some(item.id);
        self.change(cx, |body| {
            if let Body::Drawing { strokes } = body {
                strokes.push(item);
            }
        });
    }

    fn reorder(&mut self, forward: bool, to_end: bool, cx: &mut Context<Self>) {
        let Some(id) = self.selected else { return };
        self.change(cx, |body| {
            if let Body::Drawing { strokes } = body
                && let Some(i) = strokes.iter().position(|s| s.id == id)
            {
                let last = strokes.len() - 1;
                let at = match (forward, to_end) {
                    (true, true) => last,
                    (true, false) => (i + 1).min(last),
                    (false, true) => 0,
                    (false, false) => i.saturating_sub(1),
                };
                let item = strokes.remove(i);
                strokes.insert(at, item);
            }
        });
    }

    fn choose(&mut self, tool: Option<Shape>, window: &mut Window, cx: &mut Context<Self>) {
        if self.drag.is_some() {
            return;
        }
        if !self.finish_edit(window, cx) {
            return;
        }
        self.selected = None;
        self.sketch.tool = tool;
        self.sketch.handle = None;
        self.sketch.focus.focus(window, cx);
        cx.notify();
    }

    fn tool_strip(&self, vertical: bool, t: &Theme, cx: &Context<Self>) -> Div {
        let mut strip = if vertical {
            column().items_center()
        } else {
            row().flex_wrap()
        }
        .gap_1();
        for (key, tool, path) in TOOLS {
            let active = self.sketch.tool == tool;
            let svg = format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><path d="{path}" fill="none" stroke="black" stroke-width="1.85" stroke-linecap="round" stroke-linejoin="round"/></svg>"#
            );
            strip = strip.child(
                tool_button(key, t, cx)
                    .when(active, |s| s.bg(rgb(t.selected)))
                    .child(
                        gpui::svg()
                            .data(svg.as_bytes())
                            .size(px(19.))
                            .text_color(rgb(if active { t.accent } else { t.ink })),
                    )
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.choose(tool, window, cx)),
                    ),
            );
        }
        strip
    }

    fn history_strip(&self, vertical: bool, t: &Theme, cx: &Context<Self>) -> Div {
        let mut strip = if vertical {
            column().items_center()
        } else {
            row()
        }
        .gap_1();
        for (key, enabled, redo) in [
            ("undo", !self.undo.is_empty(), false),
            ("redo", !self.redo.is_empty(), true),
        ] {
            strip = strip.child(
                tool_button(key, t, cx)
                    .child(icon(key, t.muted))
                    .when(!enabled, |s| s.opacity(0.35).cursor_default())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.finish_edit(window, cx);
                        this.history(redo, cx);
                        this.sketch.focus.focus(window, cx);
                    })),
            );
        }
        strip
    }

    pub fn page_tools(&self, t: &Theme, cx: &mut Context<Self>) -> Div {
        column()
            .items_center()
            .gap_1()
            .child(self.tool_strip(true, t, cx))
            .child(div().w(px(23.)).h_px().bg(rgb(t.border)).my_1())
            .child(self.history_strip(true, t, cx))
    }

    fn palette(&self, fill: bool, t: &Theme, cx: &Context<Self>) -> Div {
        let mut colors = row().gap_1().flex_wrap();
        let active = if fill {
            self.sketch.style.fill_rgb()
        } else {
            Some(self.sketch.ink.unwrap_or(t.accent))
        };
        let swatches = if fill {
            [
                None,
                Some(0xE2DDFF),
                Some(0xC4E4FF),
                Some(0xB9F0DD),
                Some(0xFFD4DC),
                Some(0xFFE2A3),
                Some(0xEBC8FF),
            ]
        } else {
            [
                Some(t.accent),
                Some(t.ink),
                Some(INKS[0]),
                Some(INKS[1]),
                Some(INKS[2]),
                Some(INKS[3]),
                Some(INKS[4]),
            ]
        };
        for (index, color) in swatches.into_iter().enumerate() {
            let name = color
                .map(|c| format!("#{c:06X}"))
                .unwrap_or_else(|| tr(cx, "sketch-none"));
            let swatch = if let Some(c) = color {
                div().size(px(16.)).rounded_full().bg(rgb(c))
            } else {
                row()
                    .size(px(16.))
                    .rounded_full()
                    .border_1()
                    .border_color(rgb(t.muted))
                    .child(icon("close", t.muted))
            };
            colors = colors.child(
                row()
                    .id((if fill { "fill" } else { "ink" }, index))
                    .size(px(23.))
                    .justify_center()
                    .rounded_full()
                    .cursor_pointer()
                    .aria_label(name.clone())
                    .tooltip(move |_, cx| cx.new(|_| Tooltip(name.clone())).into())
                    .when(active == color, |s| s.border_1().border_color(rgb(t.ink)))
                    .child(swatch)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.sketch.focus.focus(window, cx);
                        if fill {
                            let hex = color.map(|c| format!("#{c:06X}"));
                            this.sketch.style.fill = hex.clone();
                            this.update_selected(cx, |s| s.style.fill = hex);
                        } else if let Some(color) = color {
                            this.sketch.ink = Some(color);
                            this.update_selected(cx, |s| s.color = format!("#{color:06X}"));
                        }
                    })),
            );
        }
        let custom = active.filter(|value| !swatches.contains(&Some(*value)));
        let name = tr(cx, "sketch-hex");
        let initial = active.unwrap_or(t.accent);
        colors.child(
            control(
                if fill { "custom-fill" } else { "custom-ink" },
                name.clone(),
                t,
            )
            .size(px(23.))
            .px_0()
            .rounded_full()
            .border_1()
            .border_color(rgb(t.border))
            .tooltip(move |_, cx| cx.new(|_| Tooltip(name.clone())).into())
            .when_some(custom, |s, color| s.bg(rgb(color)))
            .child(icon(
                "new",
                if custom.is_some_and(|c| c < 0x888888) {
                    0xffffff
                } else {
                    t.muted
                },
            ))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.start_edit(Target::Color { fill, initial }, window, cx)
            })),
        )
    }

    fn thickness(&self, t: &Theme, cx: &Context<Self>) -> Div {
        let mut weights = row().gap_1();
        for (key, width) in [
            ("sketch-thin", 1.5),
            ("sketch-medium", 3.),
            ("sketch-thick", 6.),
        ] {
            weights = weights.child(
                tool_button(key, t, cx)
                    .when(self.sketch.width == width, |s| s.bg(rgb(t.selected)))
                    .child(div().w(px(18.)).h(px(width)).rounded_full().bg(rgb(t.ink)))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.sketch.focus.focus(window, cx);
                        this.sketch.width = width;
                        this.update_selected(cx, |s| s.width = width);
                    })),
            );
        }
        let dashed = self.sketch.style.dashed;
        weights.child(
            tool_button("sketch-dashed", t, cx)
                .when(dashed, |s| s.bg(rgb(t.selected)))
                .child(
                    row()
                        .gap(px(2.))
                        .children((0..3).map(|_| div().w(px(5.)).h(px(2.)).bg(rgb(t.ink)))),
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.sketch.focus.focus(window, cx);
                    this.sketch.style.dashed = !dashed;
                    this.update_selected(cx, |s| s.style.dashed = !dashed);
                })),
        )
    }

    fn opacity_strip(&self, t: &Theme, cx: &Context<Self>) -> Div {
        let mut opacity = row().gap_1();
        for (index, value) in [0.25, 0.5, 0.75, 1.].into_iter().enumerate() {
            opacity = opacity.child(
                button(("opacity", index), format!("{}%", (value * 100.) as i32), t)
                    .text_size(px(12.))
                    .px(px(6.))
                    .h(px(28.))
                    .when(self.sketch.style.opacity == value, |s| {
                        s.bg(rgb(t.selected)).text_color(rgb(t.accent))
                    })
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.sketch.focus.focus(window, cx);
                        this.sketch.style.opacity = value;
                        this.update_selected(cx, |s| s.style.opacity = value);
                    })),
            );
        }
        opacity
    }

    fn selection_actions(&self, t: &Theme, cx: &Context<Self>) -> Div {
        let mut actions = row().gap_1().flex_wrap();
        let Some(id) = self.selected else {
            return actions;
        };
        for (key, forward, path) in [
            (
                "sketch-back",
                false,
                "M4 13V20H18V16M7 4H20V15H7ZM10 9L13.5 12L17 9",
            ),
            (
                "sketch-front",
                true,
                "M7 4H20V15H17M4 8H16V20H4ZM7 15L10 12L13 15",
            ),
        ] {
            let svg = format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><path d="{path}" fill="none" stroke="black" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/></svg>"#
            );
            actions = actions.child(
                tool_button(key, t, cx)
                    .child(
                        gpui::svg()
                            .data(svg.as_bytes())
                            .size(px(19.))
                            .text_color(rgb(t.ink)),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.sketch.focus.focus(window, cx);
                        this.reorder(forward, true, cx);
                    })),
            );
        }
        let duplicate=br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><path d="M4 16V4H16M8 8H20V20H8ZM11 14H17M14 11V17" fill="none" stroke="black" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/></svg>"#;
        actions = actions.child(
            tool_button("sketch-duplicate", t, cx)
                .child(
                    gpui::svg()
                        .data(duplicate)
                        .size(px(18.))
                        .text_color(rgb(t.ink)),
                )
                .on_click(cx.listener(|this, _, window, cx| {
                    this.sketch.focus.focus(window, cx);
                    this.duplicate(cx);
                })),
        );
        if self.selected_shape().is_some_and(|s| s != Shape::Pen) {
            actions = actions.child(
                tool_button("block-edit", t, cx)
                    .child(icon("drawing", t.ink))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.start_edit(Target::Label(id), window, cx)
                    })),
            );
        }
        actions.child(
            tool_button("block-remove", t, cx)
                .child(icon("close", t.danger))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.sketch.focus.focus(window, cx);
                    this.remove_selection(cx);
                })),
        )
    }

    fn hatch_button(&self, t: &Theme, cx: &Context<Self>) -> Stateful<Div> {
        let active = self.sketch.style.hatch;
        let svg=br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><path d="M4 4H20V20H4ZM4 10L10 4M4 16L16 4M6 20L20 6M12 20L20 12M18 20L20 18" fill="none" stroke="black" stroke-width="1.5"/></svg>"#;
        tool_button("sketch-hatch", t, cx)
            .when(active, |s| s.bg(rgb(t.selected)))
            .child(gpui::svg().data(svg).size(px(18.)).text_color(rgb(t.ink)))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.sketch.focus.focus(window, cx);
                this.sketch.style.hatch = !active;
                if !active && this.sketch.style.fill.is_none() {
                    this.sketch.style.fill = Some("#C4E4FF".into());
                }
                let color = this.sketch.style.fill.clone();
                this.update_selected(cx, |s| {
                    s.style.hatch = !active;
                    s.style.fill = color;
                });
            }))
    }

    fn can_fill(&self) -> bool {
        matches!(
            self.selected_shape().or(self.sketch.tool),
            Some(Shape::Rectangle | Shape::Ellipse | Shape::Diamond | Shape::Text)
        )
    }

    pub fn page_properties(&self, t: &Theme, cx: &mut Context<Self>) -> Div {
        if let Some(draft) = &self.draft
            && !self.inline_label()
        {
            return self.form(draft, t, cx);
        }
        let label = |key| {
            div()
                .text_size(px(t.ui_size - 1.))
                .text_color(rgb(t.muted))
                .child(tr(cx, key))
        };
        let mut panel = column()
            .gap(px(6.))
            .w_full()
            .text_color(rgb(t.ink))
            .font_family(t.ui_font.clone())
            .child(label("sketch-stroke"))
            .child(self.palette(false, t, cx));
        if self.can_fill() {
            panel = panel
                .child(label("sketch-fill").mt_1())
                .child(self.palette(true, t, cx));
        }
        panel = panel
            .child(label("sketch-weight").mt_1())
            .child(
                row()
                    .gap_1()
                    .child(self.thickness(t, cx))
                    .when(self.can_fill(), |s| s.child(self.hatch_button(t, cx))),
            )
            .child(label("sketch-opacity").mt_1())
            .child(self.opacity_strip(t, cx));
        if self.selected.is_some() {
            panel = panel
                .child(div().h_px().bg(rgb(t.border)).my_1())
                .child(self.selection_actions(t, cx));
        }
        panel
    }

    pub(super) fn page_layer(&self, t: &Theme, cx: &mut Context<Self>) -> Div {
        self.drawing_surface(self.strokes(), t, cx)
    }

    fn drawing_surface(&self, strokes: &[Stroke], t: &Theme, cx: &mut Context<Self>) -> Div {
        let interactive = self.sketch.page != Some(false);
        let mut panel = self.panel(t, cx).when(interactive, |s| {
            s.block_mouse_except_scroll()
                .track_focus(&self.sketch.focus)
                .cursor(if self.sketch.tool.is_none() {
                    self.sketch.cursor
                } else {
                    CursorStyle::Crosshair
                })
                .on_key_down(cx.listener(Self::sketch_key))
                .on_mouse_down(MouseButton::Left, cx.listener(Self::sketch_down))
        });
        let editing = self.draft.as_ref().and_then(|d| {
            if let Target::Label(id) = d.target {
                Some(id)
            } else {
                None
            }
        });
        for label in strokes
            .iter()
            .filter(|s| !s.text.is_empty() && Some(s.id) != editing)
        {
            let ([x, y], [u, v]) = label.extents();
            let height = if self.sketch.page.is_some() {
                PAGE_HEIGHT
            } else {
                288.
            };
            if label.shape != Shape::Text {
                let connector = label.connector();
                let w =
                    (label.text.chars().count() as f32 * t.ui_size * 0.62 + 18.).clamp(48., 240.);
                panel = panel.child(
                    row()
                        .absolute()
                        .map(|s| {
                            if connector {
                                s.left(relative((x + u) * 0.5)).ml(px(-w / 2.)).w(px(w))
                            } else {
                                s.left(relative(x)).w(relative(u - x)).px_1()
                            }
                        })
                        .top(px((y + v) * 0.5 * height))
                        .mt(px(-14.))
                        .h(px(28.))
                        .justify_center()
                        .text_size(px(t.ui_size))
                        .text_color(rgb(label.rgb().expect("validated color")))
                        .opacity(label.style.opacity)
                        .when(connector, |s| s.bg(rgb(t.bg)).rounded(px(4.)))
                        .child(div().truncate().child(label.text.clone())),
                );
                continue;
            }
            let font_size = ((v - y) * height / 44. * (t.ui_size + label.width)).clamp(9., 96.);
            panel = panel.child(
                div()
                    .absolute()
                    .left(relative(x))
                    .top(px(y * height))
                    .w(relative(u - x))
                    .h(px((v - y) * height))
                    .px_1()
                    .overflow_hidden()
                    .opacity(label.style.opacity)
                    .text_size(px(font_size))
                    .line_height(px(font_size * 1.25))
                    .text_color(rgb(label.rgb().expect("validated color")))
                    .child(label.text.clone()),
            );
        }
        if let Some(draft) = &self.draft
            && let Some((font, _)) = self.label_style(draft.target, t)
        {
            let height = if self.sketch.page.is_some() {
                PAGE_HEIGHT
            } else {
                288.
            };
            let (lo, hi, shape) = match draft.target {
                Target::Label(id) => {
                    let Some(label) = strokes.iter().find(|s| s.id == id) else {
                        return panel;
                    };
                    let (lo, hi) = label.extents();
                    (lo, hi, label.shape)
                }
                Target::NewLabel { points: [a, b], .. } => (
                    [a[0].min(b[0]), a[1].min(b[1])],
                    [a[0].max(b[0]), a[1].max(b[1])],
                    Shape::Text,
                ),
                _ => unreachable!(),
            };
            let text = draft.editor.read(cx).text();
            let is_text = shape == Shape::Text;
            let connector = matches!(shape, Shape::Arrow | Shape::Line);
            let line = font * 1.25;
            let wrapper =
                row()
                    .absolute()
                    .capture_key_down(cx.listener(|this, e: &KeyDownEvent, w, cx| {
                        match e.keystroke.key.as_str() {
                            "enter" if !e.keystroke.modifiers.shift => {
                                this.finish_edit(w, cx);
                            }
                            "escape" => {
                                this.draft = None;
                                this.sketch.focus.focus(w, cx);
                                cx.notify();
                            }
                            _ => return,
                        }
                        cx.stop_propagation();
                    }));
            let field = if is_text {
                wrapper
                    .left(relative(lo[0]))
                    .top(px(lo[1] * height))
                    .w(relative(hi[0] - lo[0]))
                    .h(px(((hi[1] - lo[1]) * height).max(line)))
                    .px_1()
                    .child(draft.editor.clone())
            } else {
                let center = (lo[0] + hi[0]) * 0.5;
                let width = if connector {
                    (text.chars().count() as f32 * t.ui_size * 0.62 + 18.).clamp(48., 240.)
                } else {
                    ((hi[0] - lo[0]) * self.surface.get().size.width.as_f32()).max(40.)
                };
                wrapper
                    .left(relative(center))
                    .ml(px(-width / 2.))
                    .w(px(width))
                    .top(px((lo[1] + hi[1]) * 0.5 * height))
                    .mt(px(-14.))
                    .h(px(28.))
                    .justify_center()
                    .when(connector, |s| s.bg(rgb(t.bg)).rounded(px(4.)))
                    .child(
                        div()
                            .relative()
                            .min_w(px(5.))
                            .max_w_full()
                            .h(px(line))
                            .child(
                                div()
                                    .opacity(0.)
                                    .whitespace_nowrap()
                                    .text_size(px(font))
                                    .child(format!("{text} ")),
                            )
                            .child(div().absolute().inset_0().child(draft.editor.clone())),
                    )
            };
            panel = panel.child(field);
        }
        panel
    }

    pub(super) fn drawing(
        &self,
        strokes: &[Stroke],
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> (Div, Div) {
        let first = row()
            .w_full()
            .flex_wrap()
            .gap(px(t.gap))
            .justify_between()
            .child(self.tool_strip(false, t, cx))
            .child(self.history_strip(false, t, cx));
        let mut second = row()
            .w_full()
            .flex_wrap()
            .gap(px(t.gap))
            .child(self.palette(false, t, cx))
            .child(self.thickness(t, cx))
            .child(self.opacity_strip(t, cx));
        if self.selected.is_some() {
            second = second.child(self.selection_actions(t, cx));
        } else {
            second = second.child(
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
        let mut controls = row().child(first).child(second);
        if self.can_fill() {
            controls = controls.child(
                row()
                    .gap_2()
                    .child(tr(cx, "sketch-fill"))
                    .child(self.palette(true, t, cx))
                    .child(self.hatch_button(t, cx)),
            );
        }
        (controls, self.drawing_surface(strokes, t, cx))
    }
}

pub(super) fn parse_hex(text: &str) -> Option<u32> {
    let digits = text.trim().strip_prefix('#').unwrap_or(text.trim());
    if digits.len() != 6 || !digits.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(digits, 16).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hex_requires_six_rgb_digits() {
        assert_eq!(parse_hex(" #0ACd13 "), Some(0x0acd13));
        assert_eq!(parse_hex("FFFFFF"), Some(0xffffff));
        for invalid in ["#fff", "-00000", "blue", "ff00ff01"] {
            assert_eq!(parse_hex(invalid), None);
        }
    }

    #[test]
    fn click_sizes_and_keyboard_steps_stay_constant_across_surfaces() {
        for height in [288., PAGE_HEIGHT] {
            let size = gpui::size(px(800.), px(height));
            let end = default_endpoint([0., 0.], Shape::Rectangle, size);
            assert!((end[0] * 800. - 120.).abs() < 0.001);
            assert!((end[1] * height - 90.).abs() < 0.001);
            let label = default_endpoint([1., 1.], Shape::Text, size);
            assert!(((1. - label[1]) * height - 44.).abs() < 0.001);
            assert!((nudge(size, "up", 10.)[1] * height + 10.).abs() < 0.001);
            assert!((nudge(size, "right", 1.)[0] * 800. - 1.).abs() < 0.001);
        }
    }
}
