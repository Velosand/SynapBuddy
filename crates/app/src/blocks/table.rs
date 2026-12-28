use super::{BlockView, Target};
use crate::design::{Theme, button, row, tr};
use gpui::{Context, Div, FontWeight, div, prelude::*, px, rgb};
use synapbuddy_core::rich::{Body, Cell, ColumnKind, Table};

impl BlockView {
    pub(super) fn table(&self, table: &Table, t: &Theme, cx: &mut Context<Self>) -> (Div, Div) {
        let add = button("add-row", tr(cx, "block-add-row"), t).on_click(cx.listener(
            |this, _, _, cx| {
                this.change(cx, |body| {
                    if let Body::Table(table) = body {
                        table.add_row();
                    }
                })
            },
        ));
        let mut tools = row().child(add).child(
            div()
                .text_color(rgb(t.muted))
                .child(tr(cx, "block-add-column")),
        );
        for (kind, key) in [
            (ColumnKind::Text, "block-text"),
            (ColumnKind::Number, "block-number"),
            (ColumnKind::Checkbox, "block-checkbox"),
        ] {
            tools = tools.child(button(key, tr(cx, key), t).on_click(cx.listener(
                move |this, _, window, cx| this.start_edit(Target::NewColumn(kind), window, cx),
            )));
        }

        let widths = |kind| match kind {
            ColumnKind::Text => t.ui_size * 12.,
            ColumnKind::Number | ColumnKind::Checkbox => t.ui_size * 8.,
        };
        let (hover, danger) = (t.hover, t.danger);
        let field = |width| {
            row()
                .flex_shrink_0()
                .flex_grow(1.)
                .min_w(px(width))
                .w(px(width))
                .px(px(t.gap))
                .h(px(t.ui_size * 2.6))
                .border_r_1()
                .border_color(rgb(t.border))
        };
        let mut headings = row()
            .bg(rgb(t.surface))
            .border_t_1()
            .border_color(rgb(t.border))
            .font_weight(FontWeight::SEMIBOLD);
        for (col, column) in table.columns.iter().enumerate() {
            let sign = match column.kind {
                ColumnKind::Text => "Aa",
                ColumnKind::Number => "#",
                ColumnKind::Checkbox => "✓",
            };
            headings = headings.child(
                field(widths(column.kind))
                    .id(("header", col))
                    .gap(px(t.gap))
                    .cursor_pointer()
                    .hover(move |s| s.bg(rgb(hover)))
                    .child(div().text_color(rgb(t.muted)).child(sign))
                    .child(div().min_w_0().truncate().child(column.name.clone()))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.start_edit(Target::Header(col), window, cx)
                    })),
            );
        }
        let remove_width = t.ui_size * 2.8;
        let width: f32 = table.columns.iter().map(|column| widths(column.kind)).sum();
        let mut grid = div()
            .min_w(px(width + remove_width))
            .child(headings.child(div().w(px(remove_width)).flex_shrink_0()));
        for (index, record) in table.rows.iter().enumerate() {
            let mut cells = row().border_t_1().border_color(rgb(t.border));
            for (col, column) in table.columns.iter().enumerate() {
                let data = record.values.get(&column.id);
                let checked = matches!(data, Some(Cell::Checkbox(true)));
                let checkbox = column.kind == ColumnKind::Checkbox;
                let mut field = field(widths(column.kind))
                    .id(("cell", index * table.columns.len() + col))
                    .cursor_pointer()
                    .hover(move |s| s.bg(rgb(hover)))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if this.draft.is_some() {
                            return;
                        }
                        if checkbox {
                            this.change(cx, |body| {
                                if let Body::Table(table) = body {
                                    table.set_cell(
                                        index,
                                        col,
                                        if checked { "false" } else { "true" },
                                    );
                                }
                            });
                        } else {
                            this.start_edit(Target::Cell(index, col), window, cx);
                        }
                    }));
                if checkbox {
                    field = field.child(
                        row()
                            .size(px(t.ui_size + 3.))
                            .justify_center()
                            .rounded(px(t.radius * 0.5))
                            .border_1()
                            .border_color(rgb(t.muted))
                            .when(checked, |s| {
                                s.bg(rgb(t.accent))
                                    .border_color(rgb(t.accent))
                                    .text_color(rgb(t.on_accent))
                                    .child("✓")
                            }),
                    );
                } else {
                    field = field.child(
                        div()
                            .min_w_0()
                            .truncate()
                            .when(data.is_none(), |s| s.text_color(rgb(t.muted)))
                            .child(data.map(Cell::display).unwrap_or_else(|| "—".into())),
                    );
                }
                cells = cells.child(field);
            }
            grid = grid.child(
                cells.child(
                    row()
                        .id(("remove-row", index))
                        .flex_shrink_0()
                        .aria_label(tr(cx, "block-remove"))
                        .cursor_pointer()
                        .w(px(remove_width))
                        .justify_center()
                        .text_color(rgb(t.muted))
                        .hover(move |s| s.text_color(rgb(danger)))
                        .child("×")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if this.draft.is_some() {
                                return;
                            }
                            this.change(cx, |body| {
                                if let Body::Table(table) = body {
                                    table.rows.remove(index);
                                }
                            });
                        })),
                ),
            );
        }
        (
            tools,
            div().w_full().child(
                div()
                    .id("table-scroll")
                    .w_full()
                    .max_h(px(320.))
                    .overflow_scroll()
                    .child(grid),
            ),
        )
    }
}
