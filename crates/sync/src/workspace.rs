use crate::{Files, assets};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};
use synapbuddy_core::Note;
use uuid::Uuid;

const MANIFEST: &str = ".synap/workspace.json";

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

#[derive(Debug, Ord, PartialOrd, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) enum Key {
    Workspace,
    Header(Uuid),
    Revision(Uuid),
    Trashed(Uuid),
    Index(Uuid),
    Asset(String, assets::Part),
}

// Keep the revision value independent from the rest of the front matter. Every
// editor keystroke can bump that value while a CLI edits tags and comments.
fn revision_value(header: &str) -> Option<std::ops::Range<usize>> {
    let mut offset = 0;
    for line in header.split_inclusive('\n') {
        if let Some(value) = line.strip_prefix("revision:") {
            let start = offset + line.len() - value.trim_start().len();
            return Some(start..start + value.trim().len());
        }
        offset += line.len();
    }
    None
}

#[derive(Default, PartialEq)]
pub(crate) struct Projection {
    pub fields: BTreeMap<Key, Value>,
    pub texts: BTreeMap<Uuid, String>,
}

impl Projection {
    pub fn read(files: &Files) -> Result<(Self, Uuid)> {
        let manifest: Manifest =
            serde_json::from_str(files.get(MANIFEST).context("Missing manifest")?)?;
        ensure!(
            manifest.version == 1
                && !manifest.id.is_nil()
                && manifest.notes.contains(&manifest.active),
            "Invalid workspace manifest"
        );
        let mut state = Self::default();
        state.fields.insert(Key::Workspace, json!(manifest.id));
        let mut seen = HashSet::from([MANIFEST.to_owned()]);
        for (trash, list) in [(false, manifest.notes), (true, manifest.trash)] {
            for (index, id) in list.into_iter().enumerate() {
                let path = format!("Notes/{id}.md");
                ensure!(seen.insert(path.clone()), "Duplicate note {id}");
                let raw = files
                    .get(&path)
                    .with_context(|| format!("Missing {path}"))?;
                let note = Note::from_markdown(raw, Some(id))?;
                let mut header = raw[..raw.len() - note.text().len()].to_string();
                if let Some(range) = revision_value(&header) {
                    state
                        .fields
                        .insert(Key::Revision(id), json!(&header[range.clone()]));
                    header.replace_range(range, "1");
                }
                state.fields.insert(Key::Header(id), json!(header));
                state.fields.insert(Key::Index(id), json!(index));
                state.fields.insert(Key::Trashed(id), json!(trash));
                state.texts.insert(id, note.text().to_owned());
            }
        }
        let mut unique = HashSet::new();
        for (path, raw) in files {
            if !seen.contains(path) {
                ensure!(unique.insert(path.to_lowercase()), "Ambiguous asset {path}");
                assets::read(&mut state.fields, path, raw)?;
            }
        }
        Ok((state, manifest.active))
    }

    pub fn files(self, active: Option<Uuid>) -> Result<Files> {
        let mut files = Files::new();
        if self.fields.is_empty() {
            return Ok(files);
        }
        let id: Uuid = serde_json::from_value(
            self.fields
                .get(&Key::Workspace)
                .context("Missing workspace ID")?
                .clone(),
        )?;
        ensure!(!id.is_nil(), "Invalid workspace ID");
        let mut live = Vec::new();
        let mut deleted = Vec::new();
        let mut assets = BTreeMap::<_, assets::Parts>::new();
        for (key, value) in &self.fields {
            match key {
                Key::Header(id) => {
                    let mut header = value.as_str().context("Invalid note header")?.to_owned();
                    if let Some(revision) = self.fields.get(&Key::Revision(*id))
                        && let Some(range) = revision_value(&header)
                    {
                        let revision = revision.as_str().context("Invalid revision")?;
                        ensure!(revision.parse::<u64>().is_ok(), "Invalid revision");
                        header.replace_range(range, revision);
                    }
                    let body = self.texts.get(id).map_or("", String::as_str);
                    let raw = format!("{header}{body}");
                    ensure!(
                        Note::from_markdown(&raw, Some(*id))?.text() == body,
                        "Invalid note header"
                    );
                    let index = self
                        .fields
                        .get(&Key::Index(*id))
                        .and_then(Value::as_u64)
                        .context("Missing note index")?;
                    let trash = self
                        .fields
                        .get(&Key::Trashed(*id))
                        .and_then(Value::as_bool)
                        .context("Missing note status")?;
                    let list = if trash { &mut deleted } else { &mut live };
                    list.push((index, *id));
                    files.insert(format!("Notes/{id}.md"), raw);
                }
                Key::Asset(path, part) => assets.entry(path).or_default().insert(part, value)?,
                _ => {}
            }
        }
        // Concurrent appends tie at the same index. UUID order is deterministic.
        live.sort_unstable();
        deleted.sort_unstable();
        if live.is_empty() {
            // Different peers may have trashed the last two notes concurrently.
            live.push(deleted.pop().context("Workspace has no notes")?);
        }
        let notes: Vec<_> = live.into_iter().map(|(_, id)| id).collect();
        let manifest = Manifest {
            version: 1,
            id,
            active: active.filter(|id| notes.contains(id)).unwrap_or(notes[0]),
            notes,
            trash: deleted.into_iter().map(|(_, id)| id).collect(),
        };
        files.insert(
            MANIFEST.into(),
            serde_json::to_string_pretty(&manifest)? + "\n",
        );
        let mut unique = HashSet::new();
        for (path, parts) in assets {
            if let Some(raw) = parts.render(path)? {
                ensure!(unique.insert(path.to_lowercase()), "Ambiguous asset {path}");
                files.insert(path.clone(), raw);
            }
        }
        Ok(files)
    }
}
