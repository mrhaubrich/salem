use crate::model::State;
use anyhow::{ensure, Result};
use rusqlite::{Connection, OpenFlags};
use std::path::Path;

pub fn load(path: &Path) -> Result<(String, State)> {
    ensure!(path.symlink_metadata()?.is_file(), "unsafe cache");
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let (bytes, hash, key): (Vec<u8>, String, String) = db.query_row(
        "SELECT data,digest,fingerprint FROM snapshot WHERE id=1",
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    ensure!(
        blake3::hash(&bytes).to_hex().as_str() == hash,
        "corrupt snapshot"
    );
    Ok((key, serde_json::from_slice(&bytes)?))
}

pub fn save(path: &Path, key: &str, state: &State) -> Result<()> {
    let parent = path.parent().unwrap();
    if !parent.try_exists()? {
        std::fs::create_dir(parent)?;
    }
    ensure!(
        parent.symlink_metadata()?.is_dir(),
        "unsafe cache directory"
    );
    if let Ok(meta) = path.symlink_metadata() {
        ensure!(meta.is_file(), "unsafe cache");
    }
    let ignore = parent.join(".gitignore");
    if !ignore.try_exists()? {
        use std::io::Write;
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(ignore)?
            .write_all(b"*\n")?;
    }
    let bytes = serde_json::to_vec(state)?;
    let db = Connection::open(path)?;
    db.execute_batch("CREATE TABLE IF NOT EXISTS snapshot(id INTEGER PRIMARY KEY,fingerprint TEXT,data BLOB,digest TEXT)")?;
    db.execute(
        "INSERT OR REPLACE INTO snapshot VALUES(1,?1,?2,?3)",
        rusqlite::params![key, bytes, blake3::hash(&bytes).to_hex().to_string()],
    )?;
    Ok(())
}
