use super::*;

impl Session {
    pub(super) fn close_link(&mut self, apply: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(field) = self.link.take() else {
            return;
        };
        let target = field.read(cx).text().trim().to_owned();
        self.editor.update(cx, |editor, cx| {
            if apply {
                editor.set_link(&target, window, cx);
            }
            editor.focus(window, cx);
        });
        cx.notify();
    }

    fn insert_block(&mut self, kind: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        if !self.finish(window, cx) {
            return;
        }
        let folder = match kind {
            "table" => "data",
            "drawing" => "drawings",
            "canvas" => "canvases",
            _ => return,
        };
        let id = Uuid::new_v4();
        let path = format!("{folder}/{id}.{kind}.json");
        if let Err(e) = self.storage.write_asset(&path, &blocks::example(kind, cx)) {
            self.problem(e, cx);
            return;
        }
        let reference = serde_json::json!({"version":1,"id":id,"source":path});
        let empty = self.book.current().text().trim().is_empty();
        let lead = if empty {
            format!("# {}\n\n", tr(cx, kind))
        } else {
            String::new()
        };
        let source = format!("{lead}```synap:{kind}\n{reference}\n```");
        self.editor
            .update(cx, |e, cx| e.insert_component(&source, window, cx));
        self.view = View::Live;
        self.display(window, cx);
    }

    fn tools(&self, t: &Theme, cx: &mut Context<Self>) -> Div {
        let mut tools = row()
            .flex_wrap()
            .gap(px(t.gap / 2.))
            .px_3()
            .py_2()
            .flex_shrink_0()
            .border_b_1()
            .border_color(rgb(t.border));
        for (key, cmd) in [
            ("undo", Format::Undo),
            ("redo", Format::Redo),
            ("heading", Format::Heading),
            ("bold", Format::Bold),
            ("italic", Format::Italic),
            ("code", Format::Code),
            ("bullet", Format::Bullet),
            ("task", Format::Task),
            ("quote", Format::Quote),
            ("link", Format::Link),
        ] {
            let label = tr(cx, key);
            let active = self.editor.read(cx).active(cmd);
            if matches!(cmd, Format::Heading | Format::Bullet) {
                tools = tools.child(div().w_px().h(px(17.)).bg(rgb(t.border)).mx_1());
            }
            tools = tools.child(
                control(key, tr(cx, key), t)
                    .tooltip(move |_, cx| cx.new(|_| Tooltip(label.clone())).into())
                    .px_2()
                    .when(active, |s| s.bg(rgb(t.selected)))
                    .child(icon(key, if active { t.accent } else { t.ink }))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.editor
                            .update(cx, |editor, cx| editor.format(cmd, window, cx));
                    })),
            );
        }
        tools = tools.child(div().flex_1());
        for kind in ["table", "drawing", "canvas"] {
            tools = tools.child(
                control(kind, tr(cx, kind), t)
                    .px(px(t.gap))
                    .text_color(rgb(t.muted))
                    .child(icon(kind, t.muted))
                    .child(tr(cx, kind))
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.insert_block(kind, window, cx)),
                    ),
            );
        }
        tools
    }

    pub(super) fn document(&self, narrow: bool, t: &Theme, cx: &mut Context<Self>) -> Div {
        let mut tabs = row()
            .flex_shrink_0()
            .bg(rgb(t.surface))
            .p(px(3.))
            .rounded(px(t.radius + 2.));
        for (view, key) in [(View::Live, "live"), (View::Source, "source")] {
            tabs = tabs.child(
                button(key, tr(cx, key), t)
                    .h(px(t.ui_size + 14.))
                    .text_color(rgb(t.muted))
                    .when(self.view == view, |s| {
                        s.bg(rgb(t.raised))
                            .text_color(rgb(t.accent))
                            .shadow_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                    })
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.change_view(view, window, cx)),
                    ),
            );
        }
        let content = div().size_full().child(self.editor.clone());
        let header = row()
            .flex_shrink_0()
            .px_3()
            .gap_2()
            .h(px(58.))
            .border_b_1()
            .border_color(rgb(t.border))
            .child(self.toggle(t, cx))
            .when(!narrow, |s| s.child(icon("note", t.muted)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(title(self.book.current(), cx)),
            )
            .child(tabs);
        column()
            .size_full()
            .child(header)
            .child(self.tools(t, cx))
            .when_some(self.link.as_ref(), |s, field| {
                s.child(
                    row()
                        .gap_2()
                        .px_4()
                        .py_2()
                        .bg(rgb(t.surface))
                        .child(icon("link", t.accent))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .h(px(t.ui_size * 1.5 + 12.))
                                .px_2()
                                .py(px(6.))
                                .bg(rgb(t.bg))
                                .rounded(px(t.radius))
                                .child(field.clone()),
                        )
                        .child(
                            primary("link-apply", tr(cx, "apply"), t).on_click(
                                cx.listener(|this, _, w, cx| this.close_link(true, w, cx)),
                            ),
                        )
                        .child(
                            button("link-cancel", tr(cx, "cancel"), t).on_click(
                                cx.listener(|this, _, w, cx| this.close_link(false, w, cx)),
                            ),
                        ),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .justify_center()
                    .px(px(if narrow { 16. } else { t.gap * 4. }))
                    .pt(px(t.gap * 3.))
                    .child(div().size_full().max_w(px(t.editor_width)).child(content)),
            )
            .child(self.status(t, cx))
    }
}

pub(super) fn title(note: &Note, cx: &App) -> String {
    if note.title().is_empty() {
        tr(cx, "untitled")
    } else {
        let title = note.title();
        let plain = markdown::live::project(title)
            .into_iter()
            .next()
            .map(|b| b.text)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| title.into());
        plain.chars().take(160).collect()
    }
}
