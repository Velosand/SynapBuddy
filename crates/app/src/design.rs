//! Shared visual and language state for every GPUI view.
mod i18n;
mod theme;

use gpui::{
    App, Div, ElementId, Global, SharedString, Stateful, WindowAppearance, div, prelude::*, px, rgb,
};
pub use i18n::{Locale, tr, words};
use serde::{Deserialize, Serialize};
pub use theme::{EXAMPLE, Mode, Theme};

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub appearance: Mode,
    pub language: Locale,
}

struct Design {
    theme: Theme,
    settings: Settings,
    messages: i18n::Messages,
}
impl Global for Design {}

pub fn install(
    cx: &mut App,
    settings: &Settings,
    appearance: WindowAppearance,
    custom: &str,
) -> anyhow::Result<()> {
    let theme = Theme::resolve(settings.appearance, appearance, custom)?;
    if cx.has_global::<Design>() {
        let design = cx.global_mut::<Design>();
        design.theme = theme;
        design.settings = settings.clone();
    } else {
        cx.set_global(Design {
            theme,
            settings: settings.clone(),
            messages: i18n::Messages::new(),
        });
    }
    cx.refresh_windows();
    Ok(())
}

pub fn theme(cx: &App) -> Theme {
    cx.global::<Design>().theme.clone()
}

pub fn row() -> Div {
    div().flex().items_center()
}
pub fn column() -> Div {
    div().flex().flex_col()
}

pub fn button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    t: &Theme,
) -> Stateful<Div> {
    let label = label.into();
    control(id, label.clone(), t).child(label)
}

pub fn control(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    t: &Theme,
) -> Stateful<Div> {
    let hover = t.hover;
    let active = t.selected;
    base_control(id, label, t)
        .hover(move |s| s.bg(rgb(hover)))
        .active(move |s| s.bg(rgb(active)))
}

fn base_control(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    t: &Theme,
) -> Stateful<Div> {
    row()
        .id(id)
        .role(gpui::Role::Button)
        .aria_label(label)
        .tab_stop(true)
        .cursor_pointer()
        .flex_shrink_0()
        .justify_center()
        .h(px(t.ui_size + 18.))
        .px(px(t.gap + 2.))
        .gap(px(t.gap))
        .text_size(px(t.ui_size))
        .rounded(px(t.radius))
        .text_color(rgb(t.ink))
}

pub fn primary(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    t: &Theme,
) -> Stateful<Div> {
    let accent = t.accent;
    let label = label.into();
    base_control(id, label.clone(), t)
        .child(label)
        .bg(rgb(accent))
        .text_color(rgb(t.on_accent))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .hover(move |s| s.bg(rgb(accent)).opacity(0.9))
        .active(move |s| s.bg(rgb(accent)))
}

/// GPUI SVG elements require an explicit foreground color. Each path is drawn in a 24-unit view box.
pub fn icon(key: &str, color: u32) -> gpui::Svg {
    let path = match key {
        "write" => "M5 8V4H19V8M12 4V20M8 20H16",
        "panel" => "M5 4H19Q21 4 21 6V18Q21 20 19 20H5Q3 20 3 18V6Q3 4 5 4ZM9 4V20",
        "note" => "M6 3H14L19 8V21H5V3H6ZM14 3V8H19M9 12H15M9 16H13",
        "search" => "M17 10.5A6.5 6.5 0 1 1 4 10.5A6.5 6.5 0 1 1 17 10.5M15 15L21 21",
        "settings" => {
            "M4 7H8M13 7H20M4 17H12M17 17H20M13 7A2.5 2.5 0 1 1 8 7A2.5 2.5 0 1 1 13 7M17 17A2.5 2.5 0 1 1 12 17A2.5 2.5 0 1 1 17 17"
        }
        "new" => "M5 12H19M12 5V19",
        "close" => "M6 6L18 18M6 18L18 6",
        "table" => "M3 4H21V20H3ZM3 10H21M3 15H21M10 10V20",
        "drawing" => "M4 20L5 15L17 3L21 7L9 19L4 20ZM14 6L18 10",
        "canvas" => "M3 4H11V10H3ZM13 14H21V20H13ZM7 10V17H13",
        "undo" => "M4 10L10 4M4 10L10 16M5 10H14Q21 10 21 17V19",
        "redo" => "M20 10L14 4M20 10L14 16M19 10H10Q3 10 3 17V19",
        "bold" => "M7 4H13A4 4 0 0 1 13 12H7ZM7 12H14A4 4 0 0 1 14 20H7Z",
        "italic" => "M10 4H19M5 20H14M14.5 4L9.5 20",
        "heading" => "M5 4V20M19 4V20M5 12H19",
        "code" => "M7 7L2 12L7 17M17 7L22 12L17 17M14 4L10 20",
        "bullet" => "M3 6H4M3 12H4M3 18H4M9 6H21M9 12H21M9 18H21",
        "task" => "M20 11V20H4V4H14M8 11L12 15L21 5",
        "check" => "M5 12L10 17L19 7",
        "quote" => "M4 12H10V6H4V12Q4 17 8 18M14 12H20V6H14V12Q14 17 18 18",
        "link" => "M10 7L12 5A5 5 0 0 1 19 12L17 14M14 17L12 19A5 5 0 0 1 5 12L7 10M8 16L16 8",
        _ => "M5 12H19",
    };
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><path d="{path}" fill="none" stroke="black" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></svg>"#
    );
    gpui::svg()
        .data(svg.as_bytes())
        .text_color(rgb(color))
        .size(px(17.))
        .flex_shrink_0()
}

pub struct Tooltip(pub String);
impl gpui::Render for Tooltip {
    fn render(&mut self, _: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
        let t = theme(cx);
        div()
            .rounded(px(t.radius))
            .px_2()
            .py_1()
            .shadow_sm()
            .bg(rgb(t.ink))
            .text_color(rgb(t.bg))
            .font_family(t.ui_font)
            .text_size(px(t.ui_size - 1.))
            .child(self.0.clone())
    }
}
