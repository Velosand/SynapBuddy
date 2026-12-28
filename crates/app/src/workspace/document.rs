use super::*;
use std::collections::HashSet;

impl Session {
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
            "\n\n".into()
        };
        let source = format!("{lead}```synap:{kind}\n{reference}\n```\n\n");
        let append = self.view == View::Read || empty;
        self.editor.update(cx, |editor, cx| {
            if append {
                let end = editor.text().len();
                editor.replace_range(end..end, &source, window, cx);
            } else {
                editor.insert(&source, window, cx);
            }
        });
        self.book.set_text(self.editor.read(cx).text().to_owned());
        self.persist(cx);
        self.view = View::Read;
        self.display(window, cx);
        if append {
            self.page.scroll_to_bottom();
        } else if let Some(i) = self
            .blocks
            .iter()
            .position(|b| matches!(&b.kind,BlockKind::Embed(e) if e.source==path))
        {
            self.page.scroll_to_item(i);
        }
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
        if self.view != View::Read {
            for (key, cmd) in [
                ("undo", Format::Undo),
                ("redo", Format::Redo),
                ("heading", Format::Heading),
                ("bold", Format::Bold),
                ("italic", Format::Italic),
                ("code", Format::Code),
                ("bullet", Format::Bullet),
                ("quote", Format::Quote),
                ("link", Format::Link),
            ] {
                tools = tools.child(
                    control(key, tr(cx, key), t)
                        .px_2()
                        .child(icon(key, t.ink))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.editor
                                .update(cx, |editor, cx| editor.format(cmd, window, cx));
                        })),
                );
            }
            tools = tools.child(div().flex_1());
        }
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

    fn reading(&self, t: &Theme, cx: &mut Context<Self>) -> Div {
        let mut seen = HashSet::new();
        let mut page = column()
            .id("reading")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.page)
            .pb_12()
            .pt_2()
            .gap(px(t.gap * 1.6));
        for (index, block) in self.blocks.iter().enumerate() {
            if let BlockKind::Embed(reference) = &block.kind {
                let path = &reference.source;
                if !seen.insert(path) {
                    page = page.child(
                        row()
                            .gap_2()
                            .text_color(rgb(t.muted))
                            .child(icon(&reference.kind, t.muted))
                            .child(path.clone()),
                    );
                } else if let Some(view) = self.embeds.get(path) {
                    page = page.child(view.clone());
                } else {
                    page = page.child(
                        div()
                            .text_color(rgb(t.danger))
                            .child(format!("{} · {path}", tr(cx, "missing"))),
                    );
                }
                continue;
            }
            let mut element = div()
                .id(("paragraph", index))
                .w_full()
                .flex_shrink_0()
                .font_family(t.editor_font.clone())
                .text_size(px(t.editor_size))
                .line_height(px(t.line_height))
                .cursor_text()
                .rounded(px(t.radius));
            match block.kind {
                BlockKind::Heading(n) => {
                    let scale = match n {
                        1 => 1.95,
                        2 => 1.34,
                        _ => 1.1,
                    };
                    element = element
                        .text_size(px(t.editor_size * scale))
                        .line_height(px(t.editor_size * scale * 1.35))
                        .font_weight(FontWeight::SEMIBOLD)
                        .when(index > 0, |s| s.mt(px(t.gap * 1.5)));
                }
                BlockKind::Quote | BlockKind::Callout => {
                    element = element
                        .bg(rgb(t.selected))
                        .border_l_2()
                        .border_color(rgb(t.accent))
                        .px(px(t.gap * 2.))
                        .py(px(t.gap * 1.5));
                }
                BlockKind::Code(_) | BlockKind::Table | BlockKind::Unknown(_) => {
                    element = element
                        .bg(rgb(t.surface))
                        .p(px(t.gap * 1.5))
                        .text_size(px(t.editor_size * 0.9));
                }
                BlockKind::Divider => element = element.h(px(1.)).bg(rgb(t.border)),
                _ => {}
            }
            let offset = block.range.end;
            let text = StyledText::new(block.text.clone())
                .with_highlights(editor::highlights(&block.spans, t));
            page = page.child(element.child(text).on_click(cx.listener(
                move |this, _, window, cx| {
                    this.change_view(View::Live, window, cx);
                    if this.view == View::Live {
                        this.editor.update(cx, |editor, cx| {
                            editor.select_range(offset..offset, window, cx)
                        });
                    }
                },
            )));
        }
        if self.blocks.is_empty() {
            page = page.child(
                div()
                    .id("start")
                    .text_color(rgb(t.muted))
                    .cursor_text()
                    .child(tr(cx, "editor-placeholder"))
                    .on_click(
                        cx.listener(|this, _, window, cx| this.change_view(View::Live, window, cx)),
                    ),
            );
        }
        div().size_full().child(page)
    }

    pub(super) fn document(&self, narrow: bool, t: &Theme, cx: &mut Context<Self>) -> Div {
        let mut tabs = row()
            .flex_shrink_0()
            .bg(rgb(t.surface))
            .p(px(3.))
            .rounded(px(t.radius + 2.));
        for (view, key) in [
            (View::Read, "read"),
            (View::Live, "live"),
            (View::Source, "source"),
        ] {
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
        let content = if self.view == View::Read {
            self.reading(t, cx)
        } else {
            div().size_full().child(self.editor.clone())
        };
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
        note.title().chars().take(160).collect()
    }
}
