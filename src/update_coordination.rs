//! Local staging and admission coordination. No staged bytes are executed here.
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

const MAX_ARTIFACT: u64 = 256 * 1024 * 1024;
const DAEMON_PROTOCOL: u64 = 1;
const SCHEMA: u64 = 11;

/// Declarations must come from the operator's trusted release metadata. They
/// are checked for consistency here; this does not inspect executable code.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub version: String,
    pub blake3: String,
    pub cli: String,
    pub skill: String,
    pub mcp: String,
    pub schema: u64,
    pub daemon: u64,
}

impl Manifest {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.blake3.len() == 64
                && self
                    .blake3
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
            "expected a lowercase BLAKE3 digest"
        );
        ensure!(
            self.cli == self.version && self.skill == self.version,
            "inconsistent CLI and skill versions"
        );
        ensure!(
            matches!(
                self.mcp.as_str(),
                "2025-03-26" | "2025-06-18" | "2025-11-25"
            ),
            "unsupported MCP protocol"
        );
        ensure!((1..=SCHEMA).contains(&self.schema), "unsupported schema");
        ensure!(
            self.daemon == DAEMON_PROTOCOL,
            "unsupported daemon protocol"
        );
        Ok(())
    }
}

fn regular(path: &Path) -> Result<()> {
    ensure!(
        path.is_absolute() && !path.components().any(|c| c == Component::ParentDir),
        "absolute canonical artifact path required"
    );
    for parent in path.ancestors().skip(1) {
        ensure!(
            parent.symlink_metadata()?.is_dir(),
            "unsafe artifact directory"
        );
    }
    ensure!(
        path.symlink_metadata()?.is_file(),
        "artifact must be a regular file"
    );
    Ok(())
}

pub(crate) fn copy_hash(source: &Path, mut output: Option<&mut File>) -> Result<String> {
    regular(source)?;
    let mut file = File::open(source)?;
    ensure!(
        file.metadata()?.is_file(),
        "artifact must be a regular file"
    );
    let mut hash = blake3::Hasher::new();
    let mut bytes = 0u64;
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        bytes += n as u64;
        ensure!(bytes <= MAX_ARTIFACT, "artifact exceeds size limit");
        hash.update(&buf[..n]);
        if let Some(out) = output.as_mut() {
            out.write_all(&buf[..n])?;
        }
    }
    ensure!(bytes > 0, "empty artifact");
    Ok(hash.finalize().to_hex().to_string())
}

fn artifact_path(dir: &Path, manifest: &Manifest) -> PathBuf {
    dir.join(format!("{}.artifact", manifest.blake3))
}

pub fn verify(dir: &Path, manifest: &Manifest) -> Result<PathBuf> {
    manifest.validate()?;
    let path = artifact_path(dir, manifest);
    ensure!(
        copy_hash(&path, None)? == manifest.blake3,
        "staged artifact checksum mismatch"
    );
    Ok(path)
}

/// Copy a caller-authorized local file. Existing content is never replaced.
/// The caller must persist the manifest only after this function succeeds.
pub fn stage(dir: &Path, source: &Path, manifest: &Manifest) -> Result<PathBuf> {
    manifest.validate()?;
    ensure!(
        dir.is_absolute() && dir.symlink_metadata()?.is_dir(),
        "unsafe staging directory"
    );
    let mut random = [0u8; 16];
    getrandom::getrandom(&mut random).map_err(|_| anyhow::anyhow!("randomness unavailable"))?;
    let temp = dir.join(format!(".stage-{}", blake3::hash(&random).to_hex()));
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut out = options.open(&temp)?;
    let result = (|| -> Result<PathBuf> {
        ensure!(
            copy_hash(source, Some(&mut out))? == manifest.blake3,
            "artifact checksum mismatch"
        );
        out.sync_all()?;
        drop(out);
        let destination = artifact_path(dir, manifest);
        match fs::hard_link(&temp, &destination) {
            Ok(()) => (),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                verify(dir, manifest)?;
            }
            Err(e) => return Err(e.into()),
        }
        verify(dir, manifest)
    })();
    let _ = fs::remove_file(temp);
    result
}

#[derive(Default)]
struct Admission {
    draining: bool,
    active: usize,
}

/// Share one instance with every daemon operation admission path. The same
/// mutex protects admission and drain, so an idle observation cannot race a
/// newly admitted operation. Keep the gate closed until restart or cancellation.
#[derive(Default)]
pub struct Gate(Mutex<Admission>);

pub struct Operation<'a>(&'a Gate);

#[derive(Clone, Copy, Debug)]
pub enum Transition {
    Activate,
    Rollback,
}

/// Holds the admission lock while the caller hands off to the installer.
/// The gate stays drained after this permit is dropped.
pub struct Permit<'a> {
    _state: MutexGuard<'a, Admission>,
    pub transition: Transition,
}
impl Drop for Operation<'_> {
    fn drop(&mut self) {
        let mut state = self.0 .0.lock().unwrap_or_else(|e| e.into_inner());
        state.active -= 1;
    }
}

impl Gate {
    pub fn enter(&self) -> Result<Operation<'_>> {
        let mut state = self.0.lock().unwrap_or_else(|e| e.into_inner());
        ensure!(!state.draining, "daemon is draining for update");
        state.active = state
            .active
            .checked_add(1)
            .context("operation count overflow")?;
        Ok(Operation(self))
    }

    /// Claim an idle gate without disturbing a previously prepared transition.
    /// A failed claim leaves the current admission state unchanged.
    pub fn try_drain_idle(&self) -> bool {
        let mut state = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if state.draining || state.active != 0 {
            return false;
        }
        state.draining = true;
        true
    }

    pub fn active(&self) -> usize {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).active
    }

    pub fn ready(&self) -> bool {
        let state = self.0.lock().unwrap_or_else(|e| e.into_inner());
        state.draining && state.active == 0
    }

    /// Obtain an exclusive handoff permit only after all admitted work exits.
    /// The caller must independently verify the installer and its rollback
    /// receipt, stop the daemon gracefully, and run the installer writer check.
    pub fn permit(&self, transition: Transition) -> Result<Permit<'_>> {
        let state = self.0.lock().unwrap_or_else(|e| e.into_inner());
        ensure!(
            state.draining && state.active == 0,
            "daemon must drain before transition"
        );
        Ok(Permit {
            _state: state,
            transition,
        })
    }

    /// Caller must cancel activation before reopening admission.
    pub fn cancel(&self) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).draining = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn drain_blocks_new_work_and_waits_for_existing_work() -> Result<()> {
        let gate = Gate::default();
        let operation = gate.enter()?;
        assert!(!gate.try_drain_idle());
        assert!(!gate.ready());
        assert!(gate.permit(Transition::Activate).is_err());
        drop(operation);
        assert!(gate.try_drain_idle());
        assert!(gate.enter().is_err());
        assert!(gate.ready());
        assert!(!gate.try_drain_idle());
        drop(gate.permit(Transition::Rollback)?);
        gate.cancel();
        assert!(!gate.ready());
        assert!(gate.enter().is_ok());
        Ok(())
    }

    #[test]
    fn idle_claim_preserves_existing_state() -> Result<()> {
        let gate = Gate::default();
        let operation = gate.enter()?;
        assert!(!gate.try_drain_idle());
        assert!(gate.enter().is_ok());
        drop(operation);
        assert!(gate.try_drain_idle());
        assert!(!gate.try_drain_idle());
        assert!(gate.ready());
        Ok(())
    }
}
