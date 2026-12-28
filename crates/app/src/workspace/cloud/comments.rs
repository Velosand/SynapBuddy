use super::*;

pub(super) struct Thread {
    pub note: Uuid,
    pub items: Vec<Value>,
    pub input: Entity<Editor>,
}

impl Session {
    fn comments_path(&self, note: Uuid) -> String {
        format!(
            "/v1/workspaces/{}/notes/{note}/comments",
            self.cloud.workspace.expect("cloud workspace")
        )
    }

    pub(super) fn refresh_comments(&mut self, note: Uuid) {
        if self
            .cloud
            .thread
            .as_ref()
            .is_some_and(|thread| thread.note == note)
        {
            self.cloud
                .request(Action::Comments(note), &self.comments_path(note), None);
        }
    }

    pub(in crate::workspace) fn toggle_comments(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.cloud.thread.take().is_none() {
            let note = self.book.current().id();
            let input = cx.new(|cx| Editor::new("", window, cx));
            input.update(cx, |field, cx| {
                field.set_placeholder(tr(cx, "cloud-comment"));
                field.focus(window, cx);
            });
            self.cloud.thread = Some(Thread {
                note,
                input,
                items: Vec::new(),
            });
            self.refresh_comments(note);
        } else {
            self.editor.update(cx, |field, cx| field.focus(window, cx));
        }
        cx.notify();
    }

    pub(in crate::workspace) fn comments_panel(
        &self,
        t: &Theme,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let thread = self.cloud.thread.as_ref()?;
        let note = thread.note;
        if note != self.book.current().id() {
            return None;
        }
        let mut items = column()
            .id("comment-scroll")
            .max_h(px(165.))
            .overflow_y_scroll()
            .gap_2();
        for (digest, name) in attachments::references(self.book.current().text()) {
            let label = format!("↓ {}", name.chars().take(42).collect::<String>());
            items = items.child(
                row().child(
                    button(SharedString::from(format!("download-{digest}")), label, t)
                        .text_color(rgb(t.accent))
                        .on_click(cx.listener(move |this, _, w, cx| {
                            this.download_attachment(&digest, &name, w, cx)
                        })),
                ),
            );
        }
        for item in thread.items.iter().rev() {
            let author = item["author"]
                .as_str()
                .unwrap_or("")
                .chars()
                .take(8)
                .collect::<String>();
            let id = item["id"].as_str()?.to_owned();
            let url = format!("{}/{id}", self.comments_path(note));
            items = items.child(
                row()
                    .items_start()
                    .gap_2()
                    .flex_shrink_0()
                    .child(div().text_color(rgb(t.muted)).child(author))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(item["body"].as_str()?.to_owned()),
                    )
                    .when(item["can_delete"] == true, |s| {
                        s.child(
                            button(SharedString::from(id), tr(cx, "cloud-delete"), t)
                                .text_color(rgb(t.danger))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.cloud.request(Action::DeleteComment(note), &url, None);
                                    cx.notify();
                                })),
                        )
                    }),
            );
        }
        let mut panel = column()
            .flex_shrink_0()
            .bg(rgb(t.surface))
            .border_t_1()
            .border_color(rgb(t.border))
            .p_3()
            .gap_2()
            .child(items)
            .child(
                row()
                    .gap_2()
                    .flex_wrap()
                    .items_center()
                    .child(
                        div()
                            .bg(rgb(t.bg))
                            .p_2()
                            .rounded(px(t.radius))
                            .min_w(px(140.))
                            .flex_1()
                            .h(px(52.))
                            .child(thread.input.clone()),
                    )
                    .child(
                        button("attach", tr(cx, "cloud-attach"), t)
                            .on_click(cx.listener(|this, _, w, cx| this.upload_attachment(w, cx))),
                    )
                    .child(
                        primary("post", tr(cx, "cloud-post"), t).on_click(cx.listener(
                            move |this, _, _, cx| {
                                if let Some(thread) = &this.cloud.thread {
                                    let text = thread.input.read(cx).text().to_string();
                                    if !text.trim().is_empty() {
                                        this.cloud.request(
                                            Action::Posted(note, text.clone()),
                                            &this.comments_path(note),
                                            Some(json!({"body":text})),
                                        );
                                        cx.notify();
                                    }
                                }
                            },
                        )),
                    ),
            );
        if let Some(key) = self.cloud.notice.filter(|k| *k != "cloud-loading") {
            panel = panel.child(div().text_color(rgb(t.muted)).child(tr(cx, key)));
        }
        Some(panel)
    }
}
