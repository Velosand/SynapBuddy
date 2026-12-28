//! Single-window application shell. Source text stays authoritative in all three modes.
mod document;
mod preferences;
mod shell;

use crate::{
    blocks::{self, BlockChanged, BlockView},
    design::{self, *},
    editor::{self, Changed, Editor, Format},
    storage::Storage,
};
use gpui::{
    App, ClipboardItem, Context, Div, Entity, FocusHandle, FontWeight, KeyDownEvent, ScrollHandle,
    SharedString, StyledText, Window, div, prelude::*, px, rgb,
};
use std::collections::HashMap;
use synapbuddy_core::{
    Note, Notebook,
    markdown::{self, Block, BlockKind},
};
use uuid::Uuid;

const WELCOME: &str = include_str!("../../../assets/Welcome.md");
const SETTINGS: &str = ".synap/settings.json";
const CUSTOM: &str = ".synap/themes/custom.theme.json";

pub struct Workspace(Result<Entity<Session>, String>);

impl Workspace {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self(
            Storage::open(WELCOME)
                .map(|(storage, book)| cx.new(|cx| Session::new(storage, book, window, cx)))
                .map_err(|error| format!("{error:#}")),
        )
    }
}

impl Render for Workspace {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme(cx);
        match &self.0 {
            Ok(view) => div().size_full().child(view.clone()),
            Err(error) => column()
                .size_full()
                .p_8()
                .gap_4()
                .bg(rgb(t.bg))
                .text_color(rgb(t.ink))
                .font_family(t.ui_font)
                .child(tr(cx, "load-error"))
                .child(error.clone())
                .child(tr(cx, "preserved"))
                .child(
                    button("retry", tr(cx, "retry"), &theme(cx)).on_click(cx.listener(
                        |this, _, window, cx| {
                            *this = Self::new(window, cx);
                            cx.notify();
                        },
                    )),
                ),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
    Read,
    Live,
    Source,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Panel {
    Document,
    Settings,
    Theme,
    Import,
    Export,
}

struct Session {
    storage: Storage,
    book: Notebook,
    editor: Entity<Editor>,
    search: Entity<Editor>,
    field: Entity<Editor>,
    focus: FocusHandle,
    list: ScrollHandle,
    page: ScrollHandle,
    sidebar: bool,
    compact_list: bool,
    view: View,
    panel: Panel,
    settings: Settings,
    custom: String,
    blocks: Vec<Block>,
    inline: Option<(usize, Entity<Editor>)>,
    embeds: HashMap<String, Entity<BlockView>>,
    failed_assets: HashMap<String, String>,
    save_error: Option<String>,
    message: Option<String>,
}

impl Session {
    fn new(storage: Storage, book: Notebook, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let editor = cx.new(|cx| Editor::new(book.current().text(), window, cx));
        let search = cx.new(|cx| Editor::new("", window, cx));
        let field = cx.new(|cx| Editor::new("", window, cx));
        let focus = cx.focus_handle();
        cx.subscribe(&editor, |this, editor, _: &Changed, cx| {
            let text = editor.read(cx).text();
            if text != this.book.current().text() {
                this.book.set_text(text.to_owned());
                this.persist(cx);
            }
        })
        .detach();
        cx.subscribe(&search, |this, _, _: &Changed, cx| {
            this.list.set_offset(Default::default());
            cx.notify();
        })
        .detach();
        cx.observe_window_appearance(window, |this, window, cx| {
            this.apply_design(window, cx);
        })
        .detach();
        #[cfg(not(target_family = "wasm"))]
        {
            let session = cx.weak_entity();
            window.on_window_should_close(cx, move |window, cx| {
                session
                    .update(cx, |this, cx| {
                        if this.finish(window, cx) {
                            return true;
                        }
                        this.compact_list = false;
                        cx.notify();
                        false
                    })
                    .unwrap_or(true)
            });
        }
        let mut this = Self {
            storage,
            book,
            editor,
            search,
            field,
            focus,
            list: ScrollHandle::new(),
            page: ScrollHandle::new(),
            sidebar: true,
            compact_list: false,
            view: View::Read,
            panel: Panel::Document,
            settings: Settings::default(),
            custom: EXAMPLE.into(),
            blocks: vec![],
            inline: None,
            embeds: HashMap::new(),
            failed_assets: HashMap::new(),
            save_error: None,
            message: None,
        };
        this.load_preferences(window, cx);
        this.show_current(window, cx);
        this
    }

    fn problem(&mut self, error: impl std::fmt::Display, cx: &mut Context<Self>) {
        self.message = Some(format!("{} · {error:#}", tr(cx, "op-error")));
        cx.notify();
    }

    fn persist(&mut self, cx: &mut Context<Self>) {
        self.save_error = self
            .storage
            .save(&self.book)
            .err()
            .map(|e| format!("{e:#}"));
        cx.notify();
    }

    fn write_asset(&mut self, path: &str, data: &str, cx: &mut Context<Self>) {
        if let Err(e) = self.storage.write_asset(path, data) {
            self.failed_assets.insert(path.into(), data.into());
            self.save_error = Some(format!("{e:#}"));
        } else {
            self.failed_assets.remove(path);
            if self.failed_assets.is_empty() && self.save_error.is_some() {
                self.persist(cx);
            }
        }
        cx.notify();
    }

    fn retry(&mut self, cx: &mut Context<Self>) {
        self.persist(cx);
        for (path, data) in std::mem::take(&mut self.failed_assets) {
            self.write_asset(&path, &data, cx);
        }
    }

    // Finalize transient form input before replacing a component. GPUI delivers
    // events after this update, so flush changes synchronously before dropping views.
    fn finish(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.save_error.is_some() || !self.failed_assets.is_empty() {
            return false;
        }
        for (path, view) in self.embeds.clone() {
            let before = view.read(cx).data();
            if !view.update(cx, |v, cx| v.finish_edit(window, cx)) {
                return false;
            }
            let after = view.read(cx).data();
            if after != before
                && let Some(data) = after
            {
                self.write_asset(&path, &data, cx);
            }
        }
        self.save_error.is_none() && self.failed_assets.is_empty()
    }

    fn show_current(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let note = self.book.current();
        self.editor
            .update(cx, |e, cx| e.open(note.text(), window, cx));
        self.page.set_offset(Default::default());
        self.panel = Panel::Document;
        self.compact_list = false;
        self.view = if note.text().is_empty() {
            View::Live
        } else {
            View::Read
        };
        self.display(window, cx);
    }

    fn switch(&mut self, id: Option<Uuid>, window: &mut Window, cx: &mut Context<Self>) {
        if !self.finish(window, cx) {
            return;
        }
        self.message = None;
        match id {
            Some(id) => {
                if !self.book.select(id) {
                    return;
                }
            }
            None => {
                if let Err(e) = self.book.create() {
                    self.problem(e, cx);
                    return;
                }
                self.list.set_offset(Default::default());
                self.search.update(cx, |e, cx| e.open("", window, cx));
            }
        }
        self.persist(cx);
        self.show_current(window, cx);
    }

    fn display(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.inline = None;
        self.embeds.clear();
        self.blocks.clear();
        match self.view {
            View::Read => {
                self.focus.focus(window, cx);
                self.blocks = markdown::parse(self.book.current().text());
                for block in &self.blocks {
                    let BlockKind::Embed(reference) = &block.kind else {
                        continue;
                    };
                    let path = reference.source.clone();
                    if self.embeds.contains_key(&path) {
                        continue;
                    }
                    let Ok(data) = self.storage.read_asset(&path) else {
                        continue;
                    };
                    let child = cx.new(|cx| BlockView::new(&reference.kind, &data, window, cx));
                    self.embeds.insert(path.clone(), child.clone());
                    cx.subscribe(&child, move |this, child, event: &BlockChanged, cx| {
                        if this.embeds.get(&path) == Some(&child) {
                            this.write_asset(&path, &event.0, cx);
                        }
                    })
                    .detach();
                }
            }
            View::Live | View::Source => self.editor.update(cx, |e, cx| {
                e.set_live(self.view == View::Live, cx);
                e.focus(window, cx);
            }),
        }
        cx.notify();
    }

    fn change_view(&mut self, view: View, window: &mut Window, cx: &mut Context<Self>) {
        if !self.finish(window, cx) {
            return;
        }
        self.view = view;
        self.display(window, cx);
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let mods = event.keystroke.modifiers;
        match event.keystroke.key.as_str() {
            "escape" if self.panel != Panel::Document => self.back(window, cx),
            "escape" if self.compact_list => {
                self.compact_list = false;
                cx.notify();
            }
            "escape" if self.inline.is_some() => self.change_view(View::Read, window, cx),
            #[cfg(not(target_family = "wasm"))]
            "f11" => window.toggle_fullscreen(),
            "n" if mods.secondary(cx) => self.switch(None, window, cx),
            "," if mods.secondary(cx) => self.open_panel(Panel::Settings, window, cx),
            "f" if mods.secondary(cx) => {
                self.compact_list = self.narrow(window, cx);
                self.sidebar = true;
                self.search
                    .update(cx, |e, cx| e.select_range(0..e.text().len(), window, cx));
                cx.notify();
            }
            _ => return,
        }
        cx.stop_propagation();
    }
}
