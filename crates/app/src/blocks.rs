//! Interactive views for externally stored SBM objects. Every change emits a complete
//! versioned sidecar, leaving its containing Markdown document untouched.
mod sketch;
mod surface;
mod table;

use crate::{
    design::{Theme, button, row, theme, tr},
    editor::Editor,
};
use gpui::{
    App, Bounds, Context, Div, Entity, EventEmitter, KeyDownEvent, Pixels, Point, Window, div,
    prelude::*, px, rgb,
};
use std::{cell::Cell as Slot, collections::VecDeque, rc::Rc};
use synapbuddy_core::rich::{Asset, Board, Body, Card, Column, ColumnKind, Table};
use uuid::Uuid;

pub const PAGE_HEIGHT: f32 = 10_000.;

pub struct BlockChanged(pub String);
impl EventEmitter<BlockChanged> for BlockView {}

pub fn example(kind: &str, cx: &App) -> String {
    let body = match kind {
        "table" => {
            let mut table = Table::default();
            for (id, kind, key) in [
                ("text", ColumnKind::Text, "block-text"),
                ("number", ColumnKind::Number, "block-number"),
                ("checked", ColumnKind::Checkbox, "block-checkbox"),
            ] {
                table.columns.push(Column {
                    id: id.into(),
                    name: tr(cx, key),
                    kind,
                });
            }
            table.add_row();
            table.add_row();
            Body::Table(table)
        }
        "drawing" => Body::Drawing {
            strokes: Vec::new(),
        },
        "canvas" => {
            let card = |n, x, y| Card {
                id: Uuid::new_v4(),
                text: format!("{} {n}", tr(cx, "block-new-card")),
                x,
                y,
            };
            let cards = vec![card(1, 0.1, 0.23), card(2, 0.87, 0.65)];
            let links = vec![[cards[0].id, cards[1].id]];
            Body::Canvas(Board { cards, links })
        }
        _ => return String::new(),
    };
    Asset::new(body).encode()
}

#[derive(Clone, Copy)]
enum Target {
    NewColumn(ColumnKind),
    Header(usize),
    Cell(usize, usize),
    Card(Uuid),
    Label(Uuid),
    Color {
        fill: bool,
        initial: u32,
    },
    NewLabel {
        points: [[f32; 2]; 2],
        ink: u32,
        width: f32,
    },
}

struct Draft {
    target: Target,
    editor: Entity<Editor>,
    invalid: bool,
}

pub struct BlockView {
    asset: Option<Asset>,
    undo: VecDeque<Asset>,
    redo: Vec<Asset>,
    draft: Option<Draft>,
    surface: Rc<Slot<Bounds<Pixels>>>,
    drag: Option<(Point<Pixels>, Asset)>,
    sketch: sketch::Sketch,
    selected: Option<Uuid>,
    linking: bool,
}

impl BlockView {
    pub fn busy(&self) -> bool {
        self.drag.is_some() || self.draft.is_some()
    }

    pub fn new(kind: &str, data: &str, _: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            asset: Asset::decode(kind, data),
            undo: VecDeque::new(),
            redo: Vec::new(),
            draft: None,
            surface: Rc::default(),
            drag: None,
            sketch: sketch::Sketch::new(cx),
            selected: None,
            linking: false,
        }
    }

    fn save(&mut self, before: Asset, cx: &mut Context<Self>) {
        if let Some(Asset {
            body: Body::Drawing { strokes },
            ..
        }) = &mut self.asset
        {
            sketch::sync(strokes, self.surface.get());
        }
        let Some(asset) = self.asset.as_ref() else {
            return;
        };
        if asset != &before {
            self.redo.clear();
            if self.undo.len() == 16 {
                self.undo.pop_front();
            }
            self.undo.push_back(before);
            if let Some(data) = self.data() {
                cx.emit(BlockChanged(data));
            }
        }
        cx.notify();
    }

    fn change(&mut self, cx: &mut Context<Self>, edit: impl FnOnce(&mut Body)) {
        let Some(asset) = self.asset.as_mut() else {
            return;
        };
        let before = asset.clone();
        edit(&mut asset.body);
        self.save(before, cx);
    }

    fn undo(&mut self, cx: &mut Context<Self>) {
        self.history(false, cx);
    }

    fn history(&mut self, redo: bool, cx: &mut Context<Self>) {
        let next = if redo {
            self.redo.pop()
        } else {
            self.undo.pop_back()
        };
        if let Some(asset) = next {
            cx.emit(BlockChanged(asset.encode()));
            if let Some(current) = self.asset.replace(asset) {
                if redo {
                    self.undo.push_back(current);
                } else {
                    self.redo.push(current);
                }
            }
            self.selected = None;
            self.linking = false;
            self.drag = None;
            cx.notify();
        }
    }

    fn start_edit(&mut self, target: Target, window: &mut Window, cx: &mut Context<Self>) {
        if self.draft.is_some() {
            return;
        }
        let Some(asset) = &self.asset else { return };
        let text = match (&asset.body, target) {
            (Body::Table(_), Target::NewColumn(_)) => tr(cx, "block-new-column"),
            (Body::Table(table), Target::Cell(row, col)) => table.rows[row]
                .values
                .get(&table.columns[col].id)
                .map(|v| v.display())
                .unwrap_or_default(),
            (Body::Table(table), Target::Header(col)) => table.columns[col].name.clone(),
            (Body::Canvas(board), Target::Card(id)) => {
                let Some(card) = board.cards.iter().find(|c| c.id == id) else {
                    return;
                };
                card.text.clone()
            }
            (Body::Drawing { strokes }, Target::Label(id)) => {
                let Some(label) = strokes.iter().find(|s| s.id == id) else {
                    return;
                };
                label.text.clone()
            }
            (Body::Drawing { .. }, Target::Color { initial, .. }) => format!("#{initial:06X}"),
            (Body::Drawing { .. }, Target::NewLabel { .. }) => String::new(),
            _ => return,
        };
        let editor = cx.new(|cx| Editor::new(&text, window, cx));
        if let Some(style) = self.label_style(target, &theme(cx)) {
            editor.update(cx, |field, _| field.label_style = Some(style));
            cx.observe(&editor, |_, _, cx| cx.notify()).detach();
        }
        // Opening a form can originate on mouse-down. Prevent the drawing panel
        // or the outer live editor from claiming focus after this callback.
        window.prevent_default();
        editor.update(cx, |editor, cx| {
            editor.select_range(0..text.len(), window, cx)
        });
        self.draft = Some(Draft {
            target,
            editor,
            invalid: false,
        });
        self.linking = false;
        cx.notify();
    }

    pub fn data(&self) -> Option<String> {
        self.asset.as_ref().map(Asset::encode)
    }

    pub fn finish_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if let Some((_, before)) = self.drag.take() {
            self.save(before, cx);
        }
        let Some(mut draft) = self.draft.take() else {
            return true;
        };
        let Some(asset) = self.asset.as_mut() else {
            return false;
        };
        let text = draft.editor.read(cx).text().to_owned();
        let before = asset.clone();
        let target = draft.target;
        match (&mut asset.body, target) {
            (Body::Table(table), Target::NewColumn(kind)) => table.add_column(kind, text),
            (Body::Table(table), Target::Cell(row, col)) => {
                if !table.set_cell(row, col, &text) {
                    draft.invalid = true;
                    self.draft = Some(draft);
                }
            }
            (Body::Table(table), Target::Header(col)) => table.columns[col].name = text,
            (Body::Canvas(board), Target::Card(id)) => {
                if let Some(card) = board.cards.iter_mut().find(|card| card.id == id) {
                    card.text = text;
                }
            }
            (Body::Drawing { strokes }, Target::Label(id)) => {
                if let Some(label) = strokes.iter_mut().find(|s| s.id == id) {
                    label.text = text;
                }
            }
            (Body::Drawing { strokes }, Target::Color { fill, .. }) => {
                let Some(color) = sketch::parse_hex(&text) else {
                    draft.invalid = true;
                    self.draft = Some(draft);
                    cx.notify();
                    return false;
                };
                let hex = format!("#{color:06X}");
                if fill {
                    self.sketch.style.fill = Some(hex.clone());
                } else {
                    self.sketch.ink = Some(color);
                }
                if let Some(item) = strokes.iter_mut().find(|s| Some(s.id) == self.selected) {
                    if fill {
                        item.style.fill = Some(hex);
                    } else {
                        item.color = hex;
                    }
                }
            }
            (Body::Drawing { strokes }, Target::NewLabel { points, ink, width }) => {
                if !text.trim().is_empty() {
                    let id = Uuid::new_v4();
                    strokes.push(synapbuddy_core::rich::Stroke {
                        anchors: [None; 2],
                        bindings: [None; 2],
                        id,
                        shape: synapbuddy_core::rich::Shape::Text,
                        points: points.to_vec(),
                        text,
                        width,
                        color: format!("#{ink:06X}"),
                        style: self.sketch.style.clone(),
                    });
                    self.selected = Some(id);
                }
            }
            _ => return false,
        }
        if matches!(
            target,
            Target::NewLabel { .. } | Target::Label(_) | Target::Color { .. }
        ) {
            self.sketch.focus.focus(window, cx);
        }
        self.save(before, cx);
        self.draft.is_none()
    }

    fn form(&self, draft: &Draft, t: &Theme, cx: &mut Context<Self>) -> Div {
        let mut actions = row()
            .gap(px(t.gap))
            .flex_wrap()
            .child(
                button("apply", tr(cx, "block-done"), t).on_click(cx.listener(
                    |this, _, window, cx| {
                        this.finish_edit(window, cx);
                    },
                )),
            )
            .child(
                button("cancel", tr(cx, "block-cancel"), t).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.draft = None;
                        cx.notify();
                    },
                )),
            );
        if let Target::Header(col) = draft.target
            && let Some(Body::Table(table)) = self.asset.as_ref().map(|a| &a.body)
            && table.columns.len() > 1
        {
            actions = actions.child(
                button("remove", tr(cx, "block-remove"), t)
                    .text_color(rgb(t.danger))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.draft = None;
                        this.change(cx, |body| {
                            if let Body::Table(table) = body {
                                let key = table.columns.remove(col).id;
                                for row in &mut table.rows {
                                    row.values.remove(&key);
                                }
                            }
                        });
                    })),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap(px(t.gap))
            .p(px(t.gap))
            .bg(rgb(t.surface))
            .capture_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                match e.keystroke.key.as_str() {
                    "enter" if !e.keystroke.modifiers.shift => {
                        this.finish_edit(window, cx);
                    }
                    "escape" => {
                        this.draft = None;
                        cx.notify();
                    }
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .when(matches!(draft.target, Target::Color { .. }), |s| {
                s.child(tr(cx, "sketch-hex"))
            })
            .child(
                div()
                    .h(px(t.line_height * 2. + 16.))
                    .p_2()
                    .bg(rgb(t.bg))
                    .rounded(px(t.radius))
                    .border_1()
                    .border_color(rgb(t.accent))
                    .child(draft.editor.clone()),
            )
            .when(draft.invalid, |s| {
                s.child(div().text_color(rgb(t.danger)).child(tr(
                    cx,
                    if matches!(draft.target, Target::Color { .. }) {
                        "sketch-invalid-hex"
                    } else {
                        "block-invalid-number"
                    },
                )))
            })
            .child(actions)
    }
}

impl Render for BlockView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme(cx);
        if self.sketch.page.is_some() {
            return self.page_layer(&t, cx);
        }
        let root = div()
            .w_full()
            .min_w_0()
            .flex_shrink_0()
            .rounded(px(t.radius))
            .overflow_hidden()
            .text_size(px(t.ui_size))
            .text_color(rgb(t.ink))
            .border_1()
            .border_color(rgb(t.border))
            .bg(rgb(t.bg));
        let Some(asset) = &self.asset else {
            return root
                .p(px(t.gap))
                .text_color(rgb(t.danger))
                .child(tr(cx, "block-invalid"));
        };
        let (mut tools, body) = match &asset.body {
            Body::Table(table) => self.table(table, &t, cx),
            Body::Drawing { strokes } => self.drawing(strokes, &t, cx),
            Body::Canvas(board) => self.board(board, &t, cx),
        };
        let sketch = matches!(asset.body, Body::Drawing { .. });
        if !sketch && !self.undo.is_empty() {
            tools = tools.child(
                button("undo", tr(cx, "block-undo"), &t)
                    .on_click(cx.listener(|this, _, _, cx| this.undo(cx))),
            );
        }
        if !sketch && !self.redo.is_empty() {
            tools = tools.child(
                button("redo", tr(cx, "redo"), &t)
                    .on_click(cx.listener(|this, _, _, cx| this.history(true, cx))),
            );
        }
        if let Some(draft) = &self.draft
            && !self.inline_label()
        {
            root.child(self.form(draft, &t, cx))
                .child(body.opacity(0.65))
        } else {
            root.child(
                tools
                    .flex_wrap()
                    .p(px(t.gap))
                    .gap(px(t.gap))
                    .bg(rgb(t.surface)),
            )
            .child(body)
        }
    }
}
