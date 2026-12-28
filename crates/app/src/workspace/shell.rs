use super::document::title;
use super::*;
use gpui::MouseButton;

impl Session {
    pub(super) fn narrow(&self, window: &Window, cx: &App) -> bool {
        window.viewport_size().width < px(theme(cx).sidebar_width + 440.)
    }

    pub(super) fn toggle(&self, t: &Theme, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        control("sidebar", tr(cx, "open-list"), t)
            .child(icon("panel", t.muted))
            .on_click(cx.listener(|this, _, window, cx| {
                if this.narrow(window, cx) {
                    this.compact_list = true;
                } else {
                    this.sidebar = !this.sidebar;
                }
                cx.notify();
            }))
    }

    fn sidebar(&self, narrow: bool, t: &Theme, cx: &mut Context<Self>) -> Div {
        let ring = |x, y| {
            div()
                .absolute()
                .left(px(x))
                .top(px(y))
                .size(px(13.))
                .rounded_full()
                .border_2()
                .border_color(rgb(t.on_accent))
        };
        let logo = div()
            .relative()
            .size(px(32.))
            .rounded(px(10.))
            .bg(rgb(t.accent))
            .child(ring(6., 13.))
            .child(ring(13., 6.));
        let query = self.search.read(cx).text().trim().to_lowercase();
        let mut list = column()
            .id("notes")
            .flex_1()
            .min_h_0()
            .gap_1()
            .overflow_y_scroll()
            .track_scroll(&self.list);
        let mut count = 0;
        for note in self.book.notes().iter().rev() {
            if !query.is_empty() && !note.text().to_lowercase().contains(&query) {
                continue;
            }
            count += 1;
            let id = note.id();
            let active = self.actions.target().map_or_else(
                || id == self.book.current().id() && self.panel == Panel::Document,
                |target| target == id,
            );
            let label = title(note, cx);
            list = list.child(
                control(SharedString::from(id.to_string()), label.clone(), t)
                    .w_full()
                    .h(px(t.ui_size + 23.))
                    .justify_start()
                    .gap(px(t.gap))
                    .when(active, |s| {
                        s.bg(rgb(t.selected))
                            .text_color(rgb(t.accent))
                            .font_weight(FontWeight::SEMIBOLD)
                    })
                    .child(icon("note", if active { t.accent } else { t.muted }))
                    .pr_1()
                    .child(div().flex_1().min_w_0().truncate().child(label))
                    .child(
                        control(
                            SharedString::from(format!("more-{id}")),
                            tr(cx, "note-actions"),
                            t,
                        )
                        .px_0()
                        .size(px(t.ui_size + 10.))
                        .text_color(rgb(if active { t.accent } else { t.muted }))
                        .child(super::notes::glyph(
                            "more",
                            if active { t.accent } else { t.muted },
                        ))
                        .on_click(cx.listener(
                            move |this, event: &gpui::ClickEvent, window, cx| {
                                cx.stop_propagation();
                                this.open_actions(id, event.position(), window, cx);
                            },
                        )),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            this.open_actions(id, event.position, window, cx);
                        }),
                    )
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.switch(Some(id), window, cx)),
                    ),
            );
        }
        if count == 0 {
            list = list.child(
                div()
                    .px_2()
                    .text_color(rgb(t.muted))
                    .child(tr(cx, "empty-search")),
            );
        }
        column()
            .size_full()
            .bg(rgb(t.surface))
            .border_r_1()
            .border_color(rgb(t.border))
            .px_3()
            .child(
                row()
                    .h(px(70.))
                    .flex_shrink_0()
                    .px_2()
                    .gap_3()
                    .child(logo)
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(t.ui_size + 5.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("SynapBuddy"),
                    )
                    .when(narrow, |s| {
                        s.child(
                            control("hide-list", tr(cx, "close"), t)
                                .child(icon("close", t.muted))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.compact_list = false;
                                    cx.notify();
                                })),
                        )
                    }),
            )
            .child(
                primary("new-note", tr(cx, "new-note"), t)
                    .mx_1()
                    .h(px(t.ui_size + 24.))
                    .child(icon("new", t.on_accent))
                    .on_click(cx.listener(|this, _, window, cx| this.switch(None, window, cx))),
            )
            .child(
                row()
                    .flex_shrink_0()
                    .px_2()
                    .mx_1()
                    .mt_3()
                    .gap_2()
                    .rounded(px(t.radius))
                    .border_1()
                    .bg(rgb(t.raised))
                    .border_color(rgb(t.border))
                    .h(px(t.ui_size * 1.5 + 16.))
                    .child(icon("search", t.muted))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h(px(t.ui_size * 1.5))
                            .child(self.search.clone()),
                    )
                    .when(!query.is_empty(), |s| {
                        s.child(
                            control("clear", tr(cx, "clear"), t)
                                .px_0()
                                .child(icon("close", t.muted))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.search
                                        .update(cx, |field, cx| field.open("", window, cx));
                                    cx.notify();
                                })),
                        )
                    }),
            )
            .child(
                row()
                    .justify_between()
                    .mt_6()
                    .mb_2()
                    .px_3()
                    .text_size(px(t.ui_size - 2.))
                    .text_color(rgb(t.muted))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(tr(cx, "notes").to_uppercase())
                    .child(count.to_string()),
            )
            .child(list)
            .child(
                control("trash", tr(cx, "note-trash-list"), t)
                    .justify_start()
                    .w_full()
                    .my_2()
                    .child(super::notes::glyph("note-trash", t.muted))
                    .child(tr(cx, "note-trash-list"))
                    .child(div().flex_1())
                    .when(!self.storage.trash_ids().is_empty(), |s| {
                        s.child(
                            div()
                                .rounded(px(t.radius))
                                .px_2()
                                .bg(rgb(t.selected))
                                .text_color(rgb(t.accent))
                                .child(self.storage.trash_ids().len().to_string()),
                        )
                    })
                    .on_click(cx.listener(|this, _, window, cx| this.open_trash(window, cx))),
            )
            .child(
                row().border_t_1().border_color(rgb(t.border)).py_3().child(
                    control("settings", tr(cx, "settings"), t)
                        .w_full()
                        .justify_start()
                        .child(icon("settings", t.muted))
                        .child(tr(cx, "settings"))
                        .when(self.panel != Panel::Document, |s| {
                            s.bg(rgb(t.selected)).text_color(rgb(t.accent))
                        })
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_panel(Panel::Settings, window, cx)
                        })),
                ),
            )
    }

    pub(super) fn status(&self, t: &Theme, cx: &mut Context<Self>) -> Div {
        let note = self.book.current();
        row()
            .flex_shrink_0()
            .px_5()
            .py_2()
            .border_t_1()
            .border_color(rgb(t.border))
            .gap_2()
            .text_size(px(t.ui_size - 2.))
            .text_color(rgb(t.muted))
            .child(
                div()
                    .size(px(7.))
                    .rounded_full()
                    .bg(rgb(if self.save_error.is_some() {
                        t.danger
                    } else if self.cloud.active() && self.cloud.status() != "cloud-online" {
                        t.muted
                    } else {
                        t.success
                    })),
            )
            .child(tr(
                cx,
                if self.cloud.active() {
                    self.cloud.status()
                } else if cfg!(target_family = "wasm") {
                    "browser"
                } else {
                    "local"
                },
            ))
            .child(div().flex_1())
            .child(self.cloud.presence_label(note.id(), cx))
            .child(format!("r{}", note.revision()))
            .child("·")
            .child(words(cx, self.editor.read(cx).word_count()))
    }
}

impl Render for Session {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme(cx);
        let narrow = self.narrow(window, cx);
        let show_list = if narrow {
            self.compact_list
        } else {
            self.sidebar
        };
        let mut root = row()
            .size_full()
            .bg(rgb(t.bg))
            .text_color(rgb(t.ink))
            .text_size(px(t.ui_size))
            .font_family(t.ui_font.clone())
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(Self::key));
        if self.cloud.setup {
            return root.child(self.setup_screen(&t, cx));
        }
        if show_list {
            root = root.child(
                div()
                    .h_full()
                    .flex_shrink_0()
                    .map(|s| {
                        if narrow {
                            s.w_full()
                        } else {
                            s.w(px(t.sidebar_width))
                        }
                    })
                    .child(self.sidebar(narrow, &t, cx)),
            );
        }
        if !narrow || !show_list {
            let mut main = column().flex_1().min_w_0().h_full();
            if let Some(error) = &self.save_error {
                main = main.child(
                    column()
                        .flex_shrink_0()
                        .p_2()
                        .gap_2()
                        .bg(rgb(t.surface))
                        .text_color(rgb(t.danger))
                        .child(
                            div()
                                .w_full()
                                .child(format!("{} · {error}", tr(cx, "save-error"))),
                        )
                        .child(
                            row()
                                .flex_wrap()
                                .gap_2()
                                .child(tr(cx, "sync-help"))
                                .child(
                                    button("retry", tr(cx, "retry"), &t)
                                        .on_click(cx.listener(|this, _, _, cx| this.retry(cx))),
                                )
                                .child(button("recover", tr(cx, "copy"), &t).on_click(cx.listener(
                                    |this, _, _, cx| {
                                        let data = this
                                            .failed_assets
                                            .values()
                                            .next()
                                            .cloned()
                                            .unwrap_or_else(|| {
                                                this.book.current().text().to_string()
                                            });
                                        cx.write_to_clipboard(ClipboardItem::new_string(data));
                                    },
                                )))
                                .when(!cfg!(target_family = "wasm"), |s| {
                                    s.child(
                                        button("discard-close", tr(cx, "discard-close"), &t)
                                            .text_color(rgb(t.danger))
                                            .on_click(|_, window, _| window.remove_window()),
                                    )
                                }),
                        ),
                );
            }
            if let Some(message) = &self.message {
                main = main.child(
                    row()
                        .p_2()
                        .gap_2()
                        .bg(rgb(t.selected))
                        .child(div().flex_1().child(message.clone()))
                        .child(
                            control("dismiss", tr(cx, "close"), &t)
                                .child(icon("close", t.muted))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.message = None;
                                    cx.notify();
                                })),
                        ),
                );
            }
            let content = if self.panel == Panel::Document {
                self.document(narrow, &t, cx)
            } else {
                self.preferences(&t, cx)
            };
            root = root.child(main.child(div().flex_1().min_h_0().child(content)));
        }
        if let Some(overlay) = self.note_overlay(window, &t, cx) {
            root = root.child(overlay);
        }
        root
    }
}
