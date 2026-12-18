//! iroh-blobs 0.94 used redb v2. Its successor dropped the v2 reader.
//! Upgrade only that format, before FsStore starts its metadata actor.
//!
//! The upgrade is one-way. The v2 metadata file is replaced in place and no
//! copy is kept, so a peer rolled back to a binary built on iroh-blobs 0.94
//! after this has run finds metadata its redb 2 reader cannot open. Before a
//! fleet rollback across the 2026-12-17 iroh bump, copy each peer's iroh
//! metadata file aside before the new binary first starts, or plan to resync
//! that peer's blobs from its siblings.
use std::{fs, path::Path};

use anyhow::{ensure, Context, Result};

pub(super) fn metadata(path: &Path) -> Result<()> {
    // Leave creation, ordinary recovery and all other errors to FsStore.
    if !matches!(
        redb::ReadOnlyDatabase::open(path),
        Err(redb::DatabaseError::UpgradeRequired(2))
    ) {
        return Ok(());
    }

    let mut source = fs::File::open(path)?;
    source.try_lock().context("iroh metadata is busy")?;
    let parent = path.parent().context("missing iroh store directory")?;
    let mut staged = tempfile::NamedTempFile::new_in(parent)?;
    std::io::copy(&mut source, &mut staged)?;
    {
        let mut legacy = redb2::Database::open(staged.path())?;
        ensure!(legacy.upgrade()?, "expected v2 iroh metadata");
    }
    // Validate the copy under the actual reader before replacing the old
    // file. No blob data, identity, or sibling store is moved.
    drop(redb::Database::open(staged.path())?);
    staged.as_file().sync_all()?;
    staged.persist(path)?;
    #[cfg(unix)]
    fs::File::open(parent)?.sync_all()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upgrade_preserves_rows_and_reopening_is_a_noop() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("blobs.db");
        metadata(&path)?;
        assert!(!path.exists());
        {
            let db = redb2::Database::create(&path)?;
            let tx = db.begin_write()?;
            tx.open_table(redb2::TableDefinition::<&str, &[u8]>::new("tags-0"))?
                .insert("tag", b"payload".as_slice())?;
            tx.commit()?;
        }
        metadata(&path)?;
        let bytes = fs::read(&path)?;
        metadata(&path)?;
        assert_eq!(fs::read(&path)?, bytes);
        use redb::ReadableDatabase;
        let db = redb::ReadOnlyDatabase::open(&path)?;
        let tx = db.begin_read()?;
        let table = tx.open_table(redb::TableDefinition::<&str, &[u8]>::new("tags-0"))?;
        assert_eq!(table.get("tag")?.unwrap().value(), b"payload");
        Ok(())
    }

    #[test]
    fn a_failed_upgrade_keeps_the_original_file() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("blobs.db");
        {
            let db = redb2::Database::create(&path)?;
            let tx = db.begin_write()?;
            tx.persistent_savepoint()?;
            tx.commit()?;
        }
        let original = fs::read(&path)?;
        assert!(metadata(&path).is_err());
        assert_eq!(fs::read(&path)?, original);
        Ok(())
    }
}
