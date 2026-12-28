//! Small plain-text view. Byte offsets internally, UTF-16 at the platform boundary.
use gpui::{
    Bounds, ClipboardItem, Context, CursorStyle, ElementInputHandler, EntityInputHandler,
    EventEmitter, FocusHandle, HighlightStyle, KeyDownEvent, MouseButton, Pixels, Point,
    ScrollHandle, StyledText, TextLayout, UTF16Selection, Window, canvas, div, fill, point,
    prelude::*, px, rgb, size,
};
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

pub struct Changed;
impl EventEmitter<Changed> for Editor {}

pub struct Editor {
    focus: FocusHandle,
    text: String,
    anchor: usize,
    caret: usize,
    marked: Option<Range<usize>>,
    layout: Option<TextLayout>,
    scroll: ScrollHandle,
    reveal: bool,
    dragging: bool,
}

impl Editor {
    pub fn new(text: &str, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        Self {
            focus,
            text: text.to_owned(),
            anchor: 0,
            caret: 0,
            marked: None,
            layout: None,
            scroll: ScrollHandle::new(),
            reveal: false,
            dragging: false,
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn open(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.text = text.to_owned();
        self.layout = None;
        self.marked = None;
        self.anchor = 0;
        self.caret = 0;
        self.scroll.set_offset(Point::default());
        self.focus.focus(window, cx);
        window.notify_text_input_changed(&self.focus);
        cx.notify();
    }

    fn selection(&self) -> Range<usize> {
        self.anchor.min(self.caret)..self.anchor.max(self.caret)
    }

    fn select(&mut self, to: usize, extend: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.caret = to;
        if !extend {
            self.anchor = to;
        }
        self.reveal = true;
        window.notify_text_selection_changed(&self.focus);
        cx.notify();
    }

    fn hit(&self, position: Point<Pixels>) -> usize {
        let Some(layout) = &self.layout else {
            return self.caret;
        };
        let index = layout.index_for_position(position).unwrap_or_else(|i| i);
        self.text.floor_char_boundary(index.min(self.text.len()))
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.marked.is_some() {
            return;
        }
        let key = event.keystroke.key.as_str();
        let mods = event.keystroke.modifiers;
        let range = self.selection();
        if mods.secondary(cx) && !mods.alt {
            match key {
                "a" => {
                    self.anchor = 0;
                    self.select(self.text.len(), true, window, cx);
                }
                "c" | "x" if !range.is_empty() => {
                    cx.write_to_clipboard(ClipboardItem::new_string(self.text[range].to_owned()));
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
                    if range.is_empty() {
                        self.anchor = if key == "backspace" {
                            previous()
                        } else {
                            next()
                        };
                    }
                    if self.anchor != self.caret {
                        self.replace_text_in_range(None, "", window, cx);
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
        let range = range
            .map(|r| bytes(&self.text, r))
            .or_else(|| self.marked.take())
            .unwrap_or_else(|| self.selection());
        let start = range.start;
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        self.text.replace_range(range, &text);
        self.marked = (mark && !text.is_empty()).then_some(start..start + text.len());
        let selection = selected
            .map(|r| bytes(&text, r))
            .unwrap_or(text.len()..text.len());
        self.anchor = start + selection.start;
        self.caret = start + selection.end;
        self.layout = None;
        self.reveal = true;
        window.notify_text_input_changed(&self.focus);
        cx.emit(Changed);
        cx.notify();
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
        let layout = self.layout.as_ref()?;
        let r = bytes(&self.text, range);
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

impl Render for Editor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let selection = self.selection();
        // GPUI takes sorted, non-overlapping byte ranges for highlights.
        let title_end = self.text.find('\n').unwrap_or(self.text.len());
        let mut edges = [
            0,
            title_end,
            selection.start,
            selection.end,
            self.text.len(),
        ];
        edges.sort_unstable();
        let runs = edges
            .windows(2)
            .filter(|pair| pair[0] < pair[1])
            .map(|pair| {
                let style = HighlightStyle {
                    font_weight: (pair[0] < title_end).then_some(gpui::FontWeight::SEMIBOLD),
                    background_color: selection.contains(&pair[0]).then(|| rgb(0xded8ff).into()),
                    ..Default::default()
                };
                (pair[0]..pair[1], style)
            });
        // Keep the last line measurable, even when it is empty.
        let text = if self.text.is_empty() {
            StyledText::new("Start writing…")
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
            .id("editor")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .track_focus(&self.focus)
            .cursor(CursorStyle::IBeam)
            .text_size(px(17.))
            .line_height(px(29.))
            .text_color(rgb(if self.text.is_empty() {
                0x898699
            } else {
                0x34333e
            }))
            .on_key_down(cx.listener(Self::key))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &gpui::MouseDownEvent, window, cx| {
                    this.focus.focus(window, cx);
                    window.request_virtual_keyboard();
                    this.dragging = true;
                    this.select(this.hit(event.position), event.modifiers.shift, window, cx);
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
                div().relative().w_full().pb_8().child(text).child(
                    canvas(
                        |_, _, _| (),
                        move |bounds, _, window, cx| {
                            window.handle_input(
                                &focus,
                                ElementInputHandler::new(bounds, editor.clone()),
                                cx,
                            );
                            if focus.is_focused(window)
                                && let Some(pos) = layout.position_for_index(caret)
                            {
                                let height = layout.line_height();
                                window.paint_quad(fill(
                                    Bounds::new(
                                        pos + point(px(0.), px(3.)),
                                        size(px(1.5), height - px(6.)),
                                    ),
                                    rgb(0x7055cc),
                                ));
                                let area = scroll.bounds();
                                if reveal || area.size != previous_size {
                                    let delta = pos.y.clamp(
                                        area.top(),
                                        (area.bottom() - height).max(area.top()),
                                    ) - pos.y;
                                    if delta != px(0.) {
                                        scroll.set_offset(scroll.offset() + point(px(0.), delta));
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
    }
}

#[test]
fn utf16_positions_respect_unicode_boundaries() {
    let text = "a🪴ż";
    assert_eq!(&text[bytes(text, 1..3)], "🪴");
    assert_eq!(&text[bytes(text, 3..99)], "ż");
    assert_eq!(bytes(text, 2..2), 1..1);
}
