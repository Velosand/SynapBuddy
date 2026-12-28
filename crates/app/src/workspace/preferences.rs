use super::*;

fn optional(storage: &Storage, path: &str) -> anyhow::Result<Option<String>> {
    match storage.read_asset(path) {
        Ok(value) => Ok(Some(value)),
        Err(error) if Storage::is_missing(&error) => Ok(None),
        Err(error) => Err(error),
    }
}

impl Session {
    pub(super) fn load_preferences(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings = Settings::default();
        self.custom = EXAMPLE.into();
        match optional(&self.storage, SETTINGS)
            .and_then(|v| Ok(v.map(|raw| serde_json::from_str(&raw)).transpose()?))
        {
            Ok(Some(settings)) => self.settings = settings,
            Err(e) => self.problem(e, cx),
            _ => {}
        }
        match optional(&self.storage, CUSTOM) {
            Ok(Some(value)) => self.custom = value,
            Err(e) => self.problem(e, cx),
            _ => {}
        }
        self.apply_design(window, cx);
    }

    pub(super) fn apply_design(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Err(e) = design::install(cx, &self.settings, window.appearance(), &self.custom) {
            self.settings.appearance = Mode::System;
            design::install(cx, &self.settings, window.appearance(), EXAMPLE)
                .expect("system palette");
            self.message = Some(format!("{} · {e}", tr(cx, "invalid-theme")));
        }
        let placeholder = tr(cx, "search");
        self.search.update(cx, |field, cx| {
            field.set_placeholder(placeholder);
            cx.notify();
        });
        cx.notify();
    }

    fn set_settings(&mut self, settings: Settings, window: &mut Window, cx: &mut Context<Self>) {
        if let Err(error) = Theme::resolve(settings.appearance, window.appearance(), &self.custom) {
            self.problem(error, cx);
            return;
        }
        let data = serde_json::to_string_pretty(&settings).expect("settings");
        if let Err(e) = self.storage.write_asset(SETTINGS, &data) {
            self.problem(e, cx);
            return;
        }
        self.settings = settings;
        self.message = None;
        self.apply_design(window, cx);
    }

    pub(super) fn open_panel(&mut self, panel: Panel, window: &mut Window, cx: &mut Context<Self>) {
        if !self.finish(window, cx) {
            return;
        }
        self.set_drawing(false, window, cx);
        self.message = None;
        self.link = None;
        self.compact_list = false;
        self.focus.focus(window, cx);
        if matches!(panel, Panel::Theme | Panel::Export | Panel::Import) {
            let text = match panel {
                Panel::Export => match self.storage.export(&self.book) {
                    Ok(raw) => raw,
                    Err(e) => {
                        self.problem(e, cx);
                        return;
                    }
                },
                Panel::Theme => self.custom.clone(),
                _ => String::new(),
            };
            self.field.update(cx, |field, cx| {
                field.open(&text, window, cx);
                field.set_placeholder("JSON".into());
            });
        }
        self.panel = panel;
        cx.notify();
    }

    pub(super) fn back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.panel == Panel::Settings {
            self.panel = Panel::Document;
            self.message = None;
            self.editor.update(cx, |e, cx| e.focus(window, cx));
            cx.notify();
        } else {
            self.open_panel(Panel::Settings, window, cx);
        }
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.field.read(cx).text().to_owned();
        match self.panel {
            Panel::Theme => {
                if let Err(e) = Theme::resolve(Mode::Custom, window.appearance(), &text) {
                    self.message = Some(format!("{} · {e}", tr(cx, "invalid-theme")));
                    cx.notify();
                    return;
                }
                if let Err(e) = self.storage.write_asset(CUSTOM, &text) {
                    self.problem(e, cx);
                    return;
                }
                self.custom = text;
                self.set_settings(
                    Settings {
                        appearance: Mode::Custom,
                        ..self.settings.clone()
                    },
                    window,
                    cx,
                );
                if self.message.is_none() {
                    self.back(window, cx);
                }
            }
            Panel::Export => {
                cx.write_to_clipboard(ClipboardItem::new_string(text));
                self.message = Some(tr(cx, "copied"));
                cx.notify();
            }
            Panel::Import => match self.storage.import(&mut self.book, &text) {
                Ok(()) => {
                    self.message = Some(tr(cx, "imported"));
                    self.show_current(window, cx);
                }
                Err(e) => self.problem(e, cx),
            },
            _ => {}
        }
    }

    fn reload(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.finish(window, cx) {
            return;
        }
        match self.storage.reload() {
            Ok(book) => {
                self.book = book;
                self.message = None;
                self.load_preferences(window, cx);
                self.show_current(window, cx);
            }
            Err(e) => self.problem(e, cx),
        }
    }

    pub(super) fn preferences(&self, t: &Theme, cx: &mut Context<Self>) -> Div {
        let toggle = self.toggle(t, cx);
        let label = |key| {
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(t.ui_size + 2.))
                .child(tr(cx, key))
        };
        let hint = |key| div().text_color(rgb(t.muted)).child(tr(cx, key));
        let outlined = |key| {
            button(key, tr(cx, key), t)
                .border_1()
                .border_color(rgb(t.border))
        };
        let heading = match self.panel {
            Panel::Theme => "theme-json",
            Panel::Export => "export",
            Panel::Import => "import",
            _ => "settings",
        };
        let header = row()
            .h(px(58.))
            .px_3()
            .gap_2()
            .flex_shrink_0()
            .border_b_1()
            .border_color(rgb(t.border))
            .child(toggle)
            .child(label(heading))
            .child(div().flex_1())
            .child(
                button(
                    "back",
                    tr(
                        cx,
                        if self.panel == Panel::Settings {
                            "done"
                        } else {
                            "close"
                        },
                    ),
                    t,
                )
                .text_color(rgb(t.accent))
                .on_click(cx.listener(|this, _, window, cx| this.back(window, cx))),
            );
        let mut content = column().gap(px(t.gap * 1.6)).size_full().max_w(px(720.));
        if self.panel == Panel::Settings {
            let mut themes = row().flex_wrap().gap_2();
            for (mode, key) in [
                (Mode::System, "system"),
                (Mode::Light, "light"),
                (Mode::Dark, "dark"),
                (Mode::Custom, "custom"),
            ] {
                themes = themes.child(
                    outlined(key)
                        .when(self.settings.appearance == mode, |s| {
                            s.bg(rgb(t.selected))
                                .text_color(rgb(t.accent))
                                .border_color(rgb(t.accent))
                        })
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.set_settings(
                                Settings {
                                    appearance: mode,
                                    ..this.settings.clone()
                                },
                                window,
                                cx,
                            );
                        })),
                );
            }
            let mut languages = row().flex_wrap().gap_2();
            for (language, name) in [(Locale::English, "English"), (Locale::Polish, "Polski")] {
                languages = languages.child(
                    button(name, name, t)
                        .border_1()
                        .border_color(rgb(t.border))
                        .when(self.settings.language == language, |s| {
                            s.bg(rgb(t.selected))
                                .text_color(rgb(t.accent))
                                .border_color(rgb(t.accent))
                        })
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.set_settings(
                                Settings {
                                    language,
                                    ..this.settings.clone()
                                },
                                window,
                                cx,
                            );
                        })),
                );
            }
            let mut body = column()
                .id("settings-page")
                .size_full()
                .overflow_y_scroll()
                .gap(px(t.gap * 1.5));
            body =
                body.child(self.account_panel(t, cx))
                    .child(label("appearance"))
                    .child(themes)
                    .child(
                        row().child(
                            button("theme-json", tr(cx, "theme-json"), t)
                                .text_color(rgb(t.accent))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.open_panel(Panel::Theme, window, cx)
                                })),
                        ),
                    )
                    .child(label("language").mt_2())
                    .child(languages)
                    .child(
                        label(if self.cloud.active() {
                            "cloud-storage"
                        } else {
                            "workspace"
                        })
                        .mt_4(),
                    )
                    .child(
                        div()
                            .bg(rgb(t.surface))
                            .p_3()
                            .rounded(px(t.radius))
                            .child(self.storage.location()),
                    )
                    .child(hint("reload-help"))
                    .child(
                        row().child(
                            outlined("reload").on_click(
                                cx.listener(|this, _, window, cx| this.reload(window, cx)),
                            ),
                        ),
                    )
                    .child(label("transfer").mt_4())
                    .child(hint("transfer-help"))
                    .child(
                        row()
                            .gap_2()
                            .pb_4()
                            .child(outlined("export").on_click(cx.listener(
                                |this, _, window, cx| this.open_panel(Panel::Export, window, cx),
                            )))
                            .child(outlined("import").on_click(cx.listener(
                                |this, _, window, cx| this.open_panel(Panel::Import, window, cx),
                            ))),
                    );
            content = content.child(body);
        } else {
            let action = match self.panel {
                Panel::Theme => "apply",
                Panel::Export => "copy",
                _ => "import",
            };
            content = content
                .child(hint(if self.panel == Panel::Theme {
                    "theme-help"
                } else {
                    "transfer-help"
                }))
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .bg(rgb(t.surface))
                        .rounded(px(t.radius))
                        .p_3()
                        .child(self.field.clone()),
                )
                .child(
                    row().child(
                        primary("submit", tr(cx, action), t)
                            .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx))),
                    ),
                );
        }
        column().size_full().child(header).child(
            div()
                .flex()
                .justify_center()
                .flex_1()
                .min_h_0()
                .p_5()
                .child(content),
        )
    }
}
