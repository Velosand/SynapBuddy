use crate::{
    editor::{Changed, Editor},
    storage::Storage,
};
use gpui::{Context, Div, Entity, FontWeight, ScrollHandle, Window, div, prelude::*, px, rgb};
use synapbuddy_core::Notebook;

const INK: u32 = 0x282634;
const MUTED: u32 = 0x69667a;
const ACCENT: u32 = 0x6546cd;
const RULE: u32 = 0xe7e5ed;

pub enum Workspace {
    Open(Box<NotebookView>),
    Unavailable(String),
}

pub struct NotebookView {
    book: Notebook,
    storage: Storage,
    editor: Entity<Editor>,
    save_error: Option<String>,
    list: ScrollHandle,
    sidebar_open: bool,
    narrow_list_open: bool,
}

impl Workspace {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (storage, book) = match Storage::open() {
            Ok(data) => data,
            Err(error) => return Self::Unavailable(format!("{error:#}")),
        };
        let editor = cx.new(|cx| Editor::new(book.current().text(), window, cx));
        cx.subscribe(&editor, |this, editor, _: &Changed, cx| {
            if let Self::Open(view) = this {
                view.book.set_text(editor.read(cx).text().to_owned());
                view.save(cx);
            }
        })
        .detach();
        Self::Open(Box::new(NotebookView {
            book,
            storage,
            editor,
            save_error: None,
            list: ScrollHandle::new(),
            sidebar_open: true,
            narrow_list_open: false,
        }))
    }

    fn switch(&mut self, id: Option<u64>, window: &mut Window, cx: &mut Context<Self>) {
        let Self::Open(view) = self else { return };
        match id {
            Some(id) => {
                if !view.book.select(id) {
                    return;
                }
            }
            None => {
                if let Err(error) = view.book.create() {
                    view.save_error = Some(error.to_string());
                    cx.notify();
                    return;
                }
                view.list.set_offset(Default::default());
            }
        }
        view.narrow_list_open = false;
        view.editor.update(cx, |editor, cx| {
            editor.open(view.book.current().text(), window, cx)
        });
        view.save(cx);
    }
}

impl NotebookView {
    fn save(&mut self, cx: &mut Context<Workspace>) {
        self.save_error = self.storage.save(&self.book).err().map(|e| e.to_string());
        cx.notify();
    }

    fn sidebar(&self, cx: &mut Context<Workspace>) -> Div {
        let mut list = div()
            .id("notes")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.list);
        for note in self.book.notes().iter().rev() {
            let id = note.id();
            let active = id == self.book.current().id();
            list = list.child(
                row()
                    .id(("note", id))
                    .h(px(38.))
                    .px_3()
                    .mb_1()
                    .gap_3()
                    .cursor_pointer()
                    .rounded(px(7.))
                    .text_sm()
                    .when(active, |s| {
                        s.bg(rgb(0xe7e1fb))
                            .text_color(rgb(0x5135ae))
                            .font_weight(FontWeight::SEMIBOLD)
                    })
                    .when(!active, |s| s.hover(|s| s.bg(rgb(0xecebf3))))
                    .child(page_icon())
                    .child(div().truncate().child(note.title().to_owned()))
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.switch(Some(id), window, cx)),
                    ),
            );
        }
        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(rgb(0xf6f5fa))
            .border_r_1()
            .border_color(rgb(RULE))
            .px_3()
            .child(
                row()
                    .h(px(76.))
                    .px_2()
                    .gap_3()
                    .child(logo())
                    .text_lg()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("SynapBuddy"),
            )
            .child(
                row()
                    .id("new")
                    .mx_1()
                    .h(px(38.))
                    .gap_2()
                    .cursor_pointer()
                    .justify_center()
                    .rounded(px(8.))
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(0xffffff))
                    .bg(rgb(ACCENT))
                    .hover(|s| s.bg(rgb(0x5536bd)))
                    .child(div().text_lg().child("+"))
                    .child("New note")
                    .on_click(cx.listener(|this, _, window, cx| this.switch(None, window, cx))),
            )
            .child(
                row()
                    .mt_7()
                    .mb_2()
                    .px_3()
                    .justify_between()
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("NOTES")
                    .child(self.book.notes().len().to_string()),
            )
            .child(list)
    }

    fn document(&self, narrow: bool, cx: &mut Context<Workspace>) -> Div {
        let count = self.book.current().text().split_whitespace().count();
        let label = if count == 1 { "word" } else { "words" };
        let pad = if narrow { px(22.) } else { px(54.) };
        div()
            .flex()
            .flex_col()
            .size_full()
            .child(
                row()
                    .h(px(58.))
                    .flex_shrink_0()
                    .px_5()
                    .gap_3()
                    .border_b_1()
                    .border_color(rgb(RULE))
                    .text_sm()
                    .text_color(rgb(MUTED))
                    .child(
                        row()
                            .id("sidebar")
                            .cursor_pointer()
                            .p_2()
                            .rounded_md()
                            .hover(|s| s.bg(rgb(0xf0edf9)))
                            .child(
                                div()
                                    .w(px(18.))
                                    .h(px(15.))
                                    .rounded(px(3.))
                                    .border_1()
                                    .border_color(rgb(MUTED))
                                    .child(
                                        div()
                                            .h_full()
                                            .w(px(6.))
                                            .border_r_1()
                                            .border_color(rgb(MUTED)),
                                    ),
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Workspace::Open(view) = this {
                                    if narrow {
                                        view.narrow_list_open = true;
                                    } else {
                                        view.sidebar_open = !view.sidebar_open;
                                    }
                                    cx.notify();
                                }
                            })),
                    )
                    .when(!narrow, |s| {
                        s.child("Notes")
                            .child(div().text_color(rgb(0xb9b5c5)).child("/"))
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_color(rgb(INK))
                            .child(self.book.current().title().to_owned()),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .justify_center()
                    .px(pad)
                    .pt(px(46.))
                    .child(div().size_full().max_w(px(720.)).child(self.editor.clone())),
            )
            .child(
                row()
                    .border_t_1()
                    .border_color(rgb(RULE))
                    .px_5()
                    .py_3()
                    .gap_2()
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .map(|s| {
                        if let Some(message) = &self.save_error {
                            s.text_color(rgb(0xac3131))
                                .child(format!("Unsaved · {message}"))
                        } else {
                            s.child(div().size(px(7.)).rounded_full().bg(rgb(0x329773)))
                                .child(if cfg!(target_family = "wasm") {
                                    "Local to this browser"
                                } else {
                                    "Local to this device"
                                })
                                .child(div().flex_1())
                                .child(format!("{count} {label}"))
                        }
                    }),
            )
    }
}

fn row() -> Div {
    div().flex().items_center()
}

fn page_icon() -> Div {
    div()
        .flex_shrink_0()
        .w(px(13.))
        .h(px(16.))
        .rounded(px(3.))
        .border_1()
        .border_color(rgb(0x888399))
        .px(px(2.))
        .pt(px(4.))
        .child(div().h_px().bg(rgb(0x888399)))
        .child(div().mt(px(3.)).w(px(5.)).h_px().bg(rgb(0x888399)))
}

fn logo() -> Div {
    let ring = |x, y| {
        div()
            .absolute()
            .left(px(x))
            .top(px(y))
            .size(px(13.))
            .rounded_full()
            .border_2()
            .border_color(rgb(0xffffff))
    };
    div()
        .relative()
        .size(px(32.))
        .rounded(px(10.))
        .bg(rgb(ACCENT))
        .child(ring(6., 13.))
        .child(ring(13., 6.))
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let root = div()
            .size_full()
            .flex()
            .font_family("IBM Plex Sans")
            .bg(rgb(0xffffff))
            .text_color(rgb(INK));
        let narrow = window.viewport_size().width < px(660.);
        match self {
            Self::Unavailable(message) => root
                .flex_col()
                .p_8()
                .gap_4()
                .child("Unable to open your notebook")
                .child(message.clone())
                .child("Your existing data has been left untouched."),
            Self::Open(view) => root
                .when(
                    if narrow {
                        view.narrow_list_open
                    } else {
                        view.sidebar_open
                    },
                    |s| {
                        s.child(
                            div()
                                .h_full()
                                .flex_shrink_0()
                                .map(|s| if narrow { s.w_full() } else { s.w(px(246.)) })
                                .child(view.sidebar(cx)),
                        )
                    },
                )
                .when(!narrow || !view.narrow_list_open, |s| {
                    s.child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .child(view.document(narrow, cx)),
                    )
                }),
        }
    }
}
