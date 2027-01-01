//! Cross-process admission lock for a workspace during an update handoff.
//! Locks are released by the OS if the holder exits unexpectedly.
use anyhow::{ensure, Context, Result};
use std::fs::{File, OpenOptions};
use std::path::{Path, PathBuf};

fn open(root: &Path) -> Result<File> {
    let meta = root.symlink_metadata()?;
    ensure!(meta.is_dir(), "unsafe workspace directory");
    let path = root.join("update.lock");
    if let Ok(meta) = path.symlink_metadata() {
        ensure!(meta.is_file(), "unsafe workspace update lock");
    }
    let mut options = OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600).custom_flags(libc::O_NOFOLLOW);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(0x0020_0000);
    }
    let file = options.open(path)?;
    ensure!(file.metadata()?.is_file(), "unsafe opened update lock");
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(
            file.metadata()?.file_attributes() & 0x400 == 0,
            "unsafe update lock"
        );
    }
    Ok(file)
}

pub fn shared(root: &Path) -> Result<File> {
    let file = open(root)?;
    fs2::FileExt::try_lock_shared(&file).context("workspace is preparing an update")?;
    match root.join(MARKER).symlink_metadata() {
        Ok(_) => anyhow::bail!("workspace has a pending update handoff"),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
        Err(e) => return Err(e.into()),
    }
    Ok(file)
}

/// Create the workspace directory without following a linked directory.
pub fn ensure_shared() -> Result<File> {
    let root = current_root()?.join(".salem");
    match std::fs::create_dir(&root) {
        Ok(()) => (),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
        Err(e) => return Err(e.into()),
    }
    shared(&root)
}

/// Preserve the caller's path spelling for trust profiles and workspace selectors.
pub fn resolve_root(cwd: &Path) -> PathBuf {
    cwd.ancestors()
        .find(|p| {
            p.join(".salem").symlink_metadata().is_ok()
                || [".git", ".hg", ".svn"]
                    .iter()
                    .any(|m| p.join(m).symlink_metadata().is_ok())
        })
        .unwrap_or(cwd)
        .to_owned()
}

/// Resolve the canonical workspace boundary for cross-process locks.
pub fn current_root() -> Result<PathBuf> {
    Ok(resolve_root(&std::env::current_dir()?).canonicalize()?)
}

pub fn exclusive() -> Result<File> {
    let root = current_root()?.join(".salem");
    if !root.try_exists()? {
        match std::fs::create_dir(&root) {
            Ok(()) => (),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
            Err(e) => return Err(e.into()),
        }
    }
    let file = open(&root)?;
    fs2::FileExt::try_lock_exclusive(&file).context("workspace has active operations")?;
    ensure!(
        !root.join(MARKER).try_exists()?,
        "workspace already has a pending update handoff"
    );
    Ok(file)
}

const MARKER: &str = "update-prepared.json";

#[derive(serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct Handoff {
    receipt: String,
    transition: String,
    version: String,
    previous: String,
}

fn marker(root: &Path) -> Result<PathBuf> {
    ensure!(
        root.is_absolute() && root.symlink_metadata()?.is_dir(),
        "unsafe workspace root"
    );
    let dir = root.join(".salem");
    ensure!(
        dir.symlink_metadata()?.is_dir(),
        "unsafe workspace directory"
    );
    Ok(dir.join(MARKER))
}

fn read_handoff(root: &Path) -> Result<Handoff> {
    let path = marker(root)?;
    ensure!(path.symlink_metadata()?.is_file(), "unsafe update handoff");
    let bytes = std::fs::read(path)?;
    ensure!(bytes.len() <= 4096, "invalid update handoff");
    Ok(crate::strict::parse(&bytes).and_then(serde_json::from_value)?)
}

/// Called with the exclusive workspace lease held after checking reservations.
pub fn record(root: &Path, transition: &str, version: &str) -> Result<String> {
    validate_target(transition, version)?;
    let path = marker(root)?;
    let mut random = [0u8; 32];
    getrandom::getrandom(&mut random).map_err(|_| anyhow::anyhow!("randomness unavailable"))?;
    let receipt = blake3::hash(&random).to_hex().to_string();
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600).custom_flags(libc::O_NOFOLLOW);
    }
    // Publish only a complete, synced receipt. An interrupted write may leave
    // a temporary file, which never blocks writers or authorizes a handoff.
    let temp = path.with_file_name(format!(".update-prepared-{receipt}.tmp"));
    let mut file = options.open(&temp)?;
    use std::io::Write;
    let result = (|| -> Result<()> {
        file.write_all(&serde_json::to_vec(&Handoff {
            receipt: receipt.clone(),
            transition: transition.into(),
            version: version.into(),
            previous: env!("CARGO_PKG_VERSION").into(),
        })?)?;
        file.sync_all()?;
        std::fs::hard_link(&temp, &path)?;
        #[cfg(unix)]
        if let Err(error) = File::open(path.parent().context("missing workspace directory")?)
            .and_then(|dir| dir.sync_all())
        {
            // If publication cannot be made durable, remove the marker when
            // possible. Otherwise return the receipt so it can be recovered.
            if std::fs::remove_file(&path).is_ok() {
                return Err(error.into());
            }
            eprintln!("Warning: update handoff directory sync failed; retain the receipt");
        }
        Ok(())
    })();
    drop(file);
    let _ = std::fs::remove_file(temp);
    result?;
    Ok(receipt)
}

fn validate_target(transition: &str, version: &str) -> Result<()> {
    ensure!(
        matches!(transition, "activate" | "rollback"),
        "invalid transition"
    );
    let parts: Vec<_> = version.split('.').collect();
    ensure!(
        parts.len() == 3
            && parts
                .iter()
                .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit())),
        "expected stable version"
    );
    Ok(())
}

pub fn check(root: &Path, receipt: &str, transition: &str, version: &str) -> Result<()> {
    validate_target(transition, version)?;
    let handoff = read_handoff(root)?;
    ensure!(
        handoff.receipt == receipt
            && ((handoff.transition == transition && handoff.version == version)
                || (handoff.transition == "activate"
                    && transition == "rollback"
                    && handoff.previous == version)),
        "update handoff does not match"
    );
    Ok(())
}

/// Caller must have verified the installed executable or explicitly cancelled.
/// The exclusive lock prevents a writer entering during receipt removal.
pub fn finish(root: &Path, receipt: &str, transition: &str, version: &str) -> Result<()> {
    let file = open(&root.join(".salem"))?;
    fs2::FileExt::try_lock_exclusive(&file).context("workspace has active operations")?;
    check(root, receipt, transition, version)?;
    std::fs::remove_file(marker(root)?)?;
    Ok(())
}

/// Cancel an abandoned handoff after the operator has stopped the installer.
pub fn cancel(root: &Path, receipt: &str) -> Result<()> {
    let file = open(&root.join(".salem"))?;
    fs2::FileExt::try_lock_exclusive(&file).context("workspace has active operations")?;
    ensure!(
        read_handoff(root)?.receipt == receipt,
        "update receipt does not match"
    );
    std::fs::remove_file(marker(root)?)?;
    Ok(())
}
