//! Local note model and on-disk format. No UI, platform, or account state.

use serde::{Deserialize, Serialize};
use thiserror::Error;

const FORMAT: u32 = 1;

#[derive(Debug, Error)]
pub enum NotebookError {
    #[error("Cannot read notebook data: {0}")]
    Invalid(#[from] serde_json::Error),
    #[error("Unsupported notebook format {0}")]
    Unsupported(u32),
    #[error("Invalid note IDs or active note")]
    InvalidNotes,
    #[error("Note ID space exhausted")]
    Full,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Note {
    id: u64,
    text: String,
}

impl Note {
    pub fn id(&self) -> u64 {
        self.id
    }
    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn title(&self) -> &str {
        self.text
            .lines()
            .map(str::trim)
            .find(|line| !line.is_empty())
            .unwrap_or("Untitled")
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    format: u32,
    active: u64,
    notes: Vec<Note>,
}

/// A nonempty local notebook. IDs are stable within this notebook only.
#[derive(Debug)]
pub struct Notebook {
    snapshot: Snapshot,
    selected: usize,
}

impl Notebook {
    pub fn new(first_note: String) -> Self {
        Self {
            snapshot: Snapshot {
                format: FORMAT,
                active: 1,
                notes: vec![Note {
                    id: 1,
                    text: first_note,
                }],
            },
            selected: 0,
        }
    }

    pub fn decode(source: &str) -> Result<Self, NotebookError> {
        let snapshot: Snapshot = serde_json::from_str(source)?;
        if snapshot.format != FORMAT {
            return Err(NotebookError::Unsupported(snapshot.format));
        }
        let notes = &snapshot.notes;
        if notes.first().is_none_or(|n| n.id == 0)
            || notes.windows(2).any(|pair| pair[0].id >= pair[1].id)
        {
            return Err(NotebookError::InvalidNotes);
        }
        let selected = notes
            .binary_search_by_key(&snapshot.active, Note::id)
            .map_err(|_| NotebookError::InvalidNotes)?;
        Ok(Self { snapshot, selected })
    }

    pub fn encode(&self) -> Result<String, NotebookError> {
        Ok(serde_json::to_string(&self.snapshot)?)
    }

    pub fn notes(&self) -> &[Note] {
        &self.snapshot.notes
    }
    pub fn current(&self) -> &Note {
        &self.notes()[self.selected]
    }

    pub fn select(&mut self, id: u64) -> bool {
        let Ok(index) = self.notes().binary_search_by_key(&id, Note::id) else {
            return false;
        };
        self.selected = index;
        self.snapshot.active = id;
        true
    }

    pub fn create(&mut self) -> Result<(), NotebookError> {
        let id = self
            .notes()
            .last()
            .expect("nonempty notebook")
            .id
            .checked_add(1)
            .ok_or(NotebookError::Full)?;
        self.selected = self.notes().len();
        self.snapshot.notes.push(Note {
            id,
            text: String::new(),
        });
        self.snapshot.active = id;
        Ok(())
    }

    pub fn set_text(&mut self, text: String) {
        self.snapshot.notes[self.selected].text = text;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reopens_with_selection_and_contents_intact() {
        let mut book = Notebook::new("One".into());
        book.create().unwrap();
        book.set_text("\n  Łódź 🧠 \n# Markdown\n".into());
        assert_eq!(book.current().title(), "Łódź 🧠");
        assert!(!book.select(789));
        assert_eq!(book.current().id(), 2);
        assert!(book.select(1));
        let copy = Notebook::decode(&book.encode().unwrap()).unwrap();
        assert_eq!(copy.notes(), book.notes());
        assert_eq!(copy.current().text(), "One");
    }

    #[test]
    fn blank_notes_have_a_label_without_changing_content() {
        let mut book = Notebook::new("Hello".into());
        book.create().unwrap();
        assert_eq!(book.current().text(), "");
        assert_eq!(book.current().title(), "Untitled");
    }

    #[test]
    fn refuses_damaged_or_incompatible_data() {
        for data in [
            "garbage",
            r#"{"format":2,"active":1,"notes":[{"id":1,"text":"a"}]}"#,
            r#"{"format":1,"active":1,"notes":[]}"#,
            r#"{"format":1,"active":2,"notes":[{"id":1,"text":"a"}]}"#,
            r#"{"format":1,"active":1,"notes":[{"id":1,"text":"a"},{"id":1,"text":"b"}]}"#,
            r#"{"format":1,"active":1,"notes":[{"id":1,"text":"a","unknown":true}]}"#,
        ] {
            assert!(Notebook::decode(data).is_err(), "{data}");
        }
    }
}
