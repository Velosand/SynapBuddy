//! One versioned workspace manifest, one Markdown file per note and independent JSON sidecars.
mod cloud;
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    cell::RefCell,
    collections::{BTreeMap, HashMap, HashSet},
    io::{Error, ErrorKind},
};
use synapbuddy_core::{
    Note, Notebook,
    markdown::{BlockKind, parse, valid_asset_stem},
    rich::Asset,
};
use uuid::Uuid;

pub const MANIFEST: &str = ".synap/workspace.json";
const SETTINGS: &str = ".synap/settings.json";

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

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Bundle {
    version: u32,
    active: Uuid,
    documents: Vec<String>,
    assets: BTreeMap<String, String>,
}

struct StoredNote {
    revision: u64,
    raw: String,
}

pub struct Storage {
    backend: platform::Backend,
    manifest: Option<String>,
    active: Option<Uuid>,
    indexed_count: usize,
    trash: Vec<Uuid>,
    stored: HashMap<Uuid, StoredNote>,
    assets: RefCell<HashMap<String, String>>,
}

fn path_for(id: Uuid) -> String {
    format!("Notes/{id}.md")
}

/// One optional drawing per note. The owner is implicit in its filename.
pub fn page_path(id: Uuid) -> String {
    format!("drawings/page-{id}.drawing.json")
}

/// Don't give a second editable instance access to another note's drawing,
/// even through an uppercase alias on a case-insensitive filesystem.
pub fn is_page_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower
        .strip_prefix("drawings/page-")
        .and_then(|name| name.strip_suffix(".drawing.json"))
        .is_some_and(|id| id.len() == 36 && Uuid::try_parse(id).is_ok())
}

fn validate_embed_path(path: &str) -> Result<()> {
    ensure!(
        valid_asset(path) && !is_page_path(path) && !path.starts_with(".synap/"),
        "Unsupported embed path {path}"
    );
    Ok(())
}

// Validate before consulting either backend. A portable workspace must be safe to
// restore on Windows even when it came from a browser or another operating system.
fn valid_asset(path: &str) -> bool {
    if path == SETTINGS || path == ".synap/connection.json" {
        return true;
    }
    let Some((dir, name)) = path.rsplit_once('/') else {
        return false;
    };
    let suffix = match dir {
        "data" => ".table.json",
        "drawings" => ".drawing.json",
        "canvases" => ".canvas.json",
        ".synap/themes" => ".theme.json",
        _ => return false,
    };
    name.strip_suffix(suffix).is_some_and(valid_asset_stem)
}

fn validate_references(notes: &[Note], assets: &BTreeMap<String, String>) -> Result<()> {
    let mut referenced = HashSet::new();
    for note in notes {
        let page = page_path(note.id());
        if let Some(data) = assets.get(&page) {
            ensure!(
                Asset::decode("drawing", data).is_some(),
                "Invalid page drawing {page}"
            );
            referenced.insert(page);
        }
        for block in parse(note.text()) {
            if let BlockKind::Embed(embed) = block.kind {
                let path = &embed.source;
                validate_embed_path(path)?;
                let data = assets
                    .get(path)
                    .with_context(|| format!("Missing asset {path}"))?;
                ensure!(
                    Asset::decode(&embed.kind, data).is_some(),
                    "Invalid asset {path}"
                );
                referenced.insert(path.to_lowercase());
            }
        }
    }
    ensure!(
        referenced.len() == assets.len(),
        "Unexpected or ambiguous assets"
    );
    Ok(())
}

impl Storage {
    pub fn open(welcome: &str) -> Result<(Self, Notebook)> {
        Self::load(platform::Backend::open()?, welcome)
    }

    fn load(backend: platform::Backend, welcome: &str) -> Result<(Self, Notebook)> {
        let mut storage = Self {
            backend,
            manifest: None,
            active: None,
            indexed_count: 0,
            trash: Vec::new(),
            stored: HashMap::new(),
            assets: RefCell::default(),
        };
        let book = if storage.backend.read(MANIFEST)?.is_some() {
            storage.reload()?
        } else {
            // Keep the original snapshot as a backup. Publish the new manifest last.
            let book = match storage.backend.legacy()? {
                Some(raw) => Notebook::migrate_legacy(&raw)?,
                None => Notebook::new(welcome.into()),
            };
            storage.save(&book)?;
            book
        };
        Ok((storage, book))
    }

    pub fn location(&self) -> String {
        self.backend.location()
    }

    /// Replace the in-memory baselines only after the entire workspace validated.
    pub fn reload(&mut self) -> Result<Notebook> {
        let _guard = self.backend.lock()?;
        let raw = self.required(MANIFEST)?;
        let manifest: Manifest =
            serde_json::from_str(&raw).context("Invalid workspace manifest")?;
        ensure!(manifest.version == 1, "Unsupported workspace version");
        let mut stored = HashMap::new();
        let mut notes = Vec::new();
        for id in manifest.notes {
            let path = path_for(id);
            let source = self.required(&path)?;
            let note = Note::from_markdown(&source, Some(id))
                .with_context(|| format!("Invalid document {path}"))?;
            stored.insert(
                id,
                StoredNote {
                    revision: note.revision(),
                    raw: source,
                },
            );
            notes.push(note);
        }
        let book = Notebook::from_notes(manifest.id, notes, manifest.active)?;
        let mut unique = HashSet::new();
        ensure!(
            manifest
                .trash
                .iter()
                .all(|id| !id.is_nil() && !stored.contains_key(id) && unique.insert(id)),
            "Invalid trash entries"
        );
        self.trash = manifest.trash;
        self.manifest = Some(raw);
        self.active = Some(manifest.active);
        self.indexed_count = book.notes().len();
        self.stored = stored;
        self.assets.get_mut().clear();
        Ok(book)
    }

    fn required(&self, path: &str) -> Result<String> {
        self.backend
            .read(path)?
            .ok_or_else(|| Error::new(ErrorKind::NotFound, path.to_owned()).into())
    }

    pub fn is_missing(error: &anyhow::Error) -> bool {
        error
            .downcast_ref::<Error>()
            .is_some_and(|e| e.kind() == ErrorKind::NotFound)
    }

    fn verify(&self, path: &str, expected: Option<&str>) -> Result<()> {
        ensure!(
            self.backend.read(path)?.as_deref() == expected,
            "{path} changed elsewhere."
        );
        Ok(())
    }

    pub fn save(&mut self, book: &Notebook) -> Result<()> {
        let _guard = self.backend.lock()?;
        let manifest_changed =
            self.active != Some(book.current().id()) || self.indexed_count != book.notes().len();
        if manifest_changed {
            self.verify(MANIFEST, self.manifest.as_deref())?;
        }
        for note in book.notes() {
            let previous = self.stored.get(&note.id());
            if previous.is_some_and(|old| old.revision == note.revision()) {
                continue;
            }
            ensure!(
                note.revision() <= Note::MAX_REVISION,
                "Document revision exhausted"
            );
            let path = path_for(note.id());
            let raw = note.markdown();
            self.verify(&path, previous.map(|old| old.raw.as_str()))?;
            self.backend.write(&path, &raw, previous.is_some())?;
            self.stored.insert(
                note.id(),
                StoredNote {
                    revision: note.revision(),
                    raw,
                },
            );
        }
        if manifest_changed {
            let manifest = Manifest {
                version: 1,
                id: book.id(),
                active: book.current().id(),
                notes: book.notes().iter().map(Note::id).collect(),
                trash: self.trash.clone(),
            };
            let raw = serde_json::to_string_pretty(&manifest)? + "\n";
            self.verify(MANIFEST, self.manifest.as_deref())?;
            self.backend
                .write(MANIFEST, &raw, self.manifest.is_some())?;
            self.manifest = Some(raw);
            self.active = Some(manifest.active);
            self.indexed_count = manifest.notes.len();
        }
        Ok(())
    }

    pub fn read_asset(&self, path: &str) -> Result<String> {
        ensure!(valid_asset(path), "Unsupported asset path {path}");
        let raw = self.required(path)?;
        self.assets
            .borrow_mut()
            .insert(path.to_owned(), raw.clone());
        Ok(raw)
    }

    pub fn trash_ids(&self) -> &[Uuid] {
        &self.trash
    }

    pub fn trashed_note(&self, id: Uuid) -> Result<Note> {
        ensure!(self.trash.contains(&id), "Missing trash entry");
        Ok(Note::from_markdown(
            &self.required(&path_for(id))?,
            Some(id),
        )?)
    }

    /// Only membership changes. Files stay in place, including shared attachments.
    pub fn trash_note(&mut self, book: &mut Notebook, id: Uuid) -> Result<()> {
        let mut next = book.clone();
        next.remove(id)?;
        self.verify(
            &path_for(id),
            self.stored.get(&id).map(|note| note.raw.as_str()),
        )?;
        self.trash.push(id);
        if let Err(error) = self.save(&next) {
            self.trash.pop();
            return Err(error);
        }
        self.stored.remove(&id);
        *book = next;
        Ok(())
    }

    pub fn restore_note(&mut self, book: &mut Notebook, id: Uuid) -> Result<()> {
        let index = self
            .trash
            .iter()
            .position(|v| *v == id)
            .context("Missing trash entry")?;
        let raw = self.required(&path_for(id))?;
        let note = Note::from_markdown(&raw, Some(id))?;
        let revision = note.revision();
        let mut next = book.clone();
        next.add(note)?;
        self.stored.insert(id, StoredNote { raw, revision });
        self.trash.remove(index);
        if let Err(error) = self.save(&next) {
            self.stored.remove(&id);
            self.trash.insert(index, id);
            return Err(error);
        }
        *book = next;
        Ok(())
    }

    /// Clone supported sidecars once per distinct source, preserving aliases
    /// within the copy. Give each new occurrence a fresh embed ID.
    pub fn duplicate_note(&mut self, book: &mut Notebook, id: Uuid, title: &str) -> Result<()> {
        self.verify(MANIFEST, self.manifest.as_deref())?;
        self.verify(&path_for(id), self.stored.get(&id).map(|s| s.raw.as_str()))?;
        let original = book.note(id).context("Unknown document")?;
        let mut next = book.clone();
        next.add(original.duplicate(title))?;
        let mut text = next.current().text().to_string();
        let mut copies: HashMap<String, (String, String)> = HashMap::new();
        let page = page_path(id);
        if let Some(raw) = self.backend.read(&page)? {
            let mut drawing = Asset::decode("drawing", &raw)
                .with_context(|| format!("Invalid page drawing {page}"))?;
            drawing.id = Uuid::new_v4();
            copies.insert(page, (page_path(next.current().id()), drawing.encode()));
        }
        for block in parse(&text).into_iter().rev() {
            let BlockKind::Embed(reference) = block.kind else {
                continue;
            };
            let path = &reference.source;
            validate_embed_path(path)?;
            if !copies.contains_key(path) {
                let raw = self.required(path)?;
                let mut asset = Asset::decode(&reference.kind, &raw)
                    .with_context(|| format!("Invalid asset {path}"))?;
                let (folder, _) = path.split_once('/').context("Missing asset folder")?;
                asset.id = Uuid::new_v4();
                let cloned = format!("{folder}/{}.{}.json", asset.id, reference.kind);
                copies.insert(path.clone(), (cloned, asset.encode()));
            }
            let raw = &text[block.range.clone()];
            let start = block.range.start + raw.find('{').context("Missing reference")?;
            let end = block.range.start + raw.rfind('}').context("Missing reference")? + 1;
            let mut json: serde_json::Value = serde_json::from_str(&text[start..end])?;
            json["id"] = Uuid::new_v4().to_string().into();
            json["source"] = copies[path].0.clone().into();
            text.replace_range(start..end, &json.to_string());
        }
        next.set_text(text);
        for (path, data) in copies.into_values() {
            self.write_asset(&path, &data)?;
        }
        self.save(&next)?;
        *book = next;
        Ok(())
    }

    pub fn write_asset(&mut self, path: &str, data: &str) -> Result<()> {
        ensure!(valid_asset(path), "Unsupported asset path {path}");
        let _guard = self.backend.lock()?;
        let previous = self.assets.borrow();
        self.verify(path, previous.get(path).map(String::as_str))?;
        self.backend
            .write(path, data, previous.contains_key(path))?;
        drop(previous);
        self.assets
            .get_mut()
            .insert(path.to_owned(), data.to_owned());
        Ok(())
    }

    /// Portable, text-only transfer. Include page drawings and referenced components.
    pub fn export(&self, book: &Notebook) -> Result<String> {
        let mut assets = BTreeMap::new();
        for note in book.notes() {
            let page = page_path(note.id());
            if let Some(raw) = self.backend.read(&page)? {
                assets.insert(page, raw);
            }
            for block in parse(note.text()) {
                if let BlockKind::Embed(embed) = block.kind {
                    validate_embed_path(&embed.source)?;
                    let raw = self.required(&embed.source)?;
                    assets.insert(embed.source, raw);
                }
            }
        }
        validate_references(book.notes(), &assets)?;
        let bundle = Bundle {
            version: 1,
            active: book.current().id(),
            documents: book.notes().iter().map(Note::markdown).collect(),
            assets,
        };
        Ok(serde_json::to_string_pretty(&bundle)?)
    }

    /// Validate every reference and conflict before writing, then add only missing files.
    pub fn import(&mut self, book: &mut Notebook, source: &str) -> Result<()> {
        let bundle: Bundle = serde_json::from_str(source).context("Invalid workspace bundle")?;
        ensure!(bundle.version == 1, "Unsupported workspace bundle");
        let mut notes = book.notes().to_vec();
        let mut incoming = Vec::new();
        let mut recovered = HashMap::new();
        let mut seen = HashSet::new();
        for raw in bundle.documents {
            let note = Note::from_markdown(&raw, None)?;
            let id = note.id();
            ensure!(
                !self.trash.contains(&id),
                "Restore {id} from trash before importing"
            );
            ensure!(
                seen.insert(id) && note.markdown() == raw,
                "Missing, noncanonical or duplicate document metadata"
            );
            if let Some(existing) = book.notes().iter().find(|n| n.id() == id) {
                ensure!(existing.markdown() == raw, "Document {id} differs locally");
                if let Some(stored) = self.stored.get(&id) {
                    self.verify(&path_for(id), Some(&stored.raw))?;
                }
            } else {
                // A previous interrupted import may have written this file before the manifest.
                let page = page_path(id);
                if !bundle.assets.contains_key(&page) {
                    ensure!(
                        self.backend.read(&page)?.is_none(),
                        "Unrelated local page drawing {page}"
                    );
                }
                if let Some(previous) = self.backend.read(&path_for(id))? {
                    ensure!(previous == raw, "Document {id} already exists");
                    recovered.insert(
                        id,
                        StoredNote {
                            revision: note.revision(),
                            raw,
                        },
                    );
                }
                notes.push(note.clone());
            }
            incoming.push(note);
        }
        ensure!(seen.contains(&bundle.active), "Invalid bundle selection");
        validate_references(&incoming, &bundle.assets)?;
        let merged = Notebook::from_notes(book.id(), notes, bundle.active)?;
        self.verify(MANIFEST, self.manifest.as_deref())?;
        let mut missing = Vec::new();
        for (path, raw) in &bundle.assets {
            match self.backend.read(path)? {
                Some(existing) => ensure!(existing == *raw, "Asset {path} differs locally"),
                None => missing.push((path, raw)),
            }
        }
        for (path, raw) in missing {
            self.write_asset(path, raw)?;
        }
        self.stored.extend(recovered);
        self.save(&merged)?;
        *book = merged;
        Ok(())
    }
}

#[cfg(not(target_family = "wasm"))]
mod platform {
    use anyhow::{Context, Result, ensure};
    use directories::ProjectDirs;
    use std::{
        fs::{self, File},
        io::{ErrorKind, Write},
        path::PathBuf,
    };
    use tempfile::NamedTempFile;

    pub struct Backend {
        dir: PathBuf,
        _lock: File,
    }

    impl Backend {
        pub fn open() -> Result<Self> {
            let dir = match std::env::var_os("SYNAPBUDDY_DATA_DIR") {
                Some(path) => PathBuf::from(path),
                None => ProjectDirs::from("app", "", "SynapBuddy")
                    .context("No local data directory")?
                    .data_local_dir()
                    .to_owned(),
            };
            Self::at(dir)
        }

        pub(super) fn at(dir: PathBuf) -> Result<Self> {
            fs::create_dir_all(&dir)?;
            let dir = dir.canonicalize()?;
            let lock = File::options()
                .create(true)
                .truncate(false)
                .read(true)
                .write(true)
                .open(dir.join("desktop.lock"))?;
            lock.try_lock()
                .context("Cannot lock notebook. Close other instances first.")?;
            Ok(Self { dir, _lock: lock })
        }

        pub fn cloud(&self, id: uuid::Uuid) -> Result<Self> {
            Self::at(self.resolve(&format!(".synap/cloud/{id}"))?)
        }

        pub fn lock(&self) -> Result<File> {
            let file = File::options()
                .create(true)
                .truncate(false)
                .read(true)
                .write(true)
                .open(self.resolve("notebook.lock")?)?;
            file.try_lock().context("Notebook busy")?;
            Ok(file)
        }

        pub fn location(&self) -> String {
            self.dir
                .display()
                .to_string()
                .trim_start_matches(r"\\?\")
                .to_string()
        }

        // All relative paths are application constants, generated UUID paths, or
        // allowlisted asset names. Reject symlinks and junctions in every component.
        fn resolve(&self, path: &str) -> Result<PathBuf> {
            let mut current = self.dir.clone();
            for component in path.split('/') {
                current.push(component);
                match fs::symlink_metadata(&current) {
                    Ok(meta) => {
                        #[cfg(windows)]
                        let linked = {
                            use std::os::windows::fs::MetadataExt;
                            meta.file_attributes() & 0x400 != 0
                        };
                        #[cfg(not(windows))]
                        let linked = meta.is_symlink();
                        ensure!(!linked, "Linked paths are unsupported in the workspace");
                    }
                    Err(e) if e.kind() == ErrorKind::NotFound => (),
                    Err(e) => return Err(e.into()),
                }
            }
            Ok(current)
        }

        pub fn legacy(&self) -> Result<Option<String>> {
            self.read("notebook.json")
        }

        pub fn read(&self, path: &str) -> Result<Option<String>> {
            match fs::read_to_string(self.resolve(path)?) {
                Ok(data) => Ok(Some(data)),
                Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
                Err(e) => Err(e.into()),
            }
        }

        pub fn write(&self, path: &str, data: &str, replace: bool) -> Result<()> {
            let dest = self.resolve(path)?;
            let dir = dest.parent().context("Missing workspace directory")?;
            fs::create_dir_all(dir)?;
            let mut temp = NamedTempFile::new_in(dir)?;
            temp.write_all(data.as_bytes())?;
            temp.as_file().sync_all()?;
            if replace {
                temp.persist(dest)?;
            } else {
                temp.persist_noclobber(dest)?;
            }
            Ok(())
        }
    }
}

#[cfg(target_family = "wasm")]
mod platform {
    use anyhow::{Context, Result, anyhow, ensure};

    const PREFIX: &str = "synapbuddy.v2/";
    pub struct Backend(web_sys::Storage, String);

    impl Backend {
        pub fn lock(&self) -> Result<Option<()>> {
            Ok(None)
        }
        pub fn cloud(&self, id: uuid::Uuid) -> Result<Self> {
            Ok(Self(self.0.clone(), format!("{PREFIX}.synap/cloud/{id}/")))
        }
        pub fn open() -> Result<Self> {
            let storage = web_sys::window()
                .context("Missing browser window")?
                .local_storage()
                .map_err(|_| anyhow!("Browser blocked local storage"))?
                .context("Local storage unavailable")?;
            Ok(Self(storage, PREFIX.into()))
        }

        pub fn location(&self) -> String {
            format!(
                "{} / {}",
                web_sys::window()
                    .and_then(|w| w.location().origin().ok())
                    .unwrap_or_default(),
                self.1
            )
        }

        pub fn legacy(&self) -> Result<Option<String>> {
            // The pre-v2 store belongs exclusively to the local workspace.
            if self.1 != PREFIX {
                return Ok(None);
            }
            self.0
                .get_item("synapbuddy.notebook")
                .map_err(|_| anyhow!("Cannot access browser storage"))
        }

        pub fn read(&self, path: &str) -> Result<Option<String>> {
            self.0
                .get_item(&format!("{}{path}", self.1))
                .map_err(|_| anyhow!("Cannot access browser storage"))
        }

        pub fn write(&self, path: &str, data: &str, replace: bool) -> Result<()> {
            ensure!(replace || self.read(path)?.is_none(), "File already exists");
            self.0
                .set_item(&format!("{}{path}", self.1), data)
                .map_err(|_| anyhow!("Browser storage full or blocked"))
        }
    }
}

#[cfg(all(test, not(target_family = "wasm")))]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    fn open(dir: &TempDir) -> Result<(Storage, Notebook)> {
        Storage::load(platform::Backend::at(dir.path().into())?, "# Welcome")
    }

    fn example_drawing() -> String {
        serde_json::json!({"version":1,"id":Uuid::new_v4(),"kind":"drawing","strokes":[]})
            .to_string()
    }

    #[test]
    fn page_drawing_follows_its_owner_and_duplicates_independently() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let (mut storage, mut book) = open(&dir)?;
        let owner = book.current().id();
        let path = page_path(owner);
        let data = example_drawing();
        let original = book.current().markdown();
        storage.write_asset(&path, &data)?;
        assert_eq!(storage.reload()?.current().markdown(), original);
        storage.duplicate_note(&mut book, owner, "Copy")?;
        let copy = page_path(book.current().id());
        let copy_data = storage.read_asset(&copy)?;
        let a = Asset::decode("drawing", &data).unwrap();
        let b = Asset::decode("drawing", &copy_data).unwrap();
        assert_ne!(a.id, b.id);
        assert_eq!(a.body, b.body);
        storage.write_asset(&copy, &example_drawing())?;
        assert_eq!(storage.read_asset(&path)?, data);
        storage.trash_note(&mut book, owner)?;
        let exported: Bundle = serde_json::from_str(&storage.export(&book)?)?;
        assert!(!exported.assets.contains_key(&path));
        assert!(exported.assets.contains_key(&copy));
        let mut book = storage.reload()?;
        storage.restore_note(&mut book, owner)?;
        assert_eq!(book.current().markdown(), original);
        assert_eq!(storage.read_asset(&path)?, data);
        Ok(())
    }

    #[test]
    fn transfers_only_owned_page_drawings_and_rejects_conflicts() -> Result<()> {
        let src = tempfile::tempdir()?;
        let dest = tempfile::tempdir()?;
        let (mut storage, source) = open(&src)?;
        let (mut destination, mut book) = open(&dest)?;
        let path = page_path(source.current().id());
        let data = example_drawing();
        storage.write_asset(&path, &data)?;
        let bundle = storage.export(&source)?;
        let mut bad: Bundle = serde_json::from_str(&bundle)?;
        bad.assets.insert(path.clone(), "invalid".into());
        assert!(
            destination
                .import(&mut book, &serde_json::to_string(&bad)?)
                .is_err()
        );
        bad.assets.clear();
        bad.assets
            .insert(page_path(book.current().id()), data.clone());
        assert!(
            destination
                .import(&mut book, &serde_json::to_string(&bad)?)
                .is_err()
        );
        assert!(!dest.path().join(&path).exists());
        assert_eq!(book.notes().len(), 1);
        destination.import(&mut book, &bundle)?;
        destination.import(&mut book, &bundle)?;
        assert_eq!(destination.read_asset(&path)?, data);
        let changed = example_drawing();
        destination.write_asset(&path, &changed)?;
        assert!(destination.import(&mut book, &bundle).is_err());
        assert_eq!(destination.read_asset(&path)?, changed);
        Ok(())
    }

    #[test]
    fn page_paths_are_reserved_even_through_case_aliases() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let (mut storage, mut book) = open(&dir)?;
        let id = book.current().id();
        let path = page_path(id);
        assert!(is_page_path(&path));
        assert!(is_page_path(&path.to_ascii_uppercase()));
        assert!(!is_page_path("drawings/page-layout.drawing.json"));
        storage.write_asset(&path, &example_drawing())?;
        book.set_text(format!(
            "~~~synap:drawing\n{{\"id\":\"a\",\"source\":\"{path}\"}}\n~~~"
        ));
        storage.save(&book)?;
        assert!(storage.export(&book).is_err());
        assert!(storage.duplicate_note(&mut book, id, "Copy").is_err());
        assert_eq!(book.notes().len(), 1);
        Ok(())
    }

    #[test]
    fn trash_survives_reload_excludes_exports_and_restores_original() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let (mut storage, mut book) = open(&dir)?;
        let id = book.current().id();
        let original = book.current().markdown();
        let old_bundle = storage.export(&book)?;
        storage.trash_note(&mut book, id)?;
        assert_eq!(storage.trash_ids(), &[id]);
        assert_ne!(book.current().id(), id);
        assert!(!storage.export(&book)?.contains("Welcome"));
        assert!(storage.import(&mut book, &old_bundle).is_err());
        drop(storage);
        let (mut storage, mut book) = open(&dir)?;
        assert_eq!(storage.trashed_note(id)?.markdown(), original);
        storage.restore_note(&mut book, id)?;
        assert!(storage.trash_ids().is_empty());
        assert_eq!(book.current().id(), id);
        assert_eq!(storage.reload()?.current().markdown(), original);
        Ok(())
    }

    #[test]
    fn failed_trash_does_not_hide_or_overwrite_any_notes() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let (mut storage, mut book) = open(&dir)?;
        let id = book.current().id();
        book.create()?;
        storage.save(&book)?;
        let active = book.current().id();
        fs::write(dir.path().join(MANIFEST), "outside change")?;
        assert!(storage.trash_note(&mut book, id).is_err());
        assert!(storage.trash_ids().is_empty());
        assert_eq!(book.current().id(), active);
        assert_eq!(book.notes().len(), 2);
        Ok(())
    }

    #[test]
    fn duplicate_clones_references_and_keeps_unknown_fences() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let (mut storage, mut book) = open(&dir)?;
        let path = "drawings/sketch.drawing.json";
        let drawing = example_drawing();
        storage.write_asset(path, &drawing)?;
        let embed =
            format!("~~~synap:drawing\n{{\"id\":\"a\",\"source\":\"{path}\",\"extra\":true}}\n~~~");
        let opaque = "~~~synap:unknown\nhello\n~~~";
        let original = format!("# First\n{embed}\n{embed}\n{opaque}");
        book.set_text(original.clone());
        storage.save(&book)?;
        let id = book.current().id();
        storage.duplicate_note(&mut book, id, "Second")?;
        let current = book.current();
        assert_eq!(current.title(), "Second");
        assert_ne!(current.id(), id);
        assert!(current.text().ends_with(opaque));
        assert!(current.text().contains("\"extra\":true"));
        let refs = parse(current.text())
            .into_iter()
            .filter_map(|block| {
                if let BlockKind::Embed(embed) = block.kind {
                    Some(embed)
                } else {
                    None
                }
            })
            .collect::<Vec<_>>();
        assert_eq!(refs.len(), 2);
        assert_ne!(refs[0].id, refs[1].id);
        assert_eq!(refs[0].source, refs[1].source);
        assert_ne!(refs[0].source, path);
        assert_ne!(
            Asset::decode("drawing", &storage.read_asset(&refs[0].source)?)
                .unwrap()
                .id,
            Asset::decode("drawing", &drawing).unwrap().id
        );
        assert_eq!(storage.reload()?.note(id).unwrap().text(), original);
        Ok(())
    }

    #[test]
    fn exclusive_access_separate_files_and_reload() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let (mut storage, mut book) = open(&dir)?;
        assert!(open(&dir).is_err());
        let first = dir.path().join(path_for(book.current().id()));
        let raw = fs::read_to_string(&first)?;
        assert!(raw.ends_with("---\n# Welcome"));
        book.create()?;
        storage.save(&book)?;
        let second = dir.path().join(path_for(book.current().id()));
        let manifest = fs::read_to_string(dir.path().join(MANIFEST))?;
        fs::write(&first, raw.replace("Welcome", "External"))?;
        book.set_text("## Local 📝".into());
        storage.save(&book)?;
        assert_eq!(fs::read_to_string(dir.path().join(MANIFEST))?, manifest);
        let fresh = storage.reload()?;
        assert_eq!(fresh.notes()[0].title(), "External");
        assert_eq!(fresh.current().title(), "Local 📝");
        assert_eq!(fresh.current().revision(), 2);
        fs::write(second, "# External edit")?;
        book.set_text("# Stale".into());
        assert!(storage.save(&book).is_err());
        drop(storage);
        let (_, fresh) = open(&dir)?;
        assert_eq!(fresh.current().title(), "External edit");
        assert_eq!(fresh.current().id(), book.current().id());
        Ok(())
    }

    #[test]
    fn stale_manifest_and_incompatible_files_fail_closed() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let (mut storage, mut book) = open(&dir)?;
        let manifest = dir.path().join(MANIFEST);
        fs::write(&manifest, "broken")?;
        book.create()?;
        assert!(storage.save(&book).is_err());
        assert!(storage.reload().is_err());
        assert!(!dir.path().join(path_for(book.current().id())).exists());
        drop(storage);
        assert!(open(&dir).is_err());
        assert_eq!(fs::read_to_string(manifest)?, "broken");
        Ok(())
    }

    #[test]
    fn legacy_migration_keeps_original_and_restores_selection() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let legacy = dir.path().join("notebook.json");
        fs::write(&legacy, "broken")?;
        assert!(open(&dir).is_err());
        assert!(!dir.path().join(MANIFEST).exists());
        let original = r#"{"format":1,"active":3,"notes":[{"id":1,"text":"First"},{"id":3,"text":"---\nid: external\n---\nLast"}]}"#;
        fs::write(&legacy, original)?;
        let (_, book) = open(&dir)?;
        assert_eq!(book.notes().len(), 2);
        assert_eq!(book.current().text(), "---\nid: external\n---\nLast");
        let (_, fresh) = open(&dir)?;
        assert_eq!(fresh.current().text(), book.current().text());
        assert_eq!(fresh.current().id(), book.current().id());
        assert_eq!(fs::read_to_string(legacy)?, original);
        Ok(())
    }

    #[test]
    fn sidecars_validate_paths_and_protect_external_edits() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let (mut storage, _) = open(&dir)?;
        assert!(Storage::is_missing(
            &storage.read_asset(SETTINGS).unwrap_err()
        ));
        for path in [
            "../bad.table.json",
            "data/../../bad.table.json",
            "data/NUL.table.json",
            "data/CON:foo.table.json",
            "data/a\\b.table.json",
            "Notes/secret.md",
            "data/a.canvas.json",
        ] {
            assert!(storage.read_asset(path).is_err());
            assert!(storage.write_asset(path, "bad").is_err());
        }
        let path = ".synap/themes/custom.theme.json";
        storage.write_asset(path, "first")?;
        assert_eq!(storage.read_asset(path)?, "first");
        fs::write(dir.path().join(path), "outside")?;
        assert!(storage.write_asset(path, "stale").is_err());
        assert_eq!(storage.read_asset(path)?, "outside");
        storage.write_asset(path, "next")?;
        Ok(())
    }

    #[test]
    fn bundle_moves_markdown_and_references_without_overwrite() -> Result<()> {
        let src = tempfile::tempdir()?;
        let dest = tempfile::tempdir()?;
        let (mut store, mut source) = open(&src)?;
        let (mut destination, mut book) = open(&dest)?;
        let path = "drawings/sketch.drawing.json";
        let drawing = example_drawing();
        source.set_text(format!(
            "# Design\n~~~synap:drawing\n{{\"id\":\"a\",\"source\":\"{path}\"}}\n~~~"
        ));
        store.write_asset(path, &drawing)?;
        store.write_asset(SETTINGS, "do-not-export")?;
        store.save(&source)?;
        let bundle = store.export(&source)?;
        assert!(!bundle.contains("do-not-export"));
        let mut tampered: Bundle = serde_json::from_str(&bundle)?;
        tampered.assets.insert(SETTINGS.into(), "bad".into());
        assert!(
            destination
                .import(&mut book, &serde_json::to_string(&tampered)?)
                .is_err()
        );
        assert_eq!(book.notes().len(), 1);
        assert!(!dest.path().join(path).exists());
        destination.import(&mut book, &bundle)?;
        destination.import(&mut book, &bundle)?;
        assert_eq!(book.notes().len(), 2);
        assert_eq!(book.current().id(), source.current().id());
        assert_eq!(destination.read_asset(path)?, drawing);
        book.set_text("Local edit".into());
        destination.save(&book)?;
        assert!(destination.import(&mut book, &bundle).is_err());
        assert_eq!(destination.reload()?.current().text(), "Local edit");
        Ok(())
    }
}
