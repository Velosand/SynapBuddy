//! Cloud workspaces have separate caches. Local data never enters the wire protocol.
use super::*;
use anyhow::{Context as _, Result, ensure};
use ewebsock::{WsEvent, WsMessage, WsReceiver, WsSender};
use serde_json::{Value, json};
use std::sync::mpsc::{self, Receiver};
use synapbuddy_sync::Replica;
pub(super) mod attachments;
mod comments;
mod controls;

const CONNECTION: &str = ".synap/connection.json";
fn endpoint() -> &'static str {
    option_env!("SYNAPBUDDY_SERVER").unwrap_or("http://localhost:47831")
}

#[derive(Default)]
pub(super) struct Cloud {
    pub setup: bool,
    signing_in: bool,
    token: Option<String>,
    local: Option<Storage>,
    socket: Option<(WsSender, WsReceiver)>,
    workspace: Option<Uuid>,
    resume: Option<Uuid>,
    replica: Replica,
    first: bool,
    ready: bool,
    online: bool,
    ticks: u32,
    retry: u32,
    spaces: Vec<Value>,
    history: Vec<Value>,
    members: Vec<Value>,
    peers: HashMap<String, Value>,
    last_presence: Value,
    pending: Option<(Action, Receiver<Result<Value, u16>>)>,
    notice: Option<&'static str>,
    input: Option<Entity<Editor>>,
    pub(super) dirty: bool,
    billing: Value,
    unacked: usize,
    thread: Option<comments::Thread>,
}
enum Action {
    Comments(Uuid),
    Posted(Uuid, String),
    DeleteComment(Uuid),
    Billing,
    Payment,
    Login,
    List,
    Created,
    Invite,
    History,
    Members,
    Removed,
}

impl Cloud {
    pub fn active(&self) -> bool {
        self.local.is_some()
    }
    pub fn authenticated(&self) -> bool {
        self.token.is_some()
    }
    pub fn status(&self) -> &'static str {
        if !self.online {
            "cloud-offline"
        } else if self.unacked > 0 || self.dirty {
            "cloud-saving"
        } else {
            "cloud-online"
        }
    }
    pub fn presence_label(&self, note: Uuid, cx: &App) -> String {
        let n = self
            .peers
            .values()
            .filter(|v| v["note"] == json!(note))
            .count();
        if n > 0 {
            format!("{n} {}", tr(cx, "cloud-peers"))
        } else {
            String::new()
        }
    }
    fn request(&mut self, action: Action, path: &str, body: Option<Value>) {
        if self.pending.is_some() && !matches!(self.pending, Some((Action::Comments(_), _))) {
            return;
        }
        let url = format!("{}{path}", endpoint());
        let mut req = if matches!(action, Action::Removed | Action::DeleteComment(_)) {
            ehttp::Request::delete(&url)
        } else if let Some(data) = body {
            let mut req = ehttp::Request::post(url, data.to_string().into_bytes());
            req.headers = ehttp::Headers::new(&[("Content-Type", "application/json")]);
            req
        } else {
            ehttp::Request::get(url)
        };
        if let Some(token) = &self.token {
            req.headers
                .insert("Authorization", format!("Bearer {token}"));
        }
        let (tx, rx) = mpsc::channel();
        self.pending = Some((action, rx));
        self.notice = Some("cloud-loading");
        ehttp::fetch(req, move |r| {
            let result = r.map_err(|_| 0u16).and_then(|res| {
                if !res.ok {
                    return Err(res.status);
                }
                Ok(serde_json::from_slice(&res.bytes).unwrap_or(Value::Null))
            });
            let _ = tx.send(result);
        });
    }
    fn send(&mut self, msg: WsMessage) {
        if let Some((tx, _)) = &mut self.socket {
            if matches!(msg, WsMessage::Binary(_)) {
                self.unacked += 1;
            }
            tx.send(msg)
        }
    }
    fn disconnect(&mut self) {
        self.socket = None;
        self.online = false;
        self.ready = false;
        self.unacked = 0;
        self.peers.clear();
        self.last_presence = Value::Null;
        self.retry = 40;
    }
}

impl Session {
    #[cfg(not(target_family = "wasm"))]
    fn credential(&self) -> keyring::Result<keyring::Entry> {
        let dir = self
            .cloud
            .local
            .as_ref()
            .unwrap_or(&self.storage)
            .location();
        keyring::Entry::new("SynapBuddy", &format!("{}|{dir}", endpoint()))
    }

    pub(super) fn start_cloud(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.cloud.input = Some(cx.new(|cx| Editor::new("", window, cx)));
        let choice = self
            .storage
            .read_asset(CONNECTION)
            .ok()
            .and_then(|s| serde_json::from_str::<Value>(&s).ok());
        self.cloud.setup = choice.is_none();
        if let Some(v) = choice
            && v["mode"] == "cloud"
        {
            #[cfg(not(target_family = "wasm"))]
            {
                self.cloud.token = self.credential().and_then(|e| e.get_password()).ok();
            }
            self.cloud.resume = serde_json::from_value(v["workspace"].clone()).ok();
            self.cloud.setup = true;
            self.cloud.signing_in = true;
            if self.cloud.token.is_some() {
                if let Ok(id) = serde_json::from_value(v["workspace"].clone())
                    && let Err(e) = self.open_cloud(id, window, cx)
                {
                    self.problem(e, cx);
                }
                self.cloud.request(Action::List, "/v1/workspaces", None);
            }
        }
        if self.cloud.setup {
            self.focus.focus(window, cx);
        }
        cx.spawn_in(window, async move |weak, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(100))
                    .await;
                if weak
                    .update_in(cx, |this, window, cx| {
                        if let Err(e) = this.tick_cloud(window, cx) {
                            this.cloud.disconnect();
                            this.cloud.notice = Some("cloud-error");
                            this.problem(e, cx);
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }

    pub(super) fn choose_local(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.finish(window, cx) {
            return;
        }
        let local = self.cloud.local.as_mut().unwrap_or(&mut self.storage);
        let book = match local.reload() {
            Ok(book) => book,
            Err(e) => {
                self.problem(e, cx);
                return;
            }
        };
        // reload clears the asset baseline.
        let _ = local.read_asset(CONNECTION);
        if let Err(e) =
            local.write_asset(CONNECTION, &json!({"version":1,"mode":"local"}).to_string())
        {
            self.problem(e, cx);
            return;
        }
        if let Some(local) = self.cloud.local.take() {
            self.storage = local
        }
        if let Some(token) = self.cloud.token.take() {
            let mut req = ehttp::Request::post(
                format!("{}/auth/logout", endpoint()),
                json!({"token":token}).to_string().into_bytes(),
            );
            req.headers = ehttp::Headers::new(&[("Content-Type", "application/json")]);
            ehttp::fetch(req, |_| {});
            #[cfg(not(target_family = "wasm"))]
            let _ = self.credential().and_then(|e| e.delete_credential());
        }
        self.editor
            .update(cx, |editor, cx| editor.set_peers(Vec::new(), cx));
        self.cloud = Cloud {
            input: Some(cx.new(|cx| Editor::new("", window, cx))),
            ..Default::default()
        };
        self.message = None;
        self.book = book;
        self.load_preferences(window, cx);
        self.show_current(window, cx);
    }

    fn open_cloud(&mut self, id: Uuid, window: &mut Window, cx: &mut Context<Self>) -> Result<()> {
        if self.cloud.workspace == Some(id) {
            return Ok(());
        }
        ensure!(self.finish(window, cx), "Finish current edit");
        let local = self.cloud.local.as_mut().unwrap_or(&mut self.storage);
        let (storage, book, replica) = local.cloud(id)?;
        let first = replica.files().map_err(anyhow::Error::msg)?.is_empty();
        let _ = local.read_asset(CONNECTION);
        local.write_asset(
            CONNECTION,
            &json!({"version":1,"mode":"cloud","workspace":id}).to_string(),
        )?;
        let old = std::mem::replace(&mut self.storage, storage);
        if self.cloud.local.is_none() {
            self.cloud.local = Some(old);
        }
        self.cloud.disconnect();
        self.cloud.pending = None;
        self.editor
            .update(cx, |editor, cx| editor.set_peers(Vec::new(), cx));
        self.cloud.retry = 0;
        self.cloud.first = first;
        self.cloud.dirty = true;
        self.cloud.workspace = Some(id);
        self.cloud.resume = Some(id);
        self.cloud.replica = replica;
        self.cloud.thread = None;
        self.cloud
            .input
            .as_ref()
            .unwrap()
            .update(cx, |field, cx| field.open("", window, cx));
        self.cloud.history.clear();
        self.cloud.members.clear();
        self.cloud.setup = first;
        self.cloud.signing_in = false;
        self.book = book;
        self.message = None;
        self.load_preferences(window, cx);
        self.show_current(window, cx);
        if first {
            self.focus.focus(window, cx)
        }
        Ok(())
    }

    fn response(
        &mut self,
        action: Action,
        value: Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        self.cloud.notice = None;
        match action {
            Action::Comments(note) => {
                if let Some(thread) = self.cloud.thread.as_mut().filter(|t| t.note == note) {
                    thread.items = serde_json::from_value(value)?;
                }
            }
            Action::Posted(note, old) => {
                if let Some(thread) = self.cloud.thread.as_mut().filter(|t| t.note == note) {
                    thread.items.push(value);
                    if thread.input.read(cx).text() == old {
                        thread
                            .input
                            .update(cx, |field, cx| field.open("", window, cx));
                    }
                }
            }
            Action::DeleteComment(note) => self.refresh_comments(note),
            Action::Billing => self.cloud.billing = value,
            Action::Payment => {
                if let Some(url) = value["url"].as_str()
                    && (url.starts_with("https://checkout.stripe.com/")
                        || url.starts_with("https://billing.stripe.com/"))
                {
                    cx.open_url(url)
                }
            }
            Action::Login => {
                self.cloud.input.as_ref().unwrap().update(cx, |field, cx| {
                    field.open("", window, cx);
                    field.set_placeholder(String::new());
                });
                let token = value["token"].as_str().context("Invalid login")?;
                #[cfg(not(target_family = "wasm"))]
                if self
                    .credential()
                    .and_then(|e| e.set_password(token))
                    .is_err()
                {
                    self.message = Some(tr(cx, "cloud-volatile"));
                }
                self.cloud.token = Some(token.into());
                self.cloud.request(Action::List, "/v1/workspaces", None);
            }
            Action::List => {
                self.cloud.spaces = serde_json::from_value(value)?;
                if self.cloud.workspace.is_none() || self.cloud.signing_in {
                    let personal = self
                        .cloud
                        .spaces
                        .iter()
                        .find(|space| {
                            self.cloud.resume.is_some_and(|id| space["id"] == json!(id))
                                && space["role"] != "viewer"
                        })
                        .or_else(|| self.cloud.spaces.iter().find(|v| v["personal"] == true))
                        .context("No personal workspace")?;
                    let id = serde_json::from_value(personal["id"].clone())?;
                    if self.cloud.workspace == Some(id) {
                        self.cloud.signing_in = false;
                        self.cloud.setup = false;
                        self.cloud.retry = 0;
                        self.show_current(window, cx);
                    } else {
                        self.open_cloud(id, window, cx)?;
                    }
                }
            }
            Action::Created => {
                self.open_cloud(serde_json::from_value(value["id"].clone())?, window, cx)?;
                self.cloud.request(Action::List, "/v1/workspaces", None);
            }
            Action::Invite => {
                let code = value["code"].as_str().context("Missing invitation")?;
                self.cloud.input.as_ref().unwrap().update(cx, |field, cx| {
                    field.open(code, window, cx);
                    field.select_range(0..code.len(), window, cx);
                });
                cx.write_to_clipboard(ClipboardItem::new_string(code.into()));
                self.cloud.notice = Some("cloud-invited");
            }
            Action::History => self.cloud.history = serde_json::from_value(value)?,
            Action::Members => self.cloud.members = serde_json::from_value(value)?,
            Action::Removed => self.cloud.members.clear(),
        }
        Ok(())
    }

    fn tick_cloud(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Result<()> {
        self.cloud.ticks = self.cloud.ticks.wrapping_add(1);
        if let Some((_, rx)) = &self.cloud.pending
            && let Ok(result) = rx.try_recv()
        {
            let (action, _) = self.cloud.pending.take().unwrap();
            match result {
                Ok(v) => self.response(action, v, window, cx)?,
                Err(code) => {
                    self.cloud.notice = Some(match code {
                        401 => "cloud-denied",
                        0 => "cloud-offline",
                        _ => "cloud-error",
                    })
                }
            }
            cx.notify();
        }
        if let Some(thread) = &self.cloud.thread {
            if thread.note != self.book.current().id() {
                self.cloud.thread = None;
            } else if self.cloud.ticks.is_multiple_of(30)
                && self.cloud.online
                && self.panel == Panel::Document
            {
                self.refresh_comments(thread.note);
            }
        }
        if self.save_error.is_some()
            || !self.failed_assets.is_empty()
            || self
                .embeds
                .values()
                .chain(self.ink.view.iter())
                .any(|v| v.read(cx).busy())
        {
            return Ok(());
        }
        let scan = self.cloud.ticks.is_multiple_of(10);
        if scan && self.storage.changed()? {
            let book = self.storage.reload()?;
            self.receive_book(book, true, window, cx);
            self.cloud.dirty = true;
        }
        let Some(id) = self.cloud.workspace else {
            return Ok(());
        };
        if !self.cloud.first && (self.cloud.dirty || scan) {
            let files = self.storage.files()?;
            if let Some(delta) = self
                .cloud
                .replica
                .capture(&files)
                .map_err(anyhow::Error::msg)?
            {
                self.storage.checkpoint(&self.cloud.replica)?;
                if self.cloud.online {
                    self.cloud.send(WsMessage::Binary(delta));
                }
                cx.notify();
            }
            self.cloud.dirty = false;
        }
        if self.cloud.token.is_none() || self.cloud.signing_in {
            return Ok(());
        }
        if self.cloud.socket.is_none() {
            if self.cloud.retry > 0 {
                self.cloud.retry -= 1;
                return Ok(());
            }
            let url = format!("{}/v1/sync", endpoint().replacen("http", "ws", 1));
            self.cloud.socket =
                Some(ewebsock::connect(url, Default::default()).map_err(anyhow::Error::msg)?);
        }
        while let Some(event) = self.cloud.socket.as_ref().and_then(|(_, rx)| rx.try_recv()) {
            match event {
                WsEvent::Opened => self.cloud.send(WsMessage::Text(
                    json!({"token":self.cloud.token,"workspace":id}).to_string(),
                )),
                WsEvent::Message(WsMessage::Text(msg)) => {
                    let v: Value = serde_json::from_str(&msg)?;
                    match v["type"].as_str() {
                        Some("ready") => {
                            ensure!(
                                v["workspace"] == json!(id) && v["role"] != "viewer",
                                "Workspace unavailable for editing"
                            );
                            self.cloud.ready = true;
                        }
                        Some("ack") => self.cloud.unacked = self.cloud.unacked.saturating_sub(1),
                        Some("presence") => {
                            if let Some(peer) = v["connection"].as_str() {
                                if v["data"].is_null() {
                                    self.cloud.peers.remove(peer);
                                } else {
                                    self.cloud.peers.insert(peer.into(), v["data"].clone());
                                }
                            }
                        }
                        _ => {}
                    }
                }
                WsEvent::Message(WsMessage::Binary(bytes)) => {
                    ensure!(self.cloud.ready, "Missing workspace handshake");
                    let before = self.storage.files()?;
                    if !self.cloud.first {
                        // Capture even if a menu action or agent wrote just before this frame.
                        if let Some(delta) = self
                            .cloud
                            .replica
                            .capture(&before)
                            .map_err(anyhow::Error::msg)?
                            && self.cloud.online
                        {
                            self.cloud.send(WsMessage::Binary(delta));
                        }
                    }
                    let mut merged = Replica::restore(&self.cloud.replica.snapshot())
                        .map_err(anyhow::Error::msg)?;
                    if !self.cloud.first {
                        merged.capture(&before).map_err(anyhow::Error::msg)?;
                    }
                    merged.apply(&bytes).map_err(anyhow::Error::msg)?;
                    let after = merged.files().map_err(anyhow::Error::msg)?;
                    if after.is_empty() {
                        merged.capture(&before).map_err(anyhow::Error::msg)?;
                    } else if before != after {
                        let assets_changed = before.iter().chain(&after).any(|(p, _)| {
                            p.ends_with(".json")
                                && p != crate::storage::MANIFEST
                                && before.get(p) != after.get(p)
                        });
                        let book = self.storage.merge_files(&before, &after)?;
                        self.receive_book(book, assets_changed, window, cx);
                    }
                    self.storage.checkpoint(&merged)?;
                    self.cloud.replica = merged;
                    if !self.cloud.online {
                        self.cloud
                            .send(WsMessage::Binary(self.cloud.replica.snapshot()));
                        self.cloud.online = true;
                        self.cloud.notice = None;
                        if self.cloud.first {
                            self.cloud.first = false;
                            self.cloud.setup = false;
                            self.show_current(window, cx);
                        }
                    }
                }
                WsEvent::Error(_) | WsEvent::Closed => {
                    self.cloud.disconnect();
                    self.cloud.notice = Some("cloud-offline");
                }
                _ => {}
            }
            cx.notify();
        }
        let current = json!(self.book.current().id());
        let peers = self
            .cloud
            .peers
            .iter()
            .filter(|(_, peer)| peer["note"] == current)
            .filter_map(|(id, peer)| {
                Some((
                    id.clone(),
                    usize::try_from(peer["selection"].as_u64()?).ok()?,
                    usize::try_from(peer["cursor"].as_u64()?).ok()?,
                ))
            })
            .collect();
        self.editor
            .update(cx, |editor, cx| editor.set_peers(peers, cx));
        if self.cloud.online {
            let (anchor, caret) = self.editor.read(cx).presence();
            let data = json!({"note":self.book.current().id(),"cursor":caret,"selection":anchor});
            if self.cloud.last_presence != data || self.cloud.ticks.is_multiple_of(50) {
                self.cloud.send(WsMessage::Text(data.to_string()));
                self.cloud.last_presence = data;
            }
        }
        Ok(())
    }

    fn receive_book(
        &mut self,
        book: Notebook,
        assets: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let switched = self.book.current().id() != book.current().id();
        self.book = book;
        self.editor.update(cx, |e, cx| {
            e.receive(self.book.current().text(), window, cx)
        });
        if assets || switched {
            let drawing = self.ink.active && !switched;
            self.embeds.clear();
            self.load_ink(window, cx);
            if drawing {
                self.set_drawing(true, window, cx)
            }
        }
        self.sync_embeds(window, cx);
        cx.notify();
    }
}
