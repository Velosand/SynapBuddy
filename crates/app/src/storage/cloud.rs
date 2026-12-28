use super::*;
use synapbuddy_sync::checkpoint;
use synapbuddy_sync::{Files, Replica};

impl Storage {
    pub fn cloud(&self, id: Uuid) -> Result<(Self, Notebook, Replica)> {
        let (storage, book) = Self::load(self.backend.cloud(id)?, "")?;
        let replica = match checkpoint::load(&storage.location())? {
            Some(data) => Replica::restore(&data).map_err(anyhow::Error::msg)?,
            None => Replica::default(),
        };
        Ok((storage, book, replica))
    }

    pub fn checkpoint(&self, replica: &Replica) -> Result<()> {
        checkpoint::store(&self.location(), &replica.snapshot())
    }

    pub fn changed(&self) -> Result<bool> {
        let _guard = self.backend.lock()?;
        if self.backend.read(MANIFEST)? != self.manifest {
            return Ok(true);
        }
        for (id, stored) in &self.stored {
            if self.required(&path_for(*id))? != stored.raw {
                return Ok(true);
            }
        }
        for (path, raw) in self.assets.borrow().iter() {
            if self.required(path)? != *raw {
                return Ok(true);
            }
        }
        if let Some(active) = self.active {
            let path = page_path(active);
            if !self.assets.borrow().contains_key(&path) && self.backend.read(&path)?.is_some() {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub fn files(&self) -> Result<Files> {
        let _guard = self.backend.lock()?;
        let mut files = Files::new();
        self.verify(MANIFEST, self.manifest.as_deref())?;
        files.insert(MANIFEST.into(), self.required(MANIFEST)?);
        for id in self.stored.keys().chain(self.trash.iter()) {
            let path = path_for(*id);
            let raw = self.required(&path)?;
            if let Some(entry) = self.stored.get(id) {
                ensure!(entry.raw == raw, "Note changed externally");
            }
            let note = Note::from_markdown(&raw, Some(*id))?;
            files.insert(path, raw);
            let page = page_path(*id);
            if let Some(raw) = self.backend.read(&page)? {
                files.insert(page, raw);
            }
            for block in parse(note.text()) {
                if let BlockKind::Embed(embed) = block.kind {
                    validate_embed_path(&embed.source)?;
                    if let Some(raw) = self.backend.read(&embed.source)? {
                        files.insert(embed.source, raw);
                    }
                }
            }
        }
        Ok(files)
    }

    // Only materialize a validated projection, retaining unreferenced files
    // for recovery. Never overwrite a simultaneous CLI or external change.
    pub fn merge_files(&mut self, before: &Files, next: &Files) -> Result<Notebook> {
        let _guard = self.backend.lock()?;
        let raw = next.get(MANIFEST).context("Missing synced manifest")?;
        let manifest: Manifest = serde_json::from_str(raw)?;
        ensure!(manifest.version == 1, "Invalid schema");
        let mut notes = Vec::new();
        let mut ids = HashSet::new();
        let mut allowed = HashSet::from([MANIFEST.to_string()]);
        for id in manifest.notes.iter().chain(&manifest.trash) {
            ensure!(ids.insert(*id) && !id.is_nil(), "Invalid note ID");
            let path = path_for(*id);
            let note =
                Note::from_markdown(next.get(&path).context("Missing synced note")?, Some(*id))?;
            allowed.insert(path);
            allowed.insert(page_path(*id));
            for block in parse(note.text()) {
                if let BlockKind::Embed(embed) = block.kind {
                    validate_embed_path(&embed.source)?;
                    allowed.insert(embed.source);
                }
            }
            if manifest.notes.contains(id) {
                notes.push(note)
            }
        }
        Notebook::from_notes(manifest.id, notes, manifest.active)?;
        let mut changes = Vec::new();
        for (path, data) in next {
            ensure!(allowed.contains(path), "Unexpected synced path");
            if before.get(path) == Some(data) {
                continue;
            }
            let old = self.backend.read(path)?;
            if old.as_ref() == Some(data) {
                continue;
            }
            ensure!(
                old.as_ref() == before.get(path),
                "Concurrent change to {path}"
            );
            changes.push((path, data, old.is_some()));
        }
        changes.sort_by_key(|(path, _, _)| path.as_str() == MANIFEST);
        for (path, data, replace) in changes {
            self.backend.write(path, data, replace)?;
        }
        // Text-only updates leave the drawing and table views mounted. Retain
        // their exact comparison baselines, including local preferences.
        let mut baselines = self.assets.borrow().clone();
        baselines.retain(|p, _| !before.contains_key(p) || before.get(p) == next.get(p));
        #[cfg(not(target_family = "wasm"))]
        drop(_guard);
        let book = self.reload()?;
        *self.assets.get_mut() = baselines;
        Ok(book)
    }
}
#[cfg(all(test, not(target_family = "wasm")))]
mod tests {
    use super::*;
    #[test]
    fn text_update_keeps_mounted_drawing_writable() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let (mut storage, book) =
            Storage::load(platform::Backend::at(dir.path().into())?, "initial")?;
        let path = page_path(book.current().id());
        let data =
            serde_json::json!({"version":1,"id":Uuid::new_v4(),"kind":"drawing","strokes":[]})
                .to_string();
        storage.write_asset(&path, &data)?;
        let before = storage.files()?;
        let mut after = before.clone();
        after.insert(
            path_for(book.current().id()),
            book.current().markdown().replace("initial", "changed"),
        );
        storage.merge_files(&before, &after)?;
        storage.write_asset(&path, &data)?;
        Ok(())
    }

    #[test]
    fn cloud_isolated_from_local_and_stale_edits_rejected() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let (mut local, _) = Storage::load(platform::Backend::at(dir.path().into())?, "private")?;
        let id = Uuid::new_v4();
        let (mut cloud, mut book, mut replica) = local.cloud(id)?;
        assert_eq!(book.current().text(), "");
        book.set_text("shared".into());
        cloud.save(&book)?;
        let files = cloud.files()?;
        replica.capture(&files).unwrap();
        cloud.checkpoint(&replica)?;
        drop(cloud);
        let (mut cloud, _, replica) = local.cloud(id)?;
        assert_eq!(replica.files().unwrap(), files);
        let mut bad = files.clone();
        bad.insert("../unsafe".into(), "".into());
        assert!(cloud.merge_files(&files, &bad).is_err());
        let mut remote = files.clone();
        let path = path_for(book.current().id());
        remote.insert(
            path.clone(),
            book.current().markdown().replace("shared", "updated"),
        );
        cloud.backend.write(&path, "external", true)?;
        assert!(cloud.merge_files(&files, &remote).is_err());
        assert_eq!(local.reload()?.current().text(), "private");
        Ok(())
    }
}
