use crate::Tool;
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use synapbuddy_core::{
    Note, Notebook,
    markdown::{BlockKind, parse, valid_asset_stem},
    rich::Asset,
};
use tempfile::NamedTempFile;
use uuid::Uuid;

const INDEX: &str = ".synap/workspace.json";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    version: u32,
    id: Uuid,
    active: Uuid,
    notes: Vec<Uuid>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    trash: Vec<Uuid>,
}

impl Manifest {
    fn parse(raw: &str) -> Result<Self> {
        let index: Self = serde_json::from_str(raw)?;
        let mut ids = HashSet::new();
        ensure!(
            index.version == 1
                && !index.id.is_nil()
                && index.notes.contains(&index.active)
                && index
                    .notes
                    .iter()
                    .chain(&index.trash)
                    .all(|id| !id.is_nil() && ids.insert(*id)),
            "Invalid or unsupported workspace manifest"
        );
        Ok(index)
    }

    fn includes(&self, id: &Uuid) -> bool {
        self.notes.contains(id) || self.trash.contains(id)
    }
}

/// Hold the same advisory lock as the desktop for just one operation.
/// Paths are constants, UUIDs or checked sidecar names. Never follow links.
struct Disk {
    root: PathBuf,
    _lock: File,
}

impl Disk {
    fn open(root: &Path, read_only: bool) -> Result<Self> {
        let root = root
            .canonicalize()
            .context("Workspace directory unavailable")?;
        let file = File::options()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(resolve(&root, "notebook.lock")?)?;
        if read_only {
            file.try_lock_shared()
        } else {
            file.try_lock()
        }
        .context("Workspace busy, retry shortly")?;
        Ok(Self { root, _lock: file })
    }

    fn read(&self, path: &str) -> Result<Option<String>> {
        let file = resolve(&self.root, path)?;
        match fs::read_to_string(file) {
            Ok(raw) => Ok(Some(raw)),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    fn required(&self, path: &str) -> Result<String> {
        self.read(path)?.with_context(|| format!("Missing {path}"))
    }

    fn write(&self, path: &str, old: Option<&str>, new: &str) -> Result<()> {
        let dest = resolve(&self.root, path)?;
        let dir = dest.parent().context("Missing workspace directory")?;
        fs::create_dir_all(dir)?;
        let mut temp = NamedTempFile::new_in(dir)?;
        temp.write_all(new.as_bytes())?;
        temp.as_file().sync_all()?;
        ensure!(
            self.read(path)?.as_deref() == old,
            "File changed externally, read it again"
        );
        if old.is_some() {
            temp.persist(dest)?;
        } else {
            temp.persist_noclobber(dest)?;
        }
        Ok(())
    }

    fn publish(&self, old: Option<&str>, index: &Manifest) -> Result<()> {
        self.write(INDEX, old, &(serde_json::to_string_pretty(index)? + "\n"))
    }

    fn note(&self, id: Uuid) -> Result<(Note, String)> {
        let raw = self.required(&format!("Notes/{id}.md"))?;
        Ok((Note::from_markdown(&raw, Some(id))?, raw))
    }

    fn insert(&self, note: &Note) -> Result<Value> {
        self.validate_links("", note.text())?;
        let raw = note.markdown();
        self.write(&format!("Notes/{}.md", note.id()), None, &raw)?;
        Ok(summary(note, &raw))
    }

    fn validate_links(&self, old: &str, body: &str) -> Result<()> {
        let previous = links(old);
        for path in links(body) {
            if previous.contains(&path) {
                continue;
            }
            let (kind, page) = asset_path(&path)?;
            ensure!(page.is_none(), "Page drawings cannot be embedded");
            ensure!(
                Asset::decode(kind, &self.required(&path)?).is_some(),
                "Invalid asset {path}"
            );
        }
        Ok(())
    }

    fn asset(
        &self,
        index: &Manifest,
        path: &str,
        update: Option<(Value, Option<String>)>,
    ) -> Result<Value> {
        let (kind, page) = asset_path(path)?;
        if let Some(id) = page {
            ensure!(index.includes(&id), "Unknown page");
            ensure!(
                update.is_none() || index.notes.contains(&id),
                "Restore the trashed note first"
            );
        }
        let old = self.read(path)?;
        let raw = if let Some((value, expected)) = update {
            ensure!(
                old.as_deref().map(etag) == expected,
                "Asset changed or missing, check its etag"
            );
            let raw = serde_json::to_string_pretty(&value)? + "\n";
            let new = Asset::decode(kind, &raw).context("Invalid asset for this path")?;
            ensure!(!new.id.is_nil(), "Missing asset ID");
            if let Some(previous) = &old {
                let current =
                    Asset::decode(kind, previous).context("Unsupported asset is read-only")?;
                ensure!(current.id == new.id, "Cannot change asset ID");
            }
            self.write(path, old.as_deref(), &raw)?;
            raw
        } else {
            old.context("Asset does not exist")?
        };
        ensure!(Asset::decode(kind, &raw).is_some(), "Unsupported asset");
        Ok(json!({"path":path, "asset":serde_json::from_str::<Value>(&raw)?, "etag":etag(&raw)}))
    }
}

fn resolve(root: &Path, path: &str) -> Result<PathBuf> {
    let mut current = root.to_path_buf();
    let mut parts = path.split('/').peekable();
    while let Some(part) = parts.next() {
        ensure!(
            !matches!(part, "" | "." | "..") && !part.contains(['\\', ':']),
            "Invalid path"
        );
        current.push(part);
        match fs::symlink_metadata(&current) {
            Ok(meta) => {
                #[cfg(windows)]
                {
                    use std::os::windows::fs::MetadataExt;
                    ensure!(
                        meta.file_attributes() & 0x400 == 0,
                        "Unsupported reparse point"
                    );
                }
                ensure!(
                    if parts.peek().is_some() {
                        meta.is_dir()
                    } else {
                        meta.is_file()
                    },
                    "Unsupported workspace path"
                );
            }
            Err(e) if e.kind() == ErrorKind::NotFound => (),
            Err(e) => return Err(e.into()),
        }
    }
    Ok(current)
}

fn asset_path(path: &str) -> Result<(&'static str, Option<Uuid>)> {
    for (folder, kind) in [
        ("drawings/", "drawing"),
        ("canvases/", "canvas"),
        ("data/", "table"),
    ] {
        if let Some(stem) = path
            .strip_prefix(folder)
            .and_then(|name| name.strip_suffix(&format!(".{kind}.json")))
            .filter(|s| valid_asset_stem(s))
        {
            if kind == "drawing"
                && let Some(s) = stem.to_ascii_lowercase().strip_prefix("page-")
                && s.len() == 36
                && let Ok(id) = s.parse::<Uuid>()
            {
                ensure!(path == page_path(id), "Use canonical page path");
                return Ok((kind, Some(id)));
            }
            return Ok((kind, None));
        }
    }
    bail!("Expected a drawing, canvas or table path relative to the workspace")
}

fn page_path(id: Uuid) -> String {
    format!("drawings/page-{id}.drawing.json")
}

fn links(body: &str) -> Vec<String> {
    parse(body)
        .into_iter()
        .filter_map(|b| match b.kind {
            BlockKind::Embed(e) => Some(e.source),
            _ => None,
        })
        .collect()
}

fn etag(raw: &str) -> String {
    format!("{:x}", Sha256::digest(raw.as_bytes()))
}

fn summary(note: &Note, raw: &str) -> Value {
    json!({"id":note.id(), "title":note.title(), "revision":note.revision(), "etag":etag(raw)})
}

pub fn init(root: &Path, body: String) -> Result<Value> {
    fs::create_dir_all(root)?;
    let disk = Disk::open(root, false)?;
    ensure!(
        disk.read(INDEX)?.is_none() && disk.read("notebook.json")?.is_none(),
        "Workspace already exists"
    );
    let book = Notebook::new(body);
    let note = book.current();
    let result = disk.insert(note)?;
    disk.publish(
        None,
        &Manifest {
            version: 1,
            id: book.id(),
            active: note.id(),
            notes: vec![note.id()],
            trash: vec![],
        },
    )?;
    Ok(result)
}

pub fn run(root: &Path, tool: Tool) -> Result<Value> {
    let disk = Disk::open(root, tool.read_only())?;
    let raw = disk.required(INDEX)?;
    let mut index = Manifest::parse(&raw)?;
    match tool {
        Tool::List { .. } | Tool::Search { .. } => {
            let ids = if matches!(tool, Tool::List { trash: true }) {
                &index.trash
            } else {
                &index.notes
            };
            let query = if let Tool::Search { query } = tool {
                Some(query.to_lowercase())
            } else {
                None
            };
            let mut notes = Vec::new();
            for id in ids {
                let (note, source) = disk.note(*id)?;
                let mut item = summary(&note, &source);
                if let Some(q) = &query {
                    let Some((i, line)) = note
                        .text()
                        .lines()
                        .enumerate()
                        .find(|(_, line)| line.to_lowercase().contains(q))
                    else {
                        continue;
                    };
                    item["line"] = json!(i + 1);
                    item["preview"] = json!(line.chars().take(240).collect::<String>());
                }
                notes.push(item);
            }
            Ok(json!({"workspace":index.id, "active":index.active, "notes":notes}))
        }
        Tool::Read { id } => {
            ensure!(index.includes(&id), "Unknown note");
            let (note, source) = disk.note(id)?;
            let mut item = summary(&note, &source);
            item["body"] = json!(note.text());
            item["trash"] = json!(index.trash.contains(&id));
            item["assets"] = json!(links(note.text()));
            item["page"] = json!(page_path(id));
            item["has_page"] = json!(disk.read(&page_path(id))?.is_some());
            Ok(item)
        }
        Tool::Create { body } => {
            let book = Notebook::new(body);
            let result = disk.insert(book.current())?;
            index.notes.push(book.current().id());
            disk.publish(Some(&raw), &index)?;
            Ok(result)
        }
        Tool::Restore { id } => {
            ensure!(index.trash.contains(&id), "Unknown trash entry");
            let (note, source) = disk.note(id)?;
            index.trash.retain(|v| *v != id);
            index.notes.push(id);
            disk.publish(Some(&raw), &index)?;
            Ok(summary(&note, &source))
        }
        Tool::ReadAsset { path } => disk.asset(&index, &path, None),
        Tool::PutAsset { path, asset, etag } => disk.asset(&index, &path, Some((asset, etag))),
        Tool::Trash {
            id,
            etag: ref expected,
        }
        | Tool::Write {
            id,
            etag: ref expected,
            ..
        }
        | Tool::Replace {
            id,
            etag: ref expected,
            ..
        }
        | Tool::Rename {
            id,
            etag: ref expected,
            ..
        } => {
            ensure!(index.notes.contains(&id), "Unknown active note");
            let (note, source) = disk.note(id)?;
            ensure!(*expected == etag(&source), "Note changed, read it again");
            let mut book = Notebook::from_notes(index.id, vec![note], id)?;
            match tool {
                Tool::Trash { .. } => {
                    let pos = index.notes.iter().position(|v| *v == id).unwrap();
                    index.notes.remove(pos);
                    if index.notes.is_empty() {
                        book.remove(id)?;
                        disk.insert(book.current())?;
                        index.notes.push(book.current().id());
                    }
                    if index.active == id {
                        index.active = index.notes[pos.min(index.notes.len() - 1)];
                    }
                    index.trash.push(id);
                    disk.publish(Some(&raw), &index)?;
                    return Ok(json!({"id":id, "trash":true}));
                }
                Tool::Rename { title, .. } => book.rename(id, &title)?,
                Tool::Write { body, .. } => book.set_text(body),
                Tool::Replace {
                    find, replacement, ..
                } => {
                    let body = book.current().text();
                    ensure!(
                        !find.is_empty()
                            && body.find(&find).is_some()
                            && body.find(&find) == body.rfind(&find),
                        "Expected one unique match"
                    );
                    book.set_text(body.replacen(&find, &replacement, 1));
                }
                _ => unreachable!(),
            }
            let result = book.current();
            ensure!(
                result.revision() <= Note::MAX_REVISION,
                "Revision exhausted"
            );
            let old = Note::from_markdown(&source, Some(id))?;
            if old.text() == result.text() {
                return Ok(summary(result, &source));
            }
            disk.validate_links(old.text(), result.text())?;
            let next = result.markdown();
            disk.write(&format!("Notes/{id}.md"), Some(&source), &next)?;
            Ok(summary(result, &next))
        }
    }
}
