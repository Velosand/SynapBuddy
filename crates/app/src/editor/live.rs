//! Live and Source operate on one buffer and one undo stack. Only layout,
//! hit testing and visual movement go through the projection.
use super::*;
use crate::{
    blocks::BlockView,
    design::{column, control, icon, row},
};
use gpui::{AnyElement, Entity, FontWeight};
use std::collections::{HashMap, HashSet};
use synapbuddy_core::markdown::{
    Embed,
    live::{Line, project},
};

#[derive(Default)]
pub(super) struct Page {
    lines: Vec<Line>,
    layouts: Vec<Option<TextLayout>>,
    layer: Option<Entity<BlockView>>,
    drawing: bool,
    depth: f32,
    views: HashMap<String, Entity<BlockView>>,
}

pub(super) fn token(command: Format) -> &'static str {
    match command {
        Format::Bold => "**",
        Format::Italic => "_",
        Format::Code => "\x60",
        _ => unreachable!(),
    }
}

impl Page {
    /// Style only the visible portions of each selected line. Keep fences,
    /// list markers and intervening whitespace byte-for-byte, in one undo step.
    pub(super) fn format_selection(
        &self,
        source: &str,
        selection: Range<usize>,
        cmd: Format,
    ) -> Option<Change> {
        let inline = matches!(cmd, Format::Bold | Format::Code | Format::Italic);
        let mut changes = Vec::new();
        for line in &self.lines[self.index(selection.start)..=self.index(selection.end)] {
            if line.embed.is_some()
                || line.code
                || line.divider
                || (!selection.is_empty()
                    && (line.source.start == selection.end || line.text.is_empty()))
            {
                continue;
            }
            if inline {
                let start = line.offset(line.display(selection.start), true);
                let end = line.offset(line.display(selection.end), false);
                if start >= end {
                    continue;
                }
                let raw = &source[start..end];
                let trimmed = raw.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let at = end - raw.trim_start().len();
                if let Some(change) = format_change(source, at..at + trimmed.len(), cmd) {
                    changes.push(change);
                }
            } else {
                let prefix = match cmd {
                    Format::Heading if line.heading == 0 => "## ",
                    Format::Quote if !line.quote => "> ",
                    Format::Bullet if line.bullet.is_none() || line.task.is_some() => "- ",
                    Format::Task if line.task.is_none() => "- [ ] ",
                    _ => "",
                };
                let range = line.source.start..line.start;
                let caret =
                    line.source.start + prefix.len() + selection.start.saturating_sub(line.start);
                changes.push(Change {
                    range,
                    insert: prefix.into(),
                    next: (caret, caret),
                });
            }
        }
        if changes.len() == 1 && (inline || selection.is_empty()) {
            return changes.pop();
        }
        let start = changes.first()?.range.start.min(selection.start);
        let end = changes.last()?.range.end.max(selection.end);
        let mut insert = source[start..end].to_owned();
        for change in changes.into_iter().rev() {
            insert.replace_range(
                change.range.start - start..change.range.end - start,
                &change.insert,
            );
        }
        let next = (start, start + insert.len());
        Some(Change {
            range: start..end,
            insert,
            next,
        })
    }

    pub(super) fn index(&self, caret: usize) -> usize {
        self.lines
            .partition_point(|line| line.source.start <= caret)
            .saturating_sub(1)
    }
    pub(super) fn line(&self, caret: usize) -> &Line {
        &self.lines[self.index(caret)]
    }

    // A source caret in a URL, a marker or a component's JSON should not
    // silently edit hidden bytes on the first keystroke after a view switch.
    pub(super) fn snap(&self, caret: usize) -> usize {
        let line = self.line(caret);
        if line.embed.is_some() {
            return self
                .lines
                .iter()
                .skip(self.index(caret) + 1)
                .find(|l| l.embed.is_none())
                .map_or(line.source.end, |l| l.visible().start);
        }
        let visual = line.display(caret);
        let left = line.offset(visual, false);
        let right = line.offset(visual, true);
        if caret == left || caret == right || caret == line.source.end {
            caret
        } else {
            right
        }
    }

    pub(super) fn content_range(&self, r: Range<usize>) -> Range<usize> {
        let first = self.line(r.start);
        let last = self.line(r.end);
        let start = first.offset(first.display(r.start), true);
        let end = last.offset(last.display(r.end), false);
        if start < end { start..end } else { r }
    }

    pub(super) fn selected_text(&self, range: Range<usize>) -> String {
        self.lines[self.index(range.start)..=self.index(range.end)]
            .iter()
            .map(|line| {
                let start = line.display(range.start);
                let end = line.display(range.end);
                &line.text[start..end]
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    // Consume matching delimiters together when the entire run is erased.
    pub(super) fn cleanup(&self, mut range: Range<usize>) -> Range<usize> {
        if !range.is_empty() {
            let line = self.line(range.start);
            if range == line.visible() && line.embed.is_none() && !line.code {
                range = line.start..line.source.end;
            }
        }
        range
    }

    pub(super) fn position(&self, caret: usize) -> Option<(Point<Pixels>, Pixels)> {
        let i = self.index(caret);
        let layout = self.layouts.get(i)?.as_ref()?;
        Some((
            layout.position_for_index(self.lines[i].display(caret))?,
            layout.line_height(),
        ))
    }
    pub(super) fn hit(&self, pos: Point<Pixels>) -> Option<usize> {
        let mut last = None;
        for (i, layout) in self.layouts.iter().enumerate() {
            let Some(layout) = layout else { continue };
            let line = &self.lines[i];
            if pos.y <= layout.bounds().bottom() {
                let at = layout.index_for_position(pos).unwrap_or_else(|i| i);
                return Some(line.offset(at, true));
            }
            last = Some(line.visible().end);
        }
        last
    }

    // Return the previous/next displayed grapheme in *source* coordinates.
    // At a boundary, direction matters: never nibble one byte off a delimiter.
    pub(super) fn adjacent(&self, caret: usize, back: bool) -> Range<usize> {
        let index = self.index(caret);
        let line = &self.lines[index];
        let at = line.display(caret);
        if back {
            if let Some((i, _)) = line.text[..at].grapheme_indices(true).next_back() {
                return line.offset(i, true)..line.offset(at, false);
            }
            if line.start > line.source.start && !line.code {
                return line.source.start..line.start;
            }
            if index > 0 {
                return self.lines[index - 1].source.end..line.source.start;
            }
        } else {
            if let Some(g) = line.text[at..].graphemes(true).next() {
                return line.offset(at, true)..line.offset(at + g.len(), false);
            }
            if let Some(next) = self.lines.get(index + 1) {
                return line.source.end..next.source.start;
            }
        }
        caret..caret
    }
}

impl Editor {
    pub fn focused(&self, window: &Window) -> bool {
        self.focus.is_focused(window)
    }

    fn link_at_cursor(&self) -> Option<(Range<usize>, String, String)> {
        if self.mode != Mode::Live {
            return None;
        }
        let line = self.page.line(self.caret);
        let at = line.display(self.caret);
        let span = line
            .spans
            .iter()
            .find(|s| s.style.link.is_some() && (s.range.start..=s.range.end).contains(&at))?;
        let url = span.style.link.as_ref()?;
        let text = &line.text[span.range.clone()];
        let start = line.offset(span.range.start, true).checked_sub(1)?;
        let expected = format!("[{text}]({url})");
        if !self.text.get(start..)?.starts_with(&expected) {
            return None;
        }
        Some((start..start + expected.len(), text.to_owned(), url.clone()))
    }

    pub fn link_target(&self) -> Option<String> {
        self.link_at_cursor().map(|(_, _, url)| url)
    }

    pub fn set_link(&mut self, target: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.mode != Mode::Live || target.contains(['\n', '\r']) {
            return;
        }
        let (range, label) = if let Some((range, label, _)) = self.link_at_cursor() {
            (range, label)
        } else {
            if target.is_empty() {
                return;
            }
            let range = self.page.content_range(self.selection());
            let label = if range.is_empty() {
                target.to_owned()
            } else {
                self.text[range.clone()].to_owned()
            };
            if label.contains('\n') {
                return;
            }
            (range, label)
        };
        let target = target
            .replace(' ', "%20")
            .replace('(', "%28")
            .replace(')', "%29");
        let insert = if target.is_empty() {
            label
        } else {
            format!("[{label}]({target})")
        };
        self.replace_range(range, &insert, window, cx);
    }

    pub(super) fn project(&mut self) {
        self.pending = None;
        self.resume_style = None;
        self.page.layouts.clear();
        if self.mode == Mode::Live {
            self.page.lines = project(&self.text);
        } else {
            self.page.lines.clear();
        }
    }
    pub fn page_layer(
        &mut self,
        layer: Option<Entity<BlockView>>,
        drawing: bool,
        depth: f32,
        cx: &mut Context<Self>,
    ) {
        self.page.layer = layer;
        self.page.drawing = drawing;
        self.page.depth = depth;
        cx.notify();
    }
    pub fn references(&self) -> Vec<Embed> {
        self.page
            .lines
            .iter()
            .filter_map(|line| line.embed.clone())
            .collect()
    }
    pub fn set_views(&mut self, views: HashMap<String, Entity<BlockView>>, cx: &mut Context<Self>) {
        self.page.views = views;
        cx.notify();
    }
    pub fn word_count(&self) -> usize {
        if self.mode == Mode::Live {
            self.page
                .lines
                .iter()
                .map(|line| line.text.split_whitespace().count())
                .sum()
        } else {
            self.text.split_whitespace().count()
        }
    }
    pub fn insert_component(&mut self, source: &str, window: &mut Window, cx: &mut Context<Self>) {
        let range = self.selection();
        let start = if range.is_empty() {
            self.text[range.start..]
                .find('\n')
                .map_or(self.text.len(), |i| range.start + i)
        } else {
            range.start
        };
        let prefix = if start == 0 { "" } else { "\n\n" };
        self.focus(window, cx);
        self.replace_range(
            start..range.end.max(start),
            &format!("{prefix}{source}\n\n"),
            window,
            cx,
        );
    }
    pub fn active(&self, cmd: Format) -> bool {
        if self.mode != Mode::Live {
            return false;
        }
        if self.pending == Some(cmd) || self.resume_style == Some(cmd) {
            return true;
        }
        let line = self.page.line(self.caret);
        match cmd {
            Format::Heading => line.heading != 0,
            Format::Bullet => line.bullet.is_some() && line.task.is_none(),
            Format::Task => line.task.is_some(),
            Format::Quote => line.quote,
            _ => line.spans.iter().any(|span| {
                let at = line.display(self.caret);
                let inside = span.range.contains(&at)
                    || (at == span.range.end && self.caret <= line.offset(at, false));
                inside
                    && match cmd {
                        Format::Bold => span.style.bold && line.heading == 0,
                        Format::Italic => span.style.italic && !line.quote,
                        Format::Code => span.style.code,
                        Format::Link => span.style.link.is_some(),
                        _ => false,
                    }
            }),
        }
    }

    pub(super) fn toggle_typing(
        &mut self,
        cmd: Format,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let marker = token(cmd);
        if self.resume_style.take() == Some(cmd) || self.pending == Some(cmd) {
            self.pending = None;
        } else if self.active(cmd) && self.text[self.caret..].starts_with(marker) {
            self.select(self.caret + marker.len(), false, window, cx);
        } else if self.text[..self.caret].ends_with(marker) && !self.active(cmd) {
            self.select(self.caret - marker.len(), false, window, cx);
        } else {
            self.pending = Some(cmd);
        }
        cx.notify();
    }

    pub(super) fn live_key(
        &mut self,
        key: &str,
        extend: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let range = self.selection();
        let caret = self.caret;
        let line = self.page.line(caret);
        match key {
            "enter" => {
                let mut insert = "\n".to_string();
                let mut target = range.clone();
                if range.is_empty() {
                    if line.heading > 0 && !line.text.is_empty() && line.display(caret) == 0 {
                        let start = line.source.start;
                        self.replace_range(start..start, "\n", window, cx);
                        self.select(start, false, window, cx);
                        return true;
                    }
                    if caret >= line.visible().end {
                        target = line.source.end..line.source.end;
                    }
                    if !extend && (line.bullet.is_some() || line.quote) {
                        if line.text.is_empty() {
                            self.replace_range(line.source.clone(), "", window, cx);
                            return true;
                        }
                        let prefix = &self.text[line.source.start..line.start];
                        if let Some((check, _)) = line.task {
                            let at = check - line.source.start;
                            insert.push_str(&prefix[..at]);
                            insert.push(' ');
                            insert.push_str(&prefix[at + 1..]);
                        } else {
                            insert.push_str(prefix);
                        }
                    }
                }
                self.replace_range(target, &insert, window, cx);
            }
            "delete" | "backspace" => {
                let mut deletion = if range.is_empty() {
                    self.page.adjacent(caret, key == "backspace")
                } else {
                    range
                };
                if deletion.is_empty() {
                    return true;
                }
                let first = self.page.line(deletion.start);
                let last = self.page.line(deletion.end);
                if first.embed.is_some() || last.embed.is_some() {
                    if first.embed.is_some() {
                        deletion.start = first.source.start;
                    }
                    if last.embed.is_some() {
                        deletion.end = last.source.end;
                    }
                } else {
                    deletion = self.page.cleanup(deletion);
                    // Deleting a complete styled word in a mixed paragraph should
                    // not leave empty emphasis markers behind.
                    for marker in ["**", "__", "~~", "*", "_", "\x60"] {
                        let inner = first.offset(first.display(deletion.start), false)
                            < deletion.start
                            || deletion.start == first.visible().start;
                        if inner
                            && self.text[..deletion.start].ends_with(marker)
                            && self.text[deletion.end..].starts_with(marker)
                        {
                            deletion.start -= marker.len();
                            deletion.end += marker.len();
                            break;
                        }
                    }
                }
                self.replace_range(deletion, "", window, cx);
            }
            _ => {
                let collapse = !range.is_empty() && !extend;
                let to = match key {
                    "left" if collapse => range.start,
                    "right" if collapse => range.end,
                    "left" | "right" => {
                        let back = key == "left";
                        let step = self.page.adjacent(caret, back);
                        let mut to = if back { step.start } else { step.end };
                        if back && line.display(caret) == 0 {
                            let idx = self.page.index(caret);
                            to = if idx == 0 {
                                line.visible().start
                            } else {
                                self.page.lines[idx - 1].source.end
                            };
                        } else if !back && to > line.source.end {
                            to = self.page.line(to).visible().start;
                        }
                        if self.page.line(to).embed.is_some() {
                            let i = self.page.index(to);
                            if back && i > 0 {
                                to = self.page.lines[i - 1].source.end;
                            } else if !back && i + 1 < self.page.lines.len() {
                                to = self.page.lines[i + 1].start;
                            }
                        }
                        to
                    }
                    "home" => line.visible().start,
                    "end" => line.visible().end,
                    "up" | "down" => {
                        let Some((pos, h)) = self.page.position(caret) else {
                            return true;
                        };
                        let sign = if key == "up" { -1. } else { 1. };
                        self.hit(point(pos.x, pos.y + h * (0.5 + sign)))
                    }
                    _ => return false,
                };
                self.select(to, extend, window, cx);
            }
        }
        true
    }
}

impl Editor {
    pub(super) fn render_live(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = theme(cx);
        let selected = self.selection();
        let focused = self.focus.is_focused(window);
        let active = self.page.index(self.caret);
        let peers = self.collaborators(&t);
        let reveal = std::mem::take(&mut self.reveal);
        let mut seen = HashSet::new();
        self.page.layouts = vec![None; self.page.lines.len()];
        let mut body = column().w_full().flex_shrink_0().pb(px(t.gap * 6.));
        for (i, line) in self.page.lines.iter().enumerate() {
            if let Some(reference) = &line.embed {
                let path = &reference.source;
                let range = line.source.clone();
                let mut panel = column()
                    .relative()
                    .flex_shrink_0()
                    .min_w_0()
                    .w_full()
                    .my_1();
                if !seen.insert(path) {
                    panel = panel.child(div().child(path.clone()).text_color(rgb(t.muted)));
                } else if let Some(view) = self.page.views.get(path) {
                    panel = panel.child(view.clone());
                } else {
                    panel = panel.child(
                        div()
                            .text_color(rgb(t.muted))
                            .child(format!("{} · {path}", tr(cx, "missing"))),
                    );
                }
                let remove = control(("remove-embed", i), tr(cx, "remove-embed"), &t)
                    .h(px(24.))
                    .px_1()
                    .child(icon("close", t.muted))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.focus(window, cx);
                        this.replace_range(range.clone(), "", window, cx);
                    }));
                let caption = row()
                    .gap_2()
                    .mb_1()
                    .text_size(px(t.ui_size - 1.))
                    .text_color(rgb(t.muted))
                    .child(icon(&reference.kind, t.muted))
                    .child(tr(cx, &reference.kind))
                    .child(div().flex_1())
                    .child(remove);
                body = body.child(
                    column()
                        .flex_shrink_0()
                        .w_full()
                        .child(caption)
                        .child(panel)
                        .when(
                            line.source.start < selected.end && selected.start < line.source.end,
                            |s| s.bg(rgb(t.selected)),
                        ),
                );
                continue;
            }

            let title =
                i == 0 && !line.code && line.bullet.is_none() && !line.quote && !line.divider;
            let heading = if title { 1 } else { line.heading };
            let scale = match heading {
                1 => 1.95,
                2 => 1.36,
                3 => 1.18,
                _ => 1.,
            };
            let blank = line.text.is_empty()
                && !self.text.is_empty()
                && line.bullet.is_none()
                && !line.quote
                && heading == 0;
            let size_px = if blank {
                t.editor_size * 0.85
            } else {
                t.editor_size * scale
            };
            let height = if blank {
                size_px * 1.35
            } else if heading > 0 {
                size_px * 1.42
            } else {
                t.line_height
            };
            let start = line.display(selected.start);
            let end = line.display(selected.end);
            let (runs, cursors) = presence::project(
                highlights(&line.spans, &t),
                &peers,
                |at| line.display(at),
                |at| self.page.index(at) == i,
            );
            let runs = overlay(runs, start..end, t.selection);
            let visible = if self.text.is_empty() {
                tr(cx, "untitled")
            } else {
                format!("{} ", line.text)
            };
            let text = StyledText::new(visible).with_highlights(runs);
            let layout = text.layout().clone();
            let editor = cx.entity();
            let scroll = self.scroll.clone();
            let caret = line.display(self.caret);
            let paint_cursor = focused && i == active;
            let accent = t.accent;
            let field = div()
                .flex_1()
                .min_w_0()
                .relative()
                .text_size(px(size_px))
                .line_height(px(height))
                .when(heading > 0, |s| s.font_weight(FontWeight::SEMIBOLD))
                .when(matches!(line.task, Some((_, true))), |s| {
                    s.line_through().text_color(rgb(t.muted))
                })
                .when(self.text.is_empty(), |s| s.text_color(rgb(t.muted)))
                .child(text)
                .child(
                    canvas(
                        |_, _, _| (),
                        move |_, _, window, cx| {
                            presence::paint(window, &layout, cursors);
                            if paint_cursor && let Some(p) = layout.position_for_index(caret) {
                                let h = layout.line_height();
                                window.paint_quad(fill(
                                    Bounds::new(
                                        p + point(px(0.), px(3.)),
                                        size(px(1.6), h - px(6.)),
                                    ),
                                    rgb(accent),
                                ));
                                if reveal && scroll.bounds().size.height > h {
                                    let area = scroll.bounds();
                                    let delta =
                                        p.y.clamp(area.top(), (area.bottom() - h).max(area.top()))
                                            - p.y;
                                    if delta != px(0.) {
                                        scroll.set_offset(scroll.offset() + point(px(0.), delta));
                                        window.request_animation_frame();
                                    }
                                }
                            }
                            editor.update(cx, |this, _| this.page.layouts[i] = Some(layout));
                        },
                    )
                    .absolute()
                    .inset_0(),
                );
            let mut item = div()
                .w_full()
                .flex()
                .flex_shrink_0()
                .cursor(CursorStyle::IBeam)
                .when(line.quote, |s| {
                    s.bg(rgb(t.selected))
                        .pl_4()
                        .pr_2()
                        .border_l_2()
                        .border_color(rgb(t.accent))
                })
                .when(line.code, |s| s.bg(rgb(t.surface)).px_3())
                .when(line.divider, |s| s.border_b_1().border_color(rgb(t.border)))
                .when(heading != 0, |s| s.mb(px(t.gap * 0.65)))
                .when(title, |s| {
                    s.pb(px(t.gap * 1.6))
                        .mb(px(t.gap * 2.))
                        .border_b_1()
                        .border_color(rgb(t.border))
                })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                        this.focus(window, cx);
                        window.request_virtual_keyboard();
                        this.dragging = true;
                        let line = &this.page.lines[i];
                        let Some(layout) = this.page.layouts[i].as_ref() else {
                            return;
                        };
                        let at = layout
                            .index_for_position(event.position)
                            .unwrap_or_else(|i| i)
                            .min(line.text.len());
                        let at = line.text.floor_char_boundary(at);
                        if event.click_count >= 3 {
                            this.select_range(line.visible(), window, cx);
                        } else if event.click_count == 2 && !line.text.is_empty() {
                            let index = at.min(line.text.len() - 1);
                            if let Some((start, word)) = line
                                .text
                                .split_word_bound_indices()
                                .find(|(i, w)| index < i + w.len())
                            {
                                this.select_range(
                                    line.offset(start, true)
                                        ..line.offset(start + word.len(), false),
                                    window,
                                    cx,
                                );
                            }
                        } else {
                            this.select(line.offset(at, true), event.modifiers.shift, window, cx);
                        }
                    }),
                );
            if let Some((check, done)) = line.task {
                item = item.child(
                    row().w(px(32.)).h(px(height)).child(
                        row()
                            .id(("task", i))
                            .size(px(17.))
                            .rounded(px(4.))
                            .border_1()
                            .role(gpui::Role::CheckBox)
                            .aria_label(line.text.clone())
                            .cursor_pointer()
                            .border_color(rgb(if done { t.accent } else { t.muted }))
                            .justify_center()
                            .when(done, |s| {
                                s.bg(rgb(t.accent)).child(icon("check", t.on_accent))
                            })
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _, window, cx| {
                                    cx.stop_propagation();
                                    this.focus(window, cx);
                                    this.apply(
                                        Change {
                                            range: check..check + 1,
                                            insert: if done { " " } else { "x" }.into(),
                                            next: (this.anchor, this.caret),
                                        },
                                        false,
                                        window,
                                        cx,
                                    );
                                }),
                            ),
                    ),
                );
            } else if let Some(label) = &line.bullet {
                item = item.child(
                    div()
                        .w(px(32.))
                        .text_color(rgb(t.accent))
                        .line_height(px(height))
                        .child(label.clone()),
                );
            }
            body = body.child(item.child(field));
        }

        let editor = cx.entity();
        let focus = self.focus.clone();
        let tail = div()
            .flex_1()
            .min_h(px(45.))
            .cursor(CursorStyle::IBeam)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    this.focus(window, cx);
                    let end = this.text.len();
                    this.select(end, false, window, cx);
                }),
            );
        let depth = if self.page.drawing {
            crate::blocks::PAGE_HEIGHT
        } else {
            self.page.depth
        };
        let dots = t.border;
        let inset = if window.viewport_size().width < px(660.) {
            14.
        } else {
            t.gap * 4.
        };
        let paper = column()
            .relative()
            .flex_shrink_0()
            .min_h_full()
            .w_full()
            .when(self.page.drawing, |s| {
                s.child(
                    canvas(
                        |_, _, _| (),
                        move |bounds, _, window, _| {
                            let y = (-bounds.top().as_f32() / 24.).floor().max(0.) as usize;
                            let rows =
                                (window.viewport_size().height.as_f32() / 24.).ceil() as usize + 2;
                            for j in y..y + rows {
                                for i in 0..(bounds.size.width.as_f32() / 24.) as usize {
                                    window.paint_quad(fill(
                                        Bounds::new(
                                            bounds.origin
                                                + point(
                                                    px(i as f32 * 24. + 12.),
                                                    px(j as f32 * 24. + 12.),
                                                ),
                                            size(px(1.5), px(1.5)),
                                        ),
                                        rgb(dots),
                                    ));
                                }
                            }
                        },
                    )
                    .absolute()
                    .inset_0(),
                )
            })
            .child(
                column()
                    .items_center()
                    .min_h(px(depth))
                    .flex_grow(1.)
                    .pt(px(t.gap * 3.))
                    .px(px(inset))
                    .child(body.max_w(px(t.editor_width)))
                    .child(tail.w_full()),
            )
            .when_some(self.page.layer.as_ref(), |s, view| {
                s.child(div().absolute().inset_0().child(view.clone()))
            });
        column()
            .id(("live", cx.entity_id()))
            .role(gpui::Role::MultilineTextInput)
            .size_full()
            .relative()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .font_family(t.editor_font)
            .text_size(px(t.editor_size))
            .text_color(rgb(t.ink))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .on_mouse_move(
                cx.listener(|this, event: &gpui::MouseMoveEvent, window, cx| {
                    if this.dragging && event.dragging() {
                        this.select(this.hit(event.position), true, window, cx);
                    }
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.dragging = false),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.dragging = false),
            )
            .child(paper)
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, cx| {
                        if focus.is_focused(window) {
                            window.handle_input(
                                &focus,
                                ElementInputHandler::new(bounds, editor),
                                cx,
                            );
                        }
                    },
                )
                .absolute()
                .inset_0(),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn page(source: &str) -> Page {
        Page {
            lines: project(source),
            ..Default::default()
        }
    }
    #[test]
    fn source_carets_leave_hidden_fields() {
        let source = "[Hello](https://site.test)\n\n```synap:table\n{\"id\":\"A\",\"source\":\"data/a.table.json\"}\n```\nNext";
        let p = page(source);
        assert_eq!(p.snap(source.find("site").unwrap()), 6);
        assert_eq!(
            p.snap(source.find("data").unwrap()),
            source.find("Next").unwrap()
        );
    }

    #[test]
    fn styles_do_not_rewrite_embedded_objects() {
        let fence = "\x60\x60\x60synap:table\n{\"id\":\"A\",\"source\":\"data/a.table.json\"}\n\x60\x60\x60";
        let source = format!("# First\n\n{fence}\n\n- Last");
        let change = page(&source)
            .format_selection(&source, 0..source.len(), Format::Bold)
            .unwrap();
        assert_eq!(
            change.insert,
            format!("# **First**\n\n{fence}\n\n- **Last**")
        );
    }
    #[test]
    fn deletion_skips_delimiters_and_keeps_graphemes_whole() {
        let text = "a **👩‍💻** z";
        let page = page(text);
        let cursor = text.find("** z").unwrap();
        assert_eq!(&text[page.adjacent(cursor, true)], "👩‍💻");
        assert_eq!(&text[page.adjacent(cursor, false)], " ");
        assert_eq!(page.selected_text(0..text.len()), "a 👩‍💻 z");
    }
}
