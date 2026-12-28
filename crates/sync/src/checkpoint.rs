//! Durable workspace-scoped Yrs snapshots. The desktop caller owns an exclusive
//! session lock. Browser callers must use a distinct location per workspace.

pub use platform::{load, store};

#[cfg(not(target_family = "wasm"))]
mod platform {
    use anyhow::{Result, ensure};
    use rusqlite::{Connection, OpenFlags, OptionalExtension};
    use std::{fs, io::ErrorKind, path::Path};

    /// Check directories one component at a time, before creating anything.
    /// SQLite can also touch the journal or WAL during crash recovery.
    fn exists(path: &Path, directory: bool) -> Result<bool> {
        let metadata = match fs::symlink_metadata(path) {
            Ok(m) => m,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(e.into()),
        };
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            ensure!(
                metadata.file_attributes() & 0x400 == 0,
                "Linked checkpoint path"
            );
        }
        ensure!(
            if directory {
                metadata.is_dir()
            } else {
                metadata.is_file()
            },
            "Invalid checkpoint path"
        );
        Ok(true)
    }

    fn open(location: &str, create: bool) -> Result<Option<Connection>> {
        let mut dir = Path::new(location).to_owned();
        ensure!(dir.is_absolute(), "Expected an absolute workspace path");
        for ancestor in dir.ancestors() {
            ensure!(exists(ancestor, true)?, "Missing workspace");
        }
        for name in [".synap", "sync"] {
            dir.push(name);
            if !exists(&dir, true)? {
                if !create {
                    return Ok(None);
                }
                fs::create_dir(&dir)?;
            }
        }
        let path = dir.join("state.db");
        if !exists(&path, false)? && !create {
            return Ok(None);
        }
        for name in ["state.db-journal", "state.db-wal", "state.db-shm"] {
            exists(&dir.join(name), false)?;
        }
        let mut flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW;
        if create {
            flags |= OpenFlags::SQLITE_OPEN_CREATE;
        }
        let db = Connection::open_with_flags(path, flags)?;
        db.execute_batch("PRAGMA trusted_schema = OFF; PRAGMA synchronous = FULL;")?;
        Ok(Some(db))
    }

    pub fn load(location: &str) -> Result<Option<Vec<u8>>> {
        let Some(db) = open(location, false)? else {
            return Ok(None);
        };
        Ok(db
            .query_row("SELECT snapshot FROM replica_v1 WHERE id = 1", [], |row| {
                row.get(0)
            })
            .optional()?)
    }

    pub fn store(location: &str, data: &[u8]) -> Result<()> {
        let mut db = open(location, true)?.expect("create opens a database");
        let txn = db.transaction()?;
        txn.execute_batch(
            "CREATE TABLE IF NOT EXISTS replica_v1 (
            id INTEGER PRIMARY KEY CHECK (id = 1), snapshot BLOB NOT NULL
        ) STRICT;",
        )?;
        txn.execute(
            "INSERT INTO replica_v1 (id, snapshot) VALUES (1, ?1)
             ON CONFLICT(id) DO UPDATE SET snapshot = excluded.snapshot",
            [data],
        )?;
        txn.commit()?;
        Ok(())
    }
}

#[cfg(target_family = "wasm")]
mod platform {
    use anyhow::{Context, Result, anyhow};
    use base64::{Engine, engine::general_purpose::STANDARD};

    fn storage() -> Result<web_sys::Storage> {
        web_sys::window()
            .context("Missing browser window")?
            .local_storage()
            .map_err(|_| anyhow!("Browser blocked local storage"))?
            .context("Browser storage unavailable")
    }

    fn key(location: &str) -> String {
        format!("synapbuddy.sync.v1/{location}")
    }

    pub fn load(location: &str) -> Result<Option<Vec<u8>>> {
        let raw = storage()?
            .get_item(&key(location))
            .map_err(|_| anyhow!("Cannot access checkpoint"))?;
        Ok(raw.map(|s| STANDARD.decode(s)).transpose()?)
    }

    pub fn store(location: &str, data: &[u8]) -> Result<()> {
        storage()?
            .set_item(&key(location), &STANDARD.encode(data))
            .map_err(|_| anyhow!("Browser storage full or blocked"))
    }
}

#[cfg(all(test, not(target_family = "wasm")))]
mod tests {
    use super::*;
    use anyhow::Result;
    use tempfile::tempdir;

    #[test]
    fn checkpoints_survive_reopen_and_are_scoped_by_workspace() -> Result<()> {
        let a = tempdir()?;
        let b = tempdir()?;
        let location = a.path().display().to_string();
        assert_eq!(load(&location)?, None);
        assert!(!a.path().join(".synap").exists());
        store(&location, &[1, 0, 0xff])?;
        assert_eq!(load(&location)?, Some(vec![1, 0, 0xff]));
        assert_eq!(load(&b.path().display().to_string())?, None);
        store(&location, &[2])?;
        assert_eq!(load(&location)?, Some(vec![2]));
        Ok(())
    }

    #[test]
    fn unexpected_journal_directory_blocks_writes() -> Result<()> {
        let a = tempdir()?;
        let location = a.path().display().to_string();
        store(&location, &[1])?;
        std::fs::create_dir(a.path().join(".synap/sync/state.db-journal"))?;
        assert!(store(&location, &[2]).is_err());
        assert!(load(&location).is_err());
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn linked_state_directory_is_rejected() -> Result<()> {
        let a = tempdir()?;
        let b = tempdir()?;
        std::os::unix::fs::symlink(b.path(), a.path().join(".synap"))?;
        let location = a.path().canonicalize()?.display().to_string();
        assert!(store(&location, &[2]).is_err());
        assert!(load(&location).is_err());
        assert!(!b.path().join("sync").exists());
        Ok(())
    }
}
