//! Single-window application shell. Live and Source share one Markdown buffer.
mod cloud;
mod document;
mod ink;
mod notes;
mod preferences;
mod shell;

use crate::{
    blocks::{self, BlockChanged, BlockView},
    design::{self, *},
    editor::{Changed, Editor, Format, RequestLink},
    storage::Storage,
};
use gpui::{
    App, ClipboardItem, Context, Div, Entity, FocusHandle, FontWeight, KeyDownEvent, ScrollHandle,
    SharedString, Window, div, prelude::*, px, rgb,
};
use std::collections::HashMap;
use synapbuddy_core::{Note, Notebook, markdown};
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
    cloud: cloud::Cloud,
    ink: ink::PageInk,
    actions: notes::NoteActions,
    storage: Storage,
    book: Notebook,
    editor: Entity<Editor>,
    search: Entity<Editor>,
    field: Entity<Editor>,
    link: Option<Entity<Editor>>,
    focus: FocusHandle,
    list: ScrollHandle,
    sidebar: bool,
    compact_list: bool,
    view: View,
    panel: Panel,
    settings: Settings,
    custom: String,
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
        cx.observe(&editor, |_, _, cx| cx.notify()).detach();
        cx.subscribe_in(
            &editor,
            window,
            |this, editor, _: &RequestLink, window, cx| {
                let target = editor.read(cx).link_target().unwrap_or_default();
                let field = cx.new(|cx| Editor::new(&target, window, cx));
                field.update(cx, |field, cx| {
                    field.set_placeholder("https://".into());
                    field.select_range(0..target.len(), window, cx);
                });
                this.link = Some(field);
                cx.notify();
            },
        )
        .detach();
        cx.subscribe_in(&editor, window, |this, editor, _: &Changed, window, cx| {
            let text = editor.read(cx).text();
            if text != this.book.current().text() {
                this.book.set_text(text.to_owned());
                this.persist(cx);
                this.sync_embeds(window, cx);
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
            cloud: Default::default(),
            ink: Default::default(),
            actions: notes::NoteActions::default(),
            storage,
            book,
            editor,
            search,
            field,
            link: None,
            focus,
            list: ScrollHandle::new(),
            sidebar: true,
            compact_list: false,
            view: View::Live,
            panel: Panel::Document,
            settings: Settings::default(),
            custom: EXAMPLE.into(),
            embeds: HashMap::new(),
            failed_assets: HashMap::new(),
            save_error: None,
            message: None,
        };
        this.load_preferences(window, cx);
        this.show_current(window, cx);
        this.start_cloud(window, cx);
        this
    }

    fn problem(&mut self, error: impl std::fmt::Display, cx: &mut Context<Self>) {
        self.message = Some(format!("{} · {error:#}", tr(cx, "op-error")));
        cx.notify();
    }

    fn persist(&mut self, cx: &mut Context<Self>) {
        self.cloud.dirty = true;
        self.save_error = self
            .storage
            .save(&self.book)
            .err()
            .map(|e| format!("{e:#}"));
        cx.notify();
    }

    fn write_asset(&mut self, path: &str, data: &str, cx: &mut Context<Self>) {
        self.cloud.dirty = true;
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
        let mut views = self.embeds.clone();
        if let Some(view) = &self.ink.view {
            views.insert(
                crate::storage::page_path(self.book.current().id()),
                view.clone(),
            );
        }
        for (path, view) in views {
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
        self.cloud.dirty = true;
        self.actions = notes::NoteActions::default();
        let note = self.book.current();
        self.editor
            .update(cx, |e, cx| e.open(note.text(), window, cx));
        self.panel = Panel::Document;
        self.compact_list = false;
        self.view = View::Live;
        self.embeds.clear();
        self.load_ink(window, cx);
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
        self.link = None;
        self.editor.update(cx, |editor, cx| {
            editor.set_live(self.view == View::Live, cx);
            editor.focus(window, cx);
        });
        self.sync_embeds(window, cx);
        cx.notify();
    }

    fn sync_embeds(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let references = self.editor.read(cx).references();
        self.embeds
            .retain(|path, _| references.iter().any(|r| &r.source == path));
        for reference in references {
            let path = reference.source.clone();
            if crate::storage::is_page_path(&path) || self.embeds.contains_key(&path) {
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

        self.editor
            .update(cx, |e, cx| e.set_views(self.embeds.clone(), cx));
    }

    fn change_view(&mut self, view: View, window: &mut Window, cx: &mut Context<Self>) {
        if !self.finish(window, cx) {
            return;
        }
        self.set_drawing(false, window, cx);
        self.view = view;
        self.display(window, cx);
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.cloud.setup {
            if event.keystroke.key == "escape" {
                self.choose_local(window, cx);
            }
            return;
        }
        if self.note_key(event, window, cx) {
            return;
        }
        let mods = event.keystroke.modifiers;
        match event.keystroke.key.as_str() {
            "escape" if self.link.is_some() => self.close_link(false, window, cx),
            "enter"
                if self
                    .link
                    .as_ref()
                    .is_some_and(|e| e.read(cx).focused(window)) =>
            {
                self.close_link(true, window, cx)
            }
            "escape" if self.panel != Panel::Document => self.back(window, cx),
            "escape" if self.compact_list => {
                self.compact_list = false;
                cx.notify();
            }
            #[cfg(not(target_family = "wasm"))]
            "f11" => window.toggle_fullscreen(),
            "d" if mods.secondary(cx)
                && mods.shift
                && self.panel == Panel::Document
                && self.view == View::Live =>
            {
                if self.finish(window, cx) {
                    self.set_drawing(!self.ink.active, window, cx);
                }
            }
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
