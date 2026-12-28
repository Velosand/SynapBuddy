use serde::Deserialize;
use std::collections::HashSet;
use thiserror::Error;
use uuid::Uuid;

#[derive(Debug, Error)]
pub enum NotebookError {
    #[error("Cannot read legacy notebook: {0}")]
    Invalid(#[from] serde_json::Error),
    #[error("Unsupported legacy notebook format {0}")]
    Unsupported(u32),
    #[error("Invalid document ID, workspace ID or selection")]
    InvalidNotes,
    #[error("Invalid or repeated {0} field in Markdown front matter")]
    Metadata(&'static str),
    #[error("This notebook has no space for another document")]
    Full,
}

/// The editor owns the body. The storage layer alone sees the metadata envelope.
#[derive(Clone, Debug)]
pub struct Note {
    id: Uuid,
    revision: u64,
    header: String,
    text: String,
}

impl Note {
    /// Highest integer that is exactly interoperable with JavaScript tooling.
    pub const MAX_REVISION: u64 = 9_007_199_254_740_991;

    fn new(text: String) -> Self {
        Self {
            id: Uuid::new_v4(),
            revision: 1,
            header: String::new(),
            text,
        }
    }

    pub fn id(&self) -> Uuid {
        self.id
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The caller supplies a localized fallback for a blank note.
    pub fn title(&self) -> &str {
        let line = self
            .text
            .lines()
            .map(str::trim)
            .find(|line| !line.is_empty())
            .unwrap_or_default();
        let body = line.trim_start_matches('#');
        if (1..=6).contains(&(line.len() - body.len())) && body.starts_with(char::is_whitespace) {
            body.trim_start()
        } else {
            line
        }
    }

    /// Import ordinary Markdown as well as native files. Leave unrelated front matter opaque.
    pub fn from_markdown(source: &str, fallback: Option<Uuid>) -> Result<Self, NotebookError> {
        let (header, text) = split_metadata(source).unwrap_or(("", source));
        let mut id = None;
        let mut revision = None;
        for line in header.lines() {
            if let Some(value) = line.strip_prefix("id:") {
                let value = value
                    .trim()
                    .parse::<Uuid>()
                    .map_err(|_| NotebookError::Metadata("id"))?;
                if id.replace(value).is_some() || value.is_nil() {
                    return Err(NotebookError::Metadata("id"));
                }
            } else if let Some(value) = line.strip_prefix("revision:") {
                let value = value
                    .trim()
                    .parse::<u64>()
                    .map_err(|_| NotebookError::Metadata("revision"))?;
                if revision.replace(value).is_some() || value == 0 || value > Self::MAX_REVISION {
                    return Err(NotebookError::Metadata("revision"));
                }
            }
        }
        let id = id.or(fallback).unwrap_or_else(Uuid::new_v4);
        if fallback.is_some_and(|expected| id != expected) || id.is_nil() {
            return Err(NotebookError::InvalidNotes);
        }
        Ok(Self {
            id,
            revision: revision.unwrap_or(1),
            header: header.into(),
            text: text.into(),
        })
    }

    pub fn markdown(&self) -> String {
        let eol = if self.header.contains("\r\n") {
            "\r\n"
        } else {
            "\n"
        };
        let mut out = format!("---{eol}");
        let mut has_id = false;
        let mut has_revision = false;
        for line in self.header.split_inclusive('\n') {
            has_id |= line.starts_with("id:");
            if let Some(value) = line.strip_prefix("revision:") {
                has_revision = true;
                out.push_str(&line.replacen(value.trim(), &self.revision.to_string(), 1));
            } else {
                out.push_str(line);
            }
        }
        if !has_id {
            out.push_str(&format!("id: {}{eol}", self.id));
        }
        if !has_revision {
            out.push_str(&format!("revision: {}{eol}", self.revision));
        }
        out.push_str(&format!("---{eol}"));
        out.push_str(&self.text);
        out
    }
}

fn split_metadata(source: &str) -> Option<(&str, &str)> {
    let source = source
        .strip_prefix("---\n")
        .or_else(|| source.strip_prefix("---\r\n"))?;
    let mut offset = 0;
    for line in source.split_inclusive('\n') {
        if line.trim_end() == "---" {
            return Some((&source[..offset], &source[offset + line.len()..]));
        }
        offset += line.len();
    }
    None
}

/// An ordered, nonempty notebook. IDs stay stable through edits and reordering.
#[derive(Debug)]
pub struct Notebook {
    id: Uuid,
    notes: Vec<Note>,
    selected: usize,
}

impl Notebook {
    pub fn new(first_note: String) -> Self {
        Self {
            id: Uuid::new_v4(),
            notes: vec![Note::new(first_note)],
            selected: 0,
        }
    }

    pub fn from_notes(id: Uuid, notes: Vec<Note>, active: Uuid) -> Result<Self, NotebookError> {
        let mut ids = HashSet::new();
        if id.is_nil() || notes.iter().any(|n| !ids.insert(n.id)) {
            return Err(NotebookError::InvalidNotes);
        }
        let selected = notes
            .iter()
            .position(|n| n.id == active)
            .ok_or(NotebookError::InvalidNotes)?;
        Ok(Self {
            id,
            notes,
            selected,
        })
    }

    pub fn id(&self) -> Uuid {
        self.id
    }
    pub fn notes(&self) -> &[Note] {
        &self.notes
    }
    pub fn current(&self) -> &Note {
        &self.notes[self.selected]
    }

    pub fn select(&mut self, id: Uuid) -> bool {
        let Some(index) = self.notes.iter().position(|n| n.id == id) else {
            return false;
        };
        self.selected = index;
        true
    }

    pub fn create(&mut self) -> Result<(), NotebookError> {
        self.notes.try_reserve(1).map_err(|_| NotebookError::Full)?;
        self.selected = self.notes.len();
        self.notes.push(Note::new(String::new()));
        Ok(())
    }

    pub fn set_text(&mut self, text: String) {
        let note = &mut self.notes[self.selected];
        if note.text != text {
            note.text = text;
            note.revision += 1;
        }
    }

    /// Convert the original numeric-ID snapshot once. The caller retains the original file.
    pub fn migrate_legacy(source: &str) -> Result<Self, NotebookError> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct LegacyNote {
            id: u64,
            text: String,
        }
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Snapshot {
            format: u32,
            active: u64,
            notes: Vec<LegacyNote>,
        }

        let old: Snapshot = serde_json::from_str(source)?;
        if old.format != 1 {
            return Err(NotebookError::Unsupported(old.format));
        }
        if old.notes.first().is_none_or(|n| n.id == 0)
            || old.notes.windows(2).any(|p| p[0].id >= p[1].id)
        {
            return Err(NotebookError::InvalidNotes);
        }
        let selected = old
            .notes
            .iter()
            .position(|n| n.id == old.active)
            .ok_or(NotebookError::InvalidNotes)?;
        let notes = old.notes.into_iter().map(|n| Note::new(n.text)).collect();
        Ok(Self {
            id: Uuid::new_v4(),
            notes,
            selected,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn revisions_and_ids_survive_round_trip() {
        let mut book = Notebook::new("# First".into());
        let first = book.current().id();
        book.create().unwrap();
        assert_ne!(book.current().id(), first);
        assert!(book.current().title().is_empty());
        book.set_text("## Łódź 🧠".into());
        book.set_text("## Łódź 🧠".into());
        assert_eq!(book.current().revision(), 2);
        let note = Note::from_markdown(&book.current().markdown(), None).unwrap();
        assert_eq!(note.id(), book.current().id());
        assert_eq!(note.title(), "Łódź 🧠");
        assert_eq!(note.revision(), 2);
        assert!(!book.select(Uuid::nil()));
        assert!(book.select(first));
        assert_eq!(book.current().title(), "First");
    }

    #[test]
    fn edit_preserves_raw_metadata_and_plugin_source() {
        let id = Uuid::new_v4();
        let raw = format!(
            "---\r\nid: {id}\r\nrevision:  12\r\ncustom:\r\n  id: foo\r\n# my comment\r\n---\r\n# Title\r\n~~~synap:unknown\r\n[]\r\n~~~\r\n"
        );
        let note = Note::from_markdown(&raw, Some(id)).unwrap();
        assert_eq!(note.markdown(), raw);
        let mut book = Notebook::from_notes(Uuid::new_v4(), vec![note], id).unwrap();
        book.set_text(book.current().text().replace("Title", "Changed"));
        assert_eq!(
            book.current().markdown(),
            raw.replace("revision:  12", "revision:  13")
                .replace("Title", "Changed")
        );
    }

    #[test]
    fn rejects_invalid_metadata_identity_and_legacy_data() {
        for header in ["id: bad", "revision: 0", "revision: 2\nrevision: 1"] {
            assert!(Note::from_markdown(&format!("---\n{header}\n---\n"), None).is_err());
        }
        let note = Note::new(String::new());
        assert!(Note::from_markdown(&note.markdown(), Some(Uuid::new_v4())).is_err());
        assert!(
            Notebook::from_notes(Uuid::new_v4(), vec![note.clone(), note.clone()], note.id())
                .is_err()
        );
        for data in [
            "garbage",
            r#"{"format":2,"active":1,"notes":[{"id":1,"text":"a"}]}"#,
            r#"{"format":1,"active":1,"notes":[]}"#,
            r#"{"format":1,"active":2,"notes":[{"id":1,"text":"a"}]}"#,
            r#"{"format":1,"active":1,"notes":[{"id":1,"text":"a"},{"id":1,"text":"b"}]}"#,
        ] {
            assert!(Notebook::migrate_legacy(data).is_err(), "{data}");
        }
    }
}
