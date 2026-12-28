//! The drawing belongs to the note. Only the paper scrolls; controls stay fixed.
use super::*;
use crate::storage::page_path;

#[derive(Default)]
pub(super) struct PageInk {
    pub view: Option<Entity<BlockView>>,
    pub active: bool,
    inspector: bool,
    unavailable: Option<String>,
}

impl Session {
    pub(super) fn load_ink(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.ink = PageInk::default();
        let path = page_path(self.book.current().id());
        match self.storage.read_asset(&path) {
            Ok(raw) if synapbuddy_core::rich::Asset::decode("drawing", &raw).is_some() => {
                self.mount_layer(raw, window, cx)
            }
            Err(error) if Storage::is_missing(&error) => {}
            _ => {
                let message = format!("{} · {path}", tr(cx, "missing"));
                self.ink.unavailable = Some(message.clone());
                self.message = Some(message);
            }
        }
        self.update_layer(cx);
    }

    fn mount_layer(&mut self, raw: String, window: &mut Window, cx: &mut Context<Self>) {
        let view = cx.new(|cx| BlockView::new("drawing", &raw, window, cx));
        view.update(cx, |v, cx| v.set_page(false, window, cx));
        let path = page_path(self.book.current().id());
        cx.subscribe(&view, move |this, layer, event: &BlockChanged, cx| {
            if this.ink.view.as_ref() == Some(&layer) {
                this.write_asset(&path, &event.0, cx);
                this.update_layer(cx);
            }
        })
        .detach();
        cx.observe(&view, |this, layer, cx| {
            if layer.read(cx).editing_properties() {
                this.ink.inspector = true;
            }
            cx.notify();
        })
        .detach();
        self.ink.view = Some(view);
    }

    fn update_layer(&mut self, cx: &mut Context<Self>) {
        let depth = self
            .ink
            .view
            .as_ref()
            .map_or(0., |v| v.read(cx).page_extent());
        self.editor.update(cx, |editor, cx| {
            editor.page_layer(self.ink.view.clone(), self.ink.active, depth, cx)
        });
    }

    pub(super) fn set_drawing(
        &mut self,
        active: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if active && self.ink.view.is_none() {
            if let Some(message) = &self.ink.unavailable {
                self.message = Some(message.clone());
                cx.notify();
                return;
            }
            self.mount_layer(blocks::example("drawing", cx), window, cx);
        }
        self.link = None;
        self.ink.active = active;
        self.ink.inspector = active && !self.narrow(window, cx);
        if let Some(view) = &self.ink.view {
            view.update(cx, |v, cx| v.set_page(active, window, cx));
        }
        self.update_layer(cx);
        if !active {
            self.editor
                .update(cx, |editor, cx| editor.focus(window, cx));
        }
        cx.notify();
    }

    pub(super) fn ink_header(&self, narrow: bool, t: &Theme, cx: &mut Context<Self>) -> Div {
        row()
            .h(px(t.ui_size + 35.))
            .px_3()
            .gap_2()
            .flex_shrink_0()
            .border_b_1()
            .border_color(rgb(t.border))
            .child(icon("drawing", t.accent))
            .when(!narrow, |r| {
                r.child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(tr(cx, "page-ink")),
                )
            })
            .child(div().flex_1())
            .child(
                button("ink-properties", tr(cx, "page-style"), t)
                    .when(self.ink.inspector, |s| {
                        s.bg(rgb(t.selected)).text_color(rgb(t.accent))
                    })
                    .on_click(cx.listener(|this, _, w, cx| {
                        if this.finish(w, cx) {
                            this.ink.inspector = !this.ink.inspector;
                            cx.notify();
                        }
                    })),
            )
            .child(
                primary("finish-page", tr(cx, "done"), t).on_click(cx.listener(
                    |this, _, w, cx| {
                        if this.finish(w, cx) {
                            this.set_drawing(false, w, cx);
                        }
                    },
                )),
            )
    }

    pub(super) fn paper(&self, narrow: bool, t: &Theme, cx: &mut Context<Self>) -> Div {
        if self.view == View::Source {
            return div()
                .size_full()
                .flex()
                .justify_center()
                .px_5()
                .pt_5()
                .child(
                    div()
                        .size_full()
                        .max_w(px(t.editor_width))
                        .child(self.editor.clone()),
                );
        }
        let mut rail = column()
            .items_center()
            .gap_1()
            .w(px(52.))
            .pt_3()
            .pb_3()
            .h_full()
            .bg(rgb(t.surface))
            .border_r_1()
            .border_color(rgb(t.border))
            .flex_shrink_0()
            .id("paper-tools")
            .overflow_y_scroll();
        for (key, label) in [
            ("write", "page-write"),
            ("drawing", "page-ink"),
            ("table", "table"),
            ("canvas", "canvas"),
        ] {
            let active = matches!((key, self.ink.active), ("write", false) | ("drawing", true));
            let tip = tr(cx, label);
            if key == "table"
                && self.ink.active
                && let Some(view) = &self.ink.view
            {
                rail = rail
                    .child(
                        div()
                            .h_px()
                            .w(px(27.))
                            .bg(rgb(t.border))
                            .my_1()
                            .flex_shrink_0(),
                    )
                    .child(view.update(cx, |v, cx| v.page_tools(t, cx)));
            }
            if key == "table" {
                rail = rail.child(
                    div()
                        .h_px()
                        .w(px(27.))
                        .bg(rgb(t.border))
                        .my_1()
                        .flex_shrink_0(),
                );
            }
            rail = rail.child(
                control(key, tip.clone(), t)
                    .size(px(36.))
                    .px_0()
                    .tooltip(move |_, cx| cx.new(|_| Tooltip(tip.clone())).into())
                    .when(active, |s| s.bg(rgb(t.selected)))
                    .child(icon(key, if active { t.accent } else { t.muted }).size(px(20.)))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if key == "table" || key == "canvas" {
                            this.insert_block(key, window, cx);
                        } else if this.finish(window, cx) {
                            this.set_drawing(key == "drawing", window, cx);
                        }
                    })),
            );
        }
        let mut area = div()
            .flex_1()
            .h_full()
            .min_w_0()
            .relative()
            .child(self.editor.clone());
        if self.ink.active
            && self.ink.inspector
            && let Some(view) = &self.ink.view
        {
            let properties = view.update(cx, |v, cx| v.page_properties(t, cx));
            let inset = if narrow { 6. } else { 14. };
            area = area.child(
                column()
                    .absolute()
                    .top(px(inset))
                    .right(px(inset))
                    .max_h(gpui::relative(0.94))
                    .w(px(252.))
                    .max_w(gpui::relative(0.97))
                    .p_3()
                    .gap_2()
                    .rounded(px(t.radius + 3.))
                    .bg(rgb(t.raised))
                    .border_1()
                    .border_color(rgb(t.border))
                    .shadow_lg()
                    .occlude()
                    .child(
                        row()
                            .justify_between()
                            .flex_shrink_0()
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(tr(cx, "page-style")),
                            )
                            .child(
                                control("hide-inspector", tr(cx, "close"), t)
                                    .px_1()
                                    .h(px(22.))
                                    .child(icon("close", t.muted))
                                    .on_click(cx.listener(|this, _, w, cx| {
                                        if this.finish(w, cx) {
                                            this.ink.inspector = false;
                                            cx.notify();
                                        }
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .id("scroll-styles")
                            .min_h_0()
                            .overflow_y_scroll()
                            .child(properties),
                    ),
            );
        }
        row().size_full().child(rail).child(area)
    }
}
