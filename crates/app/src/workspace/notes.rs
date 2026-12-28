//! Note actions keep the target ID separate from the open document.
use super::document::title;
use super::*;
use gpui::{MouseButton, Pixels, Point};

const ACTIONS: [&str; 5] = [
    "note-rename",
    "note-duplicate",
    "note-copy",
    "new-note",
    "note-trash",
];

#[derive(Default)]
pub(super) enum NoteActions {
    #[default]
    None,
    Menu {
        id: Uuid,
        position: Point<Pixels>,
        cursor: Option<usize>,
    },
    Rename {
        id: Uuid,
        field: Entity<Editor>,
        invalid: bool,
    },
    Trash(Vec<(Uuid, Option<String>)>),
}

impl NoteActions {
    pub(super) fn target(&self) -> Option<Uuid> {
        match self {
            Self::Menu { id, .. } | Self::Rename { id, .. } => Some(*id),
            _ => None,
        }
    }
}

impl Session {
    pub(super) fn open_actions(
        &mut self,
        id: Uuid,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.finish(window, cx) {
            return;
        }
        self.focus.focus(window, cx);
        self.actions = NoteActions::Menu {
            id,
            position,
            cursor: None,
        };
        cx.notify();
    }

    pub(super) fn open_trash(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.finish(window, cx) {
            return;
        }
        self.focus.focus(window, cx);
        // A missing file should not prevent the user from restoring other notes.
        self.actions = NoteActions::Trash(
            self.storage
                .trash_ids()
                .iter()
                .rev()
                .map(|&id| {
                    let label = self
                        .storage
                        .trashed_note(id)
                        .ok()
                        .map(|note| title(&note, cx));
                    (id, label)
                })
                .collect(),
        );
        cx.notify();
    }

    fn dismiss_actions(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.actions = NoteActions::None;
        if self.panel == Panel::Document && !self.compact_list {
            self.editor.update(cx, |field, cx| field.focus(window, cx));
        } else {
            self.focus.focus(window, cx);
        }
        cx.notify();
    }

    fn renamed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let NoteActions::Rename { id, field, invalid } = &mut self.actions else {
            return;
        };
        let id = *id;
        let name = field.read(cx).text().trim().to_owned();
        if name.is_empty() || name.contains(['\n', '\r']) {
            *invalid = true;
            cx.notify();
            return;
        }
        let mut next = self.book.clone();
        let result = next
            .rename(id, &name)
            .map_err(anyhow::Error::from)
            .and_then(|_| self.storage.save(&next));
        self.dismiss_actions(window, cx);
        match result {
            Ok(()) => {
                self.book = next;
                if self.book.current().id() == id {
                    self.show_current(window, cx);
                }
            }
            Err(error) => self.problem(error, cx),
        }
    }

    fn act(&mut self, action: &str, id: Uuid, window: &mut Window, cx: &mut Context<Self>) {
        self.dismiss_actions(window, cx);
        self.message = None;
        if action == "note-restore" {
            match self.storage.restore_note(&mut self.book, id) {
                Ok(()) => self.open_added(window, cx),
                Err(error) => self.problem(error, cx),
            }
            return;
        }
        let Some(note) = self.book.note(id) else {
            return;
        };
        match action {
            "new-note" => self.switch(None, window, cx),
            "note-copy" => {
                cx.write_to_clipboard(ClipboardItem::new_string(note.text().to_owned()));
                self.message = Some(tr(cx, "copied"));
            }
            "note-rename" => {
                let name = note.title();
                let field = cx.new(|cx| Editor::new(name, window, cx));
                field.update(cx, |e, cx| e.select_range(0..name.len(), window, cx));
                self.actions = NoteActions::Rename {
                    id,
                    field,
                    invalid: false,
                };
            }
            "note-duplicate" => {
                let name = format!("{} ({})", title(note, cx), tr(cx, "note-copy-suffix"));
                match self.storage.duplicate_note(&mut self.book, id, &name) {
                    Ok(()) => self.open_added(window, cx),
                    Err(error) => self.problem(error, cx),
                }
            }
            "note-trash" => {
                let selected = self.book.current().id() == id;
                match self.storage.trash_note(&mut self.book, id) {
                    Ok(()) => {
                        if selected {
                            self.show_current(window, cx)
                        }
                    }
                    Err(error) => self.problem(error, cx),
                }
            }
            _ => {}
        }
        cx.notify();
    }

    fn open_added(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search
            .update(cx, |field, cx| field.open("", window, cx));
        self.list.set_offset(Default::default());
        self.show_current(window, cx);
    }

    pub(super) fn note_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let key = event.keystroke.key.as_str();
        match (&mut self.actions, key) {
            (NoteActions::None, "f2") if self.panel == Panel::Document => {
                if self.finish(window, cx) {
                    self.act("note-rename", self.book.current().id(), window, cx);
                }
            }
            (NoteActions::None, _) => return false,
            (_, "escape") => self.dismiss_actions(window, cx),
            (NoteActions::Rename { .. }, "enter") => self.renamed(window, cx),
            (NoteActions::Rename { .. }, _) => return true, // pass normal typing on to the field
            (NoteActions::Menu { cursor, .. }, "up" | "down") => {
                let n = ACTIONS.len();
                *cursor = Some(if key == "down" {
                    cursor.map_or(0, |i| (i + 1) % n)
                } else {
                    cursor.map_or(n - 1, |i| (i + n - 1) % n)
                });
                cx.notify();
            }
            (NoteActions::Menu { id, cursor, .. }, "enter") => {
                let (id, action) = (*id, ACTIONS[cursor.unwrap_or_default()]);
                self.act(action, id, window, cx);
            }
            _ => {}
        }
        cx.stop_propagation();
        true
    }

    pub(super) fn note_overlay(
        &self,
        window: &Window,
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let size = window.viewport_size();
        let panel = column()
            .occlude()
            .bg(rgb(t.raised))
            .rounded(px(t.radius + 3.))
            .shadow_lg()
            .border_1()
            .border_color(rgb(t.border));
        let modal = !matches!(self.actions, NoteActions::Menu { .. });
        let width = (size.width - px(24.)).min(px(420.));
        let content = match &self.actions {
            NoteActions::None => return None,
            NoteActions::Menu {
                id,
                position,
                cursor,
            } => {
                let width = (size.width - px(16.)).min(px(t.ui_size * 11. + 74.));
                let height = px((t.ui_size + 18.) * ACTIONS.len() as f32 + 34.);
                let x = position.x.min(size.width - width - px(8.)).max(px(8.));
                let y = position.y.min(size.height - height - px(8.)).max(px(8.));
                let mut menu = column()
                    .id("actions")
                    .overflow_y_scroll()
                    .max_h(size.height - px(28.))
                    .gap(px(2.));
                for (i, key) in ACTIONS.iter().copied().enumerate() {
                    let id = *id;
                    if key == "note-trash" {
                        menu = menu.child(div().flex_shrink_0().h_px().bg(rgb(t.border)).my_1());
                    }
                    let color = if key == "note-trash" { t.danger } else { t.ink };
                    menu = menu.child(
                        control(("note-action", i), tr(cx, key), t)
                            .justify_start()
                            .text_color(rgb(color))
                            .when(*cursor == Some(i), |s| s.bg(rgb(t.hover)))
                            .child(glyph(key, color))
                            .child(tr(cx, key))
                            .when(key == "note-rename", |s| {
                                s.child(div().flex_1())
                                    .child(div().text_xs().text_color(rgb(t.muted)).child("F2"))
                            })
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.act(key, id, window, cx)
                            })),
                    );
                }
                panel
                    .absolute()
                    .left(x)
                    .top(y)
                    .w(width)
                    .p(px(5.))
                    .child(menu)
            }
            NoteActions::Rename { field, invalid, .. } => {
                panel
                    .w(width)
                    .p_5()
                    .gap_3()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(tr(cx, "note-rename")),
                    )
                    .child(
                        div()
                            .h(px(t.ui_size * 1.5 + 16.))
                            .p(px(7.))
                            .border_1()
                            .rounded(px(t.radius))
                            .border_color(rgb(if *invalid { t.danger } else { t.accent }))
                            .child(field.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(t.ui_size - 1.))
                            .text_color(rgb(if *invalid { t.danger } else { t.muted }))
                            .child(tr(
                                cx,
                                if *invalid {
                                    "note-invalid-title"
                                } else {
                                    "note-title-hint"
                                },
                            )),
                    )
                    .child(
                        row()
                            .justify_end()
                            .gap_2()
                            .child(button("cancel-rename", tr(cx, "cancel"), t).on_click(
                                cx.listener(|this, _, window, cx| this.dismiss_actions(window, cx)),
                            ))
                            .child(primary("save-name", tr(cx, "save"), t).on_click(
                                cx.listener(|this, _, window, cx| this.renamed(window, cx)),
                            )),
                    )
            }
            NoteActions::Trash(items) => {
                let mut list = column()
                    .id("bin")
                    .overflow_y_scroll()
                    .max_h(size.height * 0.55)
                    .gap_1();
                if items.is_empty() {
                    list = list.child(
                        div()
                            .py_2()
                            .text_color(rgb(t.muted))
                            .child(tr(cx, "note-trash-empty")),
                    );
                }
                for (i, (id, name)) in items.iter().enumerate() {
                    let id = *id;
                    list = list.child(
                        row()
                            .gap_2()
                            .flex_shrink_0()
                            .child(icon("note", t.muted))
                            .child(div().flex_1().min_w_0().truncate().child(
                                name.clone().unwrap_or_else(|| {
                                    format!("{} · {id}", tr(cx, "note-unavailable"))
                                }),
                            ))
                            .when(name.is_some(), |s| {
                                s.child(
                                    button(("restore", i), tr(cx, "note-restore"), t)
                                        .text_color(rgb(t.accent))
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.act("note-restore", id, window, cx)
                                        })),
                                )
                            }),
                    );
                }
                panel
                    .w(width)
                    .p_4()
                    .gap_3()
                    .child(
                        row()
                            .justify_between()
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(tr(cx, "note-trash-list")),
                            )
                            .child(
                                control("dismiss-trash", tr(cx, "close"), t)
                                    .child(icon("close", t.muted))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.dismiss_actions(window, cx)
                                    })),
                            ),
                    )
                    .child(list)
            }
        };
        let mut shade = div().absolute().inset_0().occlude();
        if modal {
            shade = shade.bg(gpui::rgba(0x00000055));
        }
        for button in [MouseButton::Left, MouseButton::Right] {
            shade = shade.on_mouse_down(
                button,
                cx.listener(|this, _, window, cx| {
                    cx.stop_propagation();
                    this.dismiss_actions(window, cx);
                }),
            );
        }
        Some(
            row()
                .absolute()
                .inset_0()
                .justify_center()
                .child(shade)
                .child(content),
        )
    }
}

pub(super) fn glyph(key: &str, color: u32) -> gpui::Svg {
    let path = match key {
        "note-rename" => "M4 20L5 15L17 3L21 7L9 19L4 20ZM14 6L18 10M13 20H21",
        "note-duplicate" => "M4 16V4H16M8 8H20V20H8ZM11 14H17M14 11V17",
        "note-copy" => "M9 5H5V21H19V5H15M9 3H15V7H9ZM9 11H15M9 15H13",
        "note-trash" => "M3 6H21M6 6L7 21H17L18 6M9 6V3H15V6M10 10V17M14 10V17",
        "new-note" => return icon("new", color),
        _ => "M4 12H5M11 12H12M18 12H19",
    };
    let stroke = if key == "more" { 3.2 } else { 1.7 };
    let data = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><path d="{path}" fill="none" stroke="black" stroke-width="{stroke}" stroke-linecap="round" stroke-linejoin="round"/></svg>"#
    );
    gpui::svg()
        .data(data.as_bytes())
        .text_color(rgb(color))
        .size(px(17.))
        .flex_shrink_0()
}
