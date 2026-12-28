//! Offline workspace replicas. Call capture before applying incoming updates so
//! local edits, including edits made by external tools, have their own history.

mod assets;
pub mod checkpoint;
mod workspace;

use anyhow::{Result, ensure};
use serde_json::Value;
use similar::{Algorithm, ChangeTag, utils::diff_chars};
use std::collections::BTreeMap;
use uuid::Uuid;
use workspace::{Key, Projection};
use yrs::{
    Any, Doc, GetString, Map, Options, Out, ReadTxn, StateVector, Text, TextRef, Transact,
    TransactionMut, Update, WriteTxn, updates::decoder::Decode,
};

pub type Files = BTreeMap<String, String>;
const ROOT: &str = "synapbuddy.workspace.v1";

#[derive(Default)]
pub struct Replica {
    doc: Doc,
    // A collaborator opening another note shouldn't change the local selection.
    active: Option<Uuid>,
}

impl Replica {
    /// A snapshot is also a complete Yjs v1 update. A restart always receives a
    /// fresh client ID so two installations can safely fork the same snapshot.
    pub fn snapshot(&self) -> Vec<u8> {
        self.doc
            .transact()
            .encode_state_as_update_v1(&StateVector::default())
    }

    pub fn restore(bytes: &[u8]) -> Result<Self, String> {
        let replica = Self::default();
        replica.integrate(bytes).map_err(|e| e.to_string())?;
        replica.files()?;
        Ok(replica)
    }

    fn integrate(&self, bytes: &[u8]) -> Result<()> {
        let update = Update::decode_v1(bytes)?;
        let mut txn = self.doc.transact_mut();
        txn.apply_update(update)?;
        ensure!(
            !txn.has_missing_updates(),
            "Missing sync history, request a full snapshot"
        );
        Ok(())
    }

    /// Validate on a disposable replica. Corrupt updates and incomplete deltas
    /// must never replace a good local checkpoint.
    pub fn apply(&mut self, bytes: &[u8]) -> Result<(), String> {
        let candidate = Self {
            doc: Doc::with_options(Options::with_client_id(self.doc.client_id())),
            active: self.active,
        };
        candidate
            .integrate(&self.snapshot())
            .map_err(|e| e.to_string())?;
        candidate.integrate(bytes).map_err(|e| e.to_string())?;
        candidate.files()?;
        *self = candidate;
        Ok(())
    }

    pub fn files(&self) -> Result<Files, String> {
        self.project().map_err(|e| e.to_string())
    }

    fn project(&self) -> Result<Files> {
        let txn = self.doc.transact();
        let Some(map) = txn.get_map(ROOT) else {
            return Ok(Files::new());
        };
        let mut state = Projection::default();
        for (key, value) in map.iter(&txn) {
            let Out::Any(Any::String(raw)) = value else {
                anyhow::bail!("Invalid workspace register")
            };
            let key: Key = serde_json::from_str(key)?;
            if let Key::Header(id) = key
                && let Some(text) = txn.get_text(id.to_string())
            {
                state.texts.insert(id, text.get_string(&txn));
            }
            state
                .fields
                .insert(key, serde_json::from_str::<Value>(&raw)?);
        }
        state.files(self.active)
    }

    /// Capture a complete workspace. Returns only the new operations for an
    /// already connected peer. Use snapshot() for reconnects and disk storage.
    pub fn capture(&mut self, files: &Files) -> Result<Option<Vec<u8>>, String> {
        self.diff(files).map_err(|e| e.to_string())
    }

    fn diff(&mut self, files: &Files) -> Result<Option<Vec<u8>>> {
        if files.is_empty() {
            return Ok(None);
        }
        let (after, active) = Projection::read(files)?;
        let current = self.project()?;
        let before = if current.is_empty() {
            Projection::default()
        } else {
            Projection::read(&current)?.0
        };
        self.active = Some(active);
        if after == before {
            return Ok(None);
        }
        let mut txn = self.doc.transact_mut();
        let map = txn.get_or_insert_map(ROOT);
        for key in before.fields.keys() {
            if !after.fields.contains_key(key) {
                map.remove(&mut txn, &serde_json::to_string(key)?);
            }
        }
        for (key, value) in &after.fields {
            if before.fields.get(key) != Some(value) {
                map.insert(&mut txn, serde_json::to_string(key)?, value.to_string());
            }
        }
        for (id, body) in after.texts {
            let text = txn.get_or_insert_text(id.to_string());
            let old = text.get_string(&txn);
            if old != body {
                edit(&text, &mut txn, &old, &body);
            }
        }
        Ok(Some(txn.encode_update_v1()))
    }
}

// Yrs uses byte offsets by default. Trim the unchanged ends before diffing so
// ordinary keystrokes in a long document require just one insert or deletion.
fn edit(text: &TextRef, txn: &mut TransactionMut<'_>, old: &str, body: &str) {
    let common = |(a, b): &(char, char)| a == b;
    let prefix: usize = old
        .chars()
        .zip(body.chars())
        .take_while(common)
        .map(|(c, _)| c.len_utf8())
        .sum();
    let (a, b) = (&old[prefix..], &body[prefix..]);
    let suffix: usize = a
        .chars()
        .rev()
        .zip(b.chars().rev())
        .take_while(common)
        .map(|(c, _)| c.len_utf8())
        .sum();
    let (a, b) = (&a[..a.len() - suffix], &b[..b.len() - suffix]);
    let mut offset = prefix as u32;
    // Bound the quadratic worst case of a full external rewrite.
    let segments = if a.is_empty() || b.is_empty() || a.len() + b.len() > 8192 {
        vec![(ChangeTag::Delete, a), (ChangeTag::Insert, b)]
    } else {
        diff_chars(Algorithm::Myers, a, b)
    };
    for (tag, chunk) in segments {
        if chunk.is_empty() {
            continue;
        }
        let len = chunk.len() as u32;
        match tag {
            ChangeTag::Equal => offset += len,
            ChangeTag::Delete => text.remove_range(txn, offset, len),
            ChangeTag::Insert => {
                text.insert(txn, offset, chunk);
                offset += len;
            }
        }
    }
}
