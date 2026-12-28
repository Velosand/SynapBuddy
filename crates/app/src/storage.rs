use anyhow::{Result, ensure};
use synapbuddy_core::Notebook;

const WELCOME: &str = "Welcome to SynapBuddy\n\nThis notebook lives on this device. You can start writing here or create a new note.\n\nThe first line becomes the note title. Your changes save automatically.";

/// Tracks the last snapshot so stale sessions refuse to overwrite newer edits.
pub struct Storage {
    backend: platform::Backend,
    previous: Option<String>,
}

impl Storage {
    pub fn open() -> Result<(Self, Notebook)> {
        Self::load(platform::Backend::open()?)
    }

    fn load(backend: platform::Backend) -> Result<(Self, Notebook)> {
        let previous = backend.read()?;
        let notebook = match &previous {
            Some(data) => Notebook::decode(data)?,
            None => Notebook::new(WELCOME.into()),
        };
        Ok((Self { backend, previous }, notebook))
    }

    pub fn save(&mut self, book: &Notebook) -> Result<()> {
        let next = book.encode()?;
        ensure!(
            self.backend.read()? == self.previous,
            "Notebook changed elsewhere. Copy your edits before reopening."
        );
        self.backend.write(&next)?;
        self.previous = Some(next);
        Ok(())
    }
}

#[cfg(not(target_family = "wasm"))]
mod platform {
    use anyhow::{Context, Result};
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
            let lock = File::options()
                .create(true)
                .truncate(false)
                .read(true)
                .write(true)
                .open(dir.join("notebook.lock"))?;
            lock.try_lock()
                .context("Cannot lock notebook. Close other instances first.")?;
            Ok(Self { dir, _lock: lock })
        }

        pub fn read(&self) -> Result<Option<String>> {
            match fs::read_to_string(self.dir.join("notebook.json")) {
                Ok(data) => Ok(Some(data)),
                Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
                Err(error) => Err(error.into()),
            }
        }

        pub fn write(&self, data: &str) -> Result<()> {
            let mut temp = NamedTempFile::new_in(&self.dir)?;
            temp.write_all(data.as_bytes())?;
            temp.as_file().sync_all()?;
            temp.persist(self.dir.join("notebook.json"))?;
            Ok(())
        }
    }
}

#[cfg(target_family = "wasm")]
mod platform {
    use anyhow::{Context, Result, anyhow};

    const KEY: &str = "synapbuddy.notebook";
    pub struct Backend(web_sys::Storage);

    impl Backend {
        pub fn open() -> Result<Self> {
            let storage = web_sys::window()
                .context("Missing browser window")?
                .local_storage()
                .map_err(|_| anyhow!("Browser blocked local storage"))?
                .context("Local storage unavailable")?;
            Ok(Self(storage))
        }

        pub fn read(&self) -> Result<Option<String>> {
            self.0
                .get_item(KEY)
                .map_err(|_| anyhow!("Cannot access browser storage"))
        }

        pub fn write(&self, data: &str) -> Result<()> {
            self.0
                .set_item(KEY, data)
                .map_err(|_| anyhow!("Browser storage full or blocked"))
        }
    }
}

#[cfg(all(test, not(target_family = "wasm")))]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn exclusive_access_and_reopen() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let open = || Storage::load(platform::Backend::at(dir.path().into())?);
        let (mut store, mut book) = open()?;
        assert!(open().is_err());
        book.create()?;
        store.save(&book)?;
        book.set_text("Local 📝".into());
        store.save(&book)?;
        drop(store);
        assert_eq!(open()?.1.current().text(), "Local 📝");
        Ok(())
    }

    #[test]
    fn invalid_or_externally_changed_data_is_preserved() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let open = || Storage::load(platform::Backend::at(dir.path().into())?);
        let (mut store, book) = open()?;
        let path = dir.path().join("notebook.json");
        fs::write(&path, "broken")?;
        assert!(store.save(&book).is_err());
        drop(store);
        assert!(open().is_err());
        assert_eq!(fs::read_to_string(path)?, "broken");
        Ok(())
    }
}
