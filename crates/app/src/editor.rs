//! Shared GPUI input for notes and inline forms. UTF-16 at the platform boundary.
mod commands;
mod live;
mod presence;

use crate::design::{Theme, theme, tr};
pub use commands::Format;
use commands::{Change, History, format_change};
use gpui::{
    Bounds, ClipboardItem, Context, CursorStyle, ElementInputHandler, EntityInputHandler,
    EventEmitter, FocusHandle, HighlightStyle, KeyDownEvent, MouseButton, Pixels, Point,
    ScrollHandle, StyledText, TextLayout, UTF16Selection, Window, canvas, div, fill, point,
    prelude::*, px, rgb, size,
};
use std::ops::Range;
use synapbuddy_core::markdown::{Span, live_spans};
use unicode_segmentation::UnicodeSegmentation;

pub struct Changed;
impl EventEmitter<Changed> for Editor {}
pub struct RequestLink;
impl EventEmitter<RequestLink> for Editor {}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Plain,
    Live,
    Source,
}

pub struct Editor {
    focus: FocusHandle,
    text: String,
    anchor: usize,
    caret: usize,
    peers: Vec<(String, usize, usize)>,
    marked: Option<Range<usize>>,
    layout: Option<TextLayout>,
    scroll: ScrollHandle,
    reveal: bool,
    dragging: bool,
    history: History,
    mode: Mode,
    syntax: Option<Vec<Span>>,
    placeholder: String,
    pub(crate) label_style: Option<(f32, u32)>,
    page: live::Page,
    pending: Option<Format>,
    resume_style: Option<Format>,
}

impl Editor {
    pub fn new(text: &str, _: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        Self {
            focus,
            text: text.to_owned(),
            anchor: 0,
            caret: 0,
            peers: Vec::new(),
            marked: None,
            layout: None,
            scroll: ScrollHandle::new(),
            reveal: false,
            dragging: false,
            history: History::default(),
            mode: Mode::Plain,
            syntax: None,
            placeholder: String::new(),
            label_style: None,
            page: Default::default(),
            pending: None,
            resume_style: None,
        }
    }

    pub fn set_placeholder(&mut self, value: String) {
        self.placeholder = value;
    }

    pub fn set_live(&mut self, live: bool, cx: &mut Context<Self>) {
        self.mode = if live { Mode::Live } else { Mode::Source };
        self.project();
        if live {
            self.caret = self.page.snap(self.caret);
            self.anchor = self.page.snap(self.anchor);
        }
        self.layout = None;
        self.reveal = true;
        cx.notify();
    }

    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(window, cx);
    }

    pub fn select_range(
        &mut self,
        range: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.text.get(range.clone()).is_none() {
            return;
        }
        self.focus(window, cx);
        self.anchor = range.start;
        self.select(range.end, true, window, cx);
    }

    pub fn format(&mut self, command: Format, window: &mut Window, cx: &mut Context<Self>) {
        self.focus(window, cx);
        if self.marked.is_some() {
            return;
        }
        let range = self.selection();
        if self.mode == Mode::Live && !matches!(command, Format::Undo | Format::Redo) {
            if command == Format::Link {
                cx.emit(RequestLink);
            } else if range.is_empty()
                && matches!(command, Format::Bold | Format::Italic | Format::Code)
            {
                self.toggle_typing(command, window, cx);
            } else if let Some(change) = self.page.format_selection(&self.text, range, command) {
                self.apply(change, false, window, cx);
            }
            return;
        }
        if let Some(change) = format_change(&self.text, range, command) {
            self.apply(change, false, window, cx);
        } else {
            let mut cursor = (self.anchor, self.caret);
            if self
                .history
                .step(&mut self.text, &mut cursor, command == Format::Redo)
            {
                (self.anchor, self.caret) = cursor;
                self.changed(window, cx);
            }
        }
    }

    pub fn replace_range(
        &mut self,
        range: Range<usize>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.text.get(range.clone()).is_some() {
            self.apply(Change::replace(range, text), false, window, cx);
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn open(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.peers.clear();
        self.text = text.to_owned();
        self.project();
        self.layout = None;
        self.marked = None;
        self.history = History::default();
        self.syntax = None;
        self.dragging = false;
        self.anchor = 0;
        self.caret = 0;
        self.scroll.set_offset(Point::default());
        self.focus.focus(window, cx);
        window.notify_text_input_changed(&self.focus);
        cx.notify();
    }

    pub fn receive(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.text == text {
            return;
        }
        let common = self
            .text
            .bytes()
            .zip(text.bytes())
            .take_while(|(a, b)| a == b)
            .count();
        let suffix = self
            .text
            .bytes()
            .rev()
            .zip(text.bytes().rev())
            .take_while(|(a, b)| a == b)
            .count()
            .min(self.text.len().min(text.len()) - common);
        let map = |i: usize| {
            text.floor_char_boundary(if i <= common {
                i
            } else if i >= self.text.len() - suffix {
                text.len() - (self.text.len() - i)
            } else {
                i.min(text.len() - suffix)
            })
        };
        self.anchor = map(self.anchor);
        self.caret = map(self.caret);
        self.text = text.into();
        self.history = History::default();
        self.layout = None;
        self.marked = None;
        self.syntax = None;
        self.pending = None;
        self.resume_style = None;
        self.project();
        if self.mode == Mode::Live {
            self.anchor = self.page.snap(self.anchor);
            self.caret = self.page.snap(self.caret);
        }
        window.notify_text_input_changed(&self.focus);
        cx.notify();
    }

    pub fn selection(&self) -> Range<usize> {
        self.anchor.min(self.caret)..self.anchor.max(self.caret)
    }

    fn select(&mut self, to: usize, extend: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.pending = None;
        self.resume_style = None;
        self.caret = to;
        if !extend {
            self.anchor = to;
        }
        self.reveal = true;
        window.notify_text_selection_changed(&self.focus);
        cx.notify();
    }

    fn hit(&self, position: Point<Pixels>) -> usize {
        if self.mode == Mode::Live {
            return self.page.hit(position).unwrap_or(self.caret);
        }
        let Some(layout) = &self.layout else {
            return self.caret;
        };
        let index = layout.index_for_position(position).unwrap_or_else(|i| i);
        self.text.floor_char_boundary(index.min(self.text.len()))
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.marked.is_some() || !self.focus.is_focused(window) {
            return;
        }
        let key = event.keystroke.key.as_str();
        let mods = event.keystroke.modifiers;
        let range = self.selection();
        if mods.secondary(cx) && !mods.alt {
            match key {
                "home" | "end" => {
                    let end = if key == "home" { 0 } else { self.text.len() };
                    let to = if self.mode == Mode::Live && end == 0 {
                        self.page.line(0).visible().start
                    } else {
                        end
                    };
                    self.select(to, mods.shift, window, cx);
                }
                "left" | "right" => {
                    let back = key == "left";
                    let to = if self.mode == Mode::Live {
                        let line = self.page.line(self.caret);
                        let at = line.display(self.caret);
                        let next = word_step(&line.text, at, back);
                        if next == at {
                            let step = self.page.adjacent(self.caret, back);
                            if back { step.start } else { step.end }
                        } else {
                            line.offset(next, back)
                        }
                    } else {
                        word_step(&self.text, self.caret, back)
                    };
                    self.select(to, mods.shift, window, cx);
                }
                "z" if !mods.shift => self.format(Format::Undo, window, cx),
                "z" | "y" => self.format(Format::Redo, window, cx),
                "b" if self.mode != Mode::Plain => self.format(Format::Bold, window, cx),
                "i" if self.mode != Mode::Plain => self.format(Format::Italic, window, cx),
                "k" if self.mode != Mode::Plain => self.format(Format::Link, window, cx),
                "e" if self.mode != Mode::Plain => self.format(Format::Code, window, cx),
                "2" if mods.shift && self.mode != Mode::Plain => {
                    self.format(Format::Heading, window, cx)
                }
                "8" if mods.shift && self.mode != Mode::Plain => {
                    self.format(Format::Bullet, window, cx)
                }
                "." if mods.shift && self.mode != Mode::Plain => {
                    self.format(Format::Quote, window, cx)
                }
                "a" => {
                    self.select_range(0..self.text.len(), window, cx);
                }
                "c" | "x" if !range.is_empty() => {
                    let copied = if self.mode == Mode::Live {
                        self.page.selected_text(range.clone())
                    } else {
                        self.text[range].to_owned()
                    };
                    cx.write_to_clipboard(ClipboardItem::new_string(copied));
                    if key == "x" {
                        self.replace_text_in_range(None, "", window, cx);
                    }
                }
                // The web backend delivers paste through EntityInputHandler directly.
                #[cfg(not(target_family = "wasm"))]
                "v" => {
                    if let Some(item) = cx.read_from_clipboard() {
                        self.paste(item, window, cx);
                    }
                }
                _ => return,
            }
        } else if mods.alt || mods.control || mods.platform {
            return;
        } else if self.mode == Mode::Live {
            if !self.live_key(key, mods.shift, window, cx) {
                return;
            }
        } else {
            let previous = || {
                self.text[..self.caret]
                    .grapheme_indices(true)
                    .next_back()
                    .map_or(0, |(i, _)| i)
            };
            let next = || {
                self.caret
                    + self.text[self.caret..]
                        .graphemes(true)
                        .next()
                        .map_or(0, str::len)
            };
            match key {
                "enter" => self.replace_text_in_range(None, "\n", window, cx),
                "backspace" | "delete" => {
                    let deletion = match (range.is_empty(), key) {
                        (true, "backspace") => previous()..self.caret,
                        (true, _) => self.caret..next(),
                        _ => range,
                    };
                    if !deletion.is_empty() {
                        self.replace_range(deletion, "", window, cx);
                    }
                }
                _ => {
                    let collapse = !mods.shift && !range.is_empty();
                    let to = match key {
                        "left" if collapse => range.start,
                        "right" if collapse => range.end,
                        "left" => previous(),
                        "right" => next(),
                        "home" => self.text[..self.caret].rfind('\n').map_or(0, |i| i + 1),
                        "end" => self.text[self.caret..]
                            .find('\n')
                            .map_or(self.text.len(), |i| self.caret + i),
                        "up" | "down" => {
                            let Some(layout) = &self.layout else { return };
                            let Some(pos) = layout.position_for_index(self.caret) else {
                                return;
                            };
                            let lines = if key == "up" { -0.5 } else { 1.5 };
                            self.hit(point(pos.x, pos.y + layout.line_height() * lines))
                        }
                        _ => return,
                    };
                    self.select(to, mods.shift, window, cx);
                }
            }
        }
        cx.stop_propagation();
    }

    fn utf16(&self, index: usize) -> usize {
        self.text[..index].encode_utf16().count()
    }

    fn edit(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        mark: bool,
        selected: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut range = range
            .map(|r| bytes(&self.text, r))
            .or_else(|| self.marked.clone())
            .unwrap_or_else(|| self.selection());
        if self.mode == Mode::Live && !mark && self.marked.is_none() {
            if range.is_empty() && !text.is_empty() && self.page.line(range.start).embed.is_some() {
                let at = self.page.line(range.start).source.end;
                self.apply(
                    Change::replace(at..at, format!("\n{text}")),
                    false,
                    window,
                    cx,
                );
                return;
            }
            if range.is_empty()
                && !text.is_empty()
                && !text.contains(['\n', '\r'])
                && let Some(cmd) = self.resume_style.take()
            {
                let marker = live::token(cmd);
                let left = &self.text[..range.start];
                let before = left.trim_end_matches([' ', '\t']);
                if before.ends_with(marker) && !text.starts_with(char::is_whitespace) {
                    let at = before.len() - marker.len();
                    let insert = format!("{}{text}{marker}", &left[before.len()..]);
                    let cursor = at + insert.len() - marker.len();
                    self.apply(
                        Change {
                            range: at..range.start,
                            insert,
                            next: (cursor, cursor),
                        },
                        false,
                        window,
                        cx,
                    );
                    return;
                }
            }
            if range.is_empty() && text.starts_with(char::is_whitespace) {
                // A space before a closing delimiter would invalidate emphasis.
                let line = self.page.line(range.start);
                let at = line.display(range.start);
                let outside = if at == line.text.len() {
                    line.source.end
                } else {
                    line.offset(at, true)
                };
                if outside > range.start && line.spans.iter().any(|span| span.range.end == at) {
                    let marker = &self.text[range.start..outside];
                    if let Some(cmd) = [Format::Bold, Format::Italic, Format::Code]
                        .into_iter()
                        .find(|c| live::token(*c) == marker)
                        && text == " "
                    {
                        self.apply(Change::replace(outside..outside, text), false, window, cx);
                        self.resume_style = Some(cmd);
                        cx.notify();
                        return;
                    }
                    range = outside..outside;
                }
            }
            if range.is_empty() && self.pending.is_some() && text == " " {
                let pending = self.pending.take();
                self.apply(Change::replace(range, text), false, window, cx);
                self.pending = pending;
                return;
            }
            if let Some(command) = self.pending.take()
                && !text.is_empty()
                && !text.contains(['\n', '\r'])
            {
                let token = live::token(command);
                let end = range.start + token.len() + text.len();
                self.apply(
                    Change {
                        range,
                        insert: format!("{token}{text}{token}"),
                        next: (end, end),
                    },
                    false,
                    window,
                    cx,
                );
                return;
            }
            if text.is_empty() {
                range = self.page.cleanup(range);
            }
        }
        let start = range.start;
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        let selection = selected
            .map(|r| bytes(&text, r))
            .unwrap_or(text.len()..text.len());
        let change = Change {
            range,
            insert: text,
            next: (start + selection.start, start + selection.end),
        };
        self.apply(change, mark, window, cx);
    }

    fn apply(&mut self, change: Change, mark: bool, window: &mut Window, cx: &mut Context<Self>) {
        let continuing = self.marked.as_ref() == Some(&change.range);
        let start = change.range.start;
        self.marked =
            (mark && !change.insert.is_empty()).then_some(start..start + change.insert.len());
        let mut cursor = (self.anchor, self.caret);
        self.history
            .apply(&mut self.text, &mut cursor, change, continuing);
        (self.anchor, self.caret) = cursor;
        self.changed(window, cx);
    }

    fn changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.project();
        self.syntax = None;
        self.layout = None;
        self.reveal = true;
        window.notify_text_input_changed(&self.focus);
        cx.emit(Changed);
        cx.notify();
    }
}

fn word_step(text: &str, at: usize, back: bool) -> usize {
    if back {
        text[..at]
            .unicode_word_indices()
            .next_back()
            .map_or(0, |(start, _)| start)
    } else {
        text[at..]
            .unicode_word_indices()
            .next()
            .map_or(text.len(), |(start, word)| at + start + word.len())
    }
}

fn bytes(text: &str, range: Range<usize>) -> Range<usize> {
    let offset = |units: usize| {
        let mut count = 0;
        for (index, ch) in text.char_indices() {
            count += ch.len_utf16();
            if count > units {
                return index;
            }
        }
        text.len()
    };
    let start = offset(range.start);
    start..offset(range.end).max(start)
}

impl EntityInputHandler for Editor {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let r = bytes(&self.text, range);
        *adjusted = Some(self.utf16(r.start)..self.utf16(r.end));
        Some(self.text[r].to_owned())
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let r = self.selection();
        Some(UTF16Selection {
            range: self.utf16(r.start)..self.utf16(r.end),
            reversed: self.anchor > self.caret,
        })
    }

    fn set_selected_text_range(
        &mut self,
        range: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let r = bytes(&self.text, range);
        self.anchor = r.start;
        self.select(r.end, true, window, cx);
    }

    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.utf16(self.text.len()))
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked
            .as_ref()
            .map(|r| self.utf16(r.start)..self.utf16(r.end))
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.marked = None;
        window.notify_text_input_changed(&self.focus);
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.edit(range, text, false, None, window, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.edit(range, text, true, selected, window, cx);
    }

    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let r = bytes(&self.text, range);
        if self.mode == Mode::Live {
            let (origin, height) = self.page.position(r.start)?;
            return Some(Bounds::new(origin, size(px(1.), height)));
        }
        let layout = self.layout.as_ref()?;
        let start = layout.position_for_index(r.start)?;
        let end = layout.position_for_index(r.end)?;
        Some(Bounds::new(
            start,
            size((end.x - start.x).max(px(1.)), layout.line_height()),
        ))
    }

    fn character_index_for_point(
        &mut self,
        pos: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        Some(self.utf16(self.hit(pos)))
    }
}

type Run = (Range<usize>, HighlightStyle);

/// Shared by the reading view and the inline editor. Ranges in one run list
/// refer to exactly one string and never overlap.
pub fn highlights(spans: &[Span], t: &Theme) -> Vec<Run> {
    spans
        .iter()
        .map(|span| {
            let style = &span.style;
            let link = style.link.is_some();
            let highlight = HighlightStyle {
                font_weight: style.bold.then_some(gpui::FontWeight::SEMIBOLD),
                font_style: style.italic.then_some(gpui::FontStyle::Italic),
                color: link.then(|| rgb(t.accent).into()),
                underline: link.then(|| gpui::UnderlineStyle {
                    thickness: px(1.),
                    ..Default::default()
                }),
                strikethrough: style.strike.then(|| gpui::StrikethroughStyle {
                    thickness: px(1.),
                    ..Default::default()
                }),
                background_color: style.code.then(|| rgb(t.selected).into()),
                ..Default::default()
            };
            (span.range.clone(), highlight)
        })
        .collect()
}

/// Split highlighting at selection boundaries and preserve underlying styles.
fn overlay(runs: Vec<Run>, selection: Range<usize>, color: u32) -> Vec<Run> {
    if selection.is_empty() {
        return runs;
    }
    let paint = |mut style: HighlightStyle| {
        style.background_color = Some(rgb(color).into());
        style
    };
    let mut result = Vec::new();
    let mut at = selection.start;
    for (range, style) in runs {
        let start = range.start.max(selection.start);
        let end = range.end.min(selection.end);
        if at < range.start {
            let gap_end = range.start.min(selection.end);
            if at < gap_end {
                result.push((at..gap_end, paint(HighlightStyle::default())));
            }
            at = gap_end;
        }
        if start >= end {
            result.push((range, style));
            continue;
        }
        if range.start < start {
            result.push((range.start..start, style));
        }
        result.push((start..end, paint(style)));
        at = end;
        if range.end > end {
            result.push((end..range.end, style));
        }
    }
    if at < selection.end {
        result.push((at..selection.end, paint(HighlightStyle::default())));
    }
    result
}

impl Render for Editor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.mode == Mode::Live {
            return self.render_live(window, cx);
        }
        let selection = self.selection();
        let t = theme(cx);
        let plain = self.mode == Mode::Plain;
        let runs = if self.mode == Mode::Source {
            let syntax = self.syntax.get_or_insert_with(|| live_spans(&self.text));
            highlights(syntax, &t)
        } else {
            Vec::new()
        };
        let peers = self.collaborators(&t);
        let (runs, cursors) = presence::project(runs, &peers, |i| i, |_| true);
        let runs = overlay(runs, selection, t.selection);
        // Keep the last line measurable, even when it is empty.
        let placeholder = if self.placeholder.is_empty() && !plain {
            tr(cx, "editor-placeholder")
        } else {
            self.placeholder.clone()
        };
        let text = if self.text.is_empty() && !placeholder.is_empty() {
            StyledText::new(placeholder.clone())
        } else {
            StyledText::new(format!("{} ", self.text)).with_highlights(runs)
        };
        let layout = text.layout().clone();
        let focus = self.focus.clone();
        let editor = cx.entity();
        let caret = self.caret;
        let reveal = std::mem::take(&mut self.reveal);
        let scroll = self.scroll.clone();
        let previous_size = scroll.bounds().size;
        div()
            .id(("editor", cx.entity_id()))
            .role(gpui::Role::MultilineTextInput)
            .aria_placeholder(placeholder)
            .aria_value(self.text.clone())
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .track_focus(&self.focus)
            .cursor(CursorStyle::IBeam)
            .font_family(if plain { t.ui_font } else { t.editor_font })
            .text_size(px(if plain { t.ui_size } else { t.editor_size }))
            .line_height(px(if plain {
                t.ui_size * 1.5
            } else {
                t.line_height
            }))
            .text_color(rgb(if self.text.is_empty() { t.muted } else { t.ink }))
            .when_some(self.label_style, |s, (size, color)| {
                s.text_size(px(size))
                    .line_height(px(size * 1.25))
                    .text_color(rgb(color))
            })
            .on_key_down(cx.listener(Self::key))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &gpui::MouseDownEvent, window, cx| {
                    if this.label_style.is_some() {
                        cx.stop_propagation();
                    }
                    this.focus.focus(window, cx);
                    window.request_virtual_keyboard();
                    this.dragging = true;
                    let at = this.hit(event.position);
                    if event.click_count >= 3 {
                        let start = this.text[..at].rfind('\n').map_or(0, |i| i + 1);
                        let end = this.text[at..]
                            .find('\n')
                            .map_or(this.text.len(), |i| i + at);
                        this.select_range(start..end, window, cx);
                    } else if event.click_count == 2 && !this.text.is_empty() {
                        let index = at.min(this.text.len() - 1);
                        if let Some((start, word)) = this
                            .text
                            .split_word_bound_indices()
                            .find(|(i, w)| index < i + w.len())
                        {
                            this.select_range(start..start + word.len(), window, cx);
                        }
                    } else {
                        this.select(at, event.modifiers.shift, window, cx);
                    }
                }),
            )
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
            .child(
                div()
                    .relative()
                    .w_full()
                    .when(!plain, |s| s.pb(px(t.gap * 4.)))
                    .child(text)
                    .child(
                        canvas(
                            |_, _, _| (),
                            move |bounds, _, window, cx| {
                                window.handle_input(
                                    &focus,
                                    ElementInputHandler::new(bounds, editor.clone()),
                                    cx,
                                );
                                presence::paint(window, &layout, cursors);
                                if focus.is_focused(window)
                                    && let Some(pos) = layout.position_for_index(caret)
                                {
                                    let height = layout.line_height();
                                    window.paint_quad(fill(
                                        Bounds::new(
                                            pos + point(px(0.), px(3.)),
                                            size(px(1.5), height - px(6.)),
                                        ),
                                        rgb(t.accent),
                                    ));
                                    let area = scroll.bounds();
                                    if reveal || area.size != previous_size {
                                        let delta = pos.y.clamp(
                                            area.top(),
                                            (area.bottom() - height).max(area.top()),
                                        ) - pos.y;
                                        if delta != px(0.) {
                                            scroll
                                                .set_offset(scroll.offset() + point(px(0.), delta));
                                            window.request_animation_frame();
                                        }
                                    }
                                }
                                editor.update(cx, |this, _| this.layout = Some(layout));
                            },
                        )
                        .absolute()
                        .inset_0(),
                    ),
            )
            .into_any_element()
    }
}

#[test]
fn selection_crossing_style_boundaries_is_disjoint_and_complete() {
    let style = HighlightStyle {
        font_weight: Some(gpui::FontWeight::SEMIBOLD),
        ..Default::default()
    };
    for start in 0..=10 {
        for end in start..=10 {
            let spans = overlay(vec![(1..3, style), (5..9, style)], start..end, 0xff00ff);
            assert!(spans.windows(2).all(|p| p[0].0.end <= p[1].0.start));
            for index in 0..10 {
                let active = spans
                    .iter()
                    .find(|(r, _)| r.contains(&index))
                    .map(|(_, s)| *s)
                    .unwrap_or_default();
                assert_eq!(
                    active.background_color.is_some(),
                    (start..end).contains(&index)
                );
                assert_eq!(
                    active.font_weight.is_some(),
                    (1..3).contains(&index) || (5..9).contains(&index)
                );
            }
        }
    }
}

#[test]
fn utf16_positions_respect_unicode_boundaries() {
    let text = "a🪴ż";
    assert_eq!(&text[bytes(text, 1..3)], "🪴");
    assert_eq!(&text[bytes(text, 3..99)], "ż");
    assert_eq!(bytes(text, 2..2), 1..1);
}
