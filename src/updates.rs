//! Per-user release discovery. Only an explicit CLI configuration can enable it.
use crate::update_coordination::{self, Manifest};
use anyhow::{ensure, Context, Result};
use rusqlite::{params, Connection, OpenFlags, TransactionBehavior};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const CURRENT: &str = env!("CARGO_PKG_VERSION");
const RELEASE_API: &str = "https://api.github.com/repos/mrhaubrich/salem/releases/latest";
const RELEASES: &str = "https://github.com/mrhaubrich/salem/releases/latest";
const FRESH: i64 = 24 * 60 * 60;
const RETAIN: i64 = 7 * FRESH;
const RETRY: i64 = 15 * 60;
const MAX_RESPONSE: u64 = 256 * 1024;
const SCHEMA: u64 = 11;

#[derive(Clone, Copy, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Policy {
    #[default]
    Disabled,
    Manual,
    Notify,
    Patch,
    Minor,
    All,
}

impl Policy {
    fn automatic(self) -> bool {
        !matches!(self, Self::Disabled | Self::Manual)
    }

    fn eligible(self, change: Change) -> bool {
        match self {
            Self::Disabled | Self::Manual => false,
            Self::Notify | Self::All => true,
            Self::Patch => matches!(change, Change::Patch | Change::Stable),
            Self::Minor => !matches!(change, Change::Major),
        }
    }
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum Change {
    Patch,
    Minor,
    Major,
    Stable,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Action {
    #[default]
    Status,
    Configure,
    Check,
    Stage,
    Staged,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StageRequest {
    path: PathBuf,
    manifest: Manifest,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct HostVersions {
    cli: Option<String>,
    mcp: Option<String>,
    skill: Option<String>,
    schema: Option<u64>,
    provider: Option<String>,
    peers: BTreeMap<String, String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    #[serde(default)]
    action: Action,
    policy: Option<Policy>,
    #[serde(default)]
    host_versions: HostVersions,
    stage: Option<StageRequest>,
}

#[derive(Default)]
struct State {
    policy: Policy,
    latest: Option<String>,
    checked_at: Option<i64>,
    attempted_at: Option<i64>,
}

impl State {
    fn read(db: &Connection) -> Result<Self> {
        let (policy, latest, checked_at, attempted_at): (String, _, _, _) = db.query_row(
            "SELECT policy, latest, checked_at, attempted_at FROM updates WHERE id = 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )?;
        Ok(Self {
            policy: serde_json::from_value(json!(policy))?,
            latest,
            checked_at,
            attempted_at,
        })
    }

    fn usable(&self, now: i64) -> Option<&str> {
        self.latest
            .as_deref()
            .filter(|_| recent(self.checked_at, now, RETAIN))
    }

    fn source(&self, now: i64) -> &'static str {
        if self.policy == Policy::Disabled {
            "disabled"
        } else if recent(self.checked_at, now, FRESH) {
            "cache"
        } else if self.usable(now).is_some() {
            "offline_cache"
        } else if recent(self.attempted_at, now, RETRY) {
            "offline"
        } else {
            "none"
        }
    }
}

fn recent(timestamp: Option<i64>, now: i64, ttl: i64) -> bool {
    timestamp.is_some_and(|then| (0..ttl).contains(&now.saturating_sub(then)))
}

fn fixture() -> bool {
    cfg!(debug_assertions) && std::env::var("SALEM_UPDATE_TEST").as_deref() == Ok("1")
}

fn clock() -> Result<i64> {
    if fixture() {
        if let Ok(value) = std::env::var("SALEM_UPDATE_TEST_NOW") {
            let timestamp: i64 = value.parse()?;
            ensure!(timestamp >= 0, "invalid update fixture timestamp");
            return Ok(timestamp);
        }
    }
    Ok(SystemTime::now()
        .duration_since(UNIX_EPOCH)?
        .as_secs()
        .try_into()?)
}

fn profile() -> Result<PathBuf> {
    #[cfg(windows)]
    let root = PathBuf::from(std::env::var_os("LOCALAPPDATA").context("no local profile")?);
    #[cfg(not(windows))]
    let root = PathBuf::from(std::env::var_os("HOME").context("no home profile")?).join(
        if cfg!(target_os = "macos") {
            "Library/Application Support"
        } else {
            ".local/state"
        },
    );
    ensure!(
        root.is_absolute()
            && !root
                .components()
                .any(|c| c == std::path::Component::ParentDir),
        "an absolute update profile path is required"
    );
    let dir = root.join("salem/updates");
    for parent in dir.ancestors() {
        ensure!(
            !parent.is_symlink()
                && parent
                    .join(".git")
                    .symlink_metadata()
                    .is_err_and(|e| e.kind() == ErrorKind::NotFound)
                && parent
                    .join(".salem")
                    .symlink_metadata()
                    .is_err_and(|e| e.kind() == ErrorKind::NotFound),
            "unsafe update profile location"
        );
    }
    Ok(dir)
}

fn open_profile(create: bool, writable: bool) -> Result<Option<Connection>> {
    let dir = profile()?;
    let path = dir.join("updates.sqlite");
    for suffix in ["", "-journal", "-wal", "-shm"] {
        match fs::symlink_metadata(dir.join(format!("updates.sqlite{suffix}"))) {
            Ok(metadata) => ensure!(metadata.is_file(), "unsafe update profile file"),
            Err(e) if e.kind() == ErrorKind::NotFound => (),
            Err(e) => return Err(e.into()),
        }
    }
    if !create && !path.try_exists()? {
        return Ok(None);
    }
    if create {
        create_directory(&dir)?;
    }
    let mut flags = OpenFlags::SQLITE_OPEN_NOFOLLOW;
    flags |= if writable {
        OpenFlags::SQLITE_OPEN_READ_WRITE
    } else {
        OpenFlags::SQLITE_OPEN_READ_ONLY
    };
    if create {
        flags |= OpenFlags::SQLITE_OPEN_CREATE;
    }
    let db = Connection::open_with_flags(path, flags)?;
    db.busy_timeout(Duration::from_millis(300))?;
    db.execute_batch("PRAGMA trusted_schema=OFF;")?;
    if create {
        initialize(&db)?;
    }
    Ok(Some(db))
}

fn initialize(db: &Connection) -> Result<()> {
    db.execute_batch(
        "BEGIN IMMEDIATE;
         CREATE TABLE IF NOT EXISTS updates (
            id INTEGER PRIMARY KEY CHECK (id = 1), policy TEXT NOT NULL,
            latest TEXT, checked_at INTEGER, attempted_at INTEGER
         );
         INSERT OR IGNORE INTO updates (id, policy) VALUES (1, 'disabled');
         CREATE TABLE IF NOT EXISTS notifications (version TEXT PRIMARY KEY);
         CREATE TABLE IF NOT EXISTS staged_update (
            id INTEGER PRIMARY KEY CHECK (id = 1), manifest TEXT NOT NULL
         );
         COMMIT;",
    )?;
    Ok(())
}

fn create_directory(path: &Path) -> Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(path)?;
    Ok(())
}

fn core_version(value: &str) -> Option<[u64; 3]> {
    let mut parts = value.split('.');
    let mut core = [0; 3];
    for number in &mut core {
        let part = parts.next()?;
        if part.is_empty()
            || part.len() > 1 && part.starts_with('0')
            || !part.bytes().all(|b| b.is_ascii_digit())
        {
            return None;
        }
        *number = part.parse().ok()?;
    }
    parts.next().is_none().then_some(core)
}

fn release_change(latest: &str) -> Option<Change> {
    let latest = core_version(latest)?;
    let current = CURRENT.split('+').next()?;
    let (current, prerelease) = current
        .split_once('-')
        .map_or((current, false), |(core, _)| (core, true));
    let current = core_version(current)?;
    if latest < current {
        return None;
    }
    if latest[0] != current[0] {
        Some(Change::Major)
    } else if latest[1] != current[1] {
        Some(Change::Minor)
    } else if latest[2] != current[2] {
        Some(Change::Patch)
    } else {
        prerelease.then_some(Change::Stable)
    }
}

#[derive(Deserialize)]
struct GitHubRelease {
    tag_name: String,
    draft: bool,
    prerelease: bool,
}

fn parse_release(bytes: &[u8]) -> Result<String> {
    ensure!(
        bytes.len() as u64 <= MAX_RESPONSE,
        "oversized release response"
    );
    let release: GitHubRelease = serde_json::from_slice(bytes)?;
    ensure!(
        !release.draft && !release.prerelease,
        "unpublished or prerelease version"
    );
    let version = release
        .tag_name
        .strip_prefix('v')
        .unwrap_or(&release.tag_name);
    ensure!(
        core_version(version).is_some(),
        "invalid stable release tag"
    );
    Ok(version.to_owned())
}

#[cfg(windows)]
const CURL: &str = r"C:\Windows\System32\curl.exe";
#[cfg(not(windows))]
const CURL: &str = "/usr/bin/curl";

fn fetch(cancel: Option<&std::sync::atomic::AtomicBool>, timeout: Duration) -> Result<String> {
    if fixture() {
        return parse_release(std::env::var("SALEM_UPDATE_TEST_RELEASE")?.as_bytes());
    }
    let mut command = Command::new(CURL);
    command.env_clear().args([
        "-q",
        "--silent",
        "--fail",
        "--proto",
        "=https",
        "--max-redirs",
        "0",
        "--connect-timeout",
        "2",
        "--max-time",
        "3",
        "--max-filesize",
        "262144",
        "--header",
        "Accept: application/vnd.github+json",
        "--user-agent",
        "salem-release-discovery",
        "--",
        RELEASE_API,
    ]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command
            .env("SystemRoot", r"C:\Windows")
            .env("WINDIR", r"C:\Windows")
            .creation_flags(0x08000000);
    }
    let child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let output = collect_release(child, cancel, timeout)?;
    parse_release(&output)
}

fn collect_release(
    mut child: std::process::Child,
    cancel: Option<&std::sync::atomic::AtomicBool>,
    timeout: Duration,
) -> Result<Vec<u8>> {
    use std::sync::atomic::Ordering;
    let stdout = child
        .stdout
        .take()
        .context("missing release response stream")?;
    // Drain concurrently so a full pipe cannot prevent cancellation or timeout.
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let mut output = Vec::new();
        let result = stdout
            .take(MAX_RESPONSE + 1)
            .read_to_end(&mut output)
            .map(|_| output);
        let _ = tx.send(result);
    });
    let start = std::time::Instant::now();
    let mut status = None;
    let mut output = None;
    loop {
        if cancel.is_some_and(|flag| flag.load(Ordering::SeqCst)) || start.elapsed() >= timeout {
            let _ = child.kill();
            let _ = child.wait();
            anyhow::bail!("release check cancelled or timed out");
        }
        if status.is_none() {
            match child.try_wait() {
                Ok(s) => status = s,
                Err(error) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(error.into());
                }
            }
        }
        if output.is_none() {
            match rx.try_recv() {
                Ok(result) => output = Some(result),
                Err(std::sync::mpsc::TryRecvError::Empty) => (),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    anyhow::bail!("release reader failed");
                }
            }
        }
        if status.is_some() && output.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let status = status.context("missing release status")?;
    let output = output.context("missing release response")??;
    ensure!(status.success(), "release check unavailable");
    ensure!(
        output.len() as u64 <= MAX_RESPONSE,
        "release response too large"
    );
    Ok(output)
}

fn refresh(db: &mut Connection, now: i64, automatic: bool) -> Result<(State, &'static str)> {
    refresh_with_cancel(db, now, automatic, None, Duration::from_secs(30))
}

fn refresh_with_cancel(
    db: &mut Connection,
    now: i64,
    automatic: bool,
    cancel: Option<&std::sync::atomic::AtomicBool>,
    timeout: Duration,
) -> Result<(State, &'static str)> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let state = State::read(&tx)?;
    if cancel.is_some()
        && automatic
        && state.policy.automatic()
        && !recent(state.checked_at, now, FRESH)
        && recent(state.attempted_at, now, RETRY)
    {
        anyhow::bail!("release check deferred after recent attempt");
    }
    if state.policy == Policy::Disabled
        || automatic && !state.policy.automatic()
        || recent(state.checked_at, now, FRESH)
        || recent(state.attempted_at, now, RETRY)
    {
        let source = state.source(now);
        return Ok((state, source));
    }
    tx.execute("UPDATE updates SET attempted_at = ? WHERE id = 1", [now])?;
    tx.commit()?;
    // Reserve the lookup before leaving the transaction so concurrent starts share a check.
    let fetched = fetch(cancel, timeout);
    ensure!(
        !cancel.is_some_and(|flag| flag.load(std::sync::atomic::Ordering::SeqCst)),
        "background update check cancelled"
    );
    let fetched = if cancel.is_some() {
        Some(fetched?)
    } else {
        fetched.ok()
    };
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let state = State::read(&tx)?;
    let source = if state.policy == Policy::Disabled {
        "disabled"
    } else if let Some(version) = fetched.filter(|_| state.attempted_at == Some(now)) {
        tx.execute(
            "UPDATE updates SET latest = ?, checked_at = ? WHERE id = 1",
            params![version, now],
        )?;
        "network"
    } else if state.usable(now).is_some() {
        "offline_cache"
    } else {
        "offline"
    };
    let state = State::read(&tx)?;
    tx.commit()?;
    Ok((state, source))
}

fn version_status(version: Option<&str>, local: &str) -> &'static str {
    if version.is_some_and(|v| v.strip_prefix('v').unwrap_or(v) == local) {
        "compatible"
    } else {
        "unknown"
    }
}

fn diagnostics(host: HostVersions) -> Value {
    let mcp_status = match host.mcp.as_deref() {
        Some("2025-03-26" | "2025-06-18" | "2025-11-25") => "compatible",
        Some(_) => "incompatible",
        None => "unknown",
    };
    let schema_status = match host.schema {
        Some(1..=SCHEMA) => "compatible",
        Some(_) => "incompatible",
        None => "unknown",
    };
    let peers = host
        .peers
        .iter()
        .map(|(name, version)| {
            (
                name,
                json!({"status": version_status(Some(version), CURRENT), "version": version}),
            )
        })
        .collect::<BTreeMap<_, _>>();
    json!({
        "cli": {"status":version_status(host.cli.as_deref(), CURRENT),"version":host.cli,"local_version":CURRENT},
        "mcp": {"status":mcp_status,"version":host.mcp,"supported":["2025-03-26","2025-06-18","2025-11-25"]},
        "skill": {"status":version_status(host.skill.as_deref(), CURRENT),"version":host.skill,"local_version":CURRENT},
        "schema": {"status":schema_status,"version":host.schema,"local_version":SCHEMA},
        "provider": {"status":"unknown","version":host.provider,"reason":"requires_capability_probe"},
        "peers": peers
    })
}

fn staged_report(db: Option<&Connection>) -> Result<Value> {
    let Some(db) = db else {
        return Ok(json!({"staged":null,"install_automatic":false}));
    };
    let exists: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='staged_update')",
        [],
        |row| row.get(0),
    )?;
    let manifest: Option<String> = if exists {
        use rusqlite::OptionalExtension;
        db.query_row("SELECT manifest FROM staged_update WHERE id=1", [], |row| {
            row.get(0)
        })
        .optional()?
    } else {
        None
    };
    let Some(manifest) = manifest else {
        return Ok(json!({"staged":null,"install_automatic":false}));
    };
    let manifest: Manifest = serde_json::from_str(&manifest)?;
    let path = update_coordination::verify(&profile()?.join("staged"), &manifest)?;
    Ok(json!({"staged":manifest,"artifact":path,"install_automatic":false}))
}

fn stage_allowed(state: &State, version: &str, now: i64) -> bool {
    state.policy != Policy::Disabled
        && state.usable(now) == Some(version)
        && release_change(version)
            .is_some_and(|change| state.policy == Policy::Manual || state.policy.eligible(change))
}

/// Revalidate the currently staged artifact and discovery policy immediately
/// before a daemon requests an activation permit. This never executes it.
pub(crate) fn verified_stage() -> Result<(PathBuf, Manifest)> {
    let db = open_profile(false, false)?.context("no update profile")?;
    let state = State::read(&db)?;
    ensure!(state.policy != Policy::Disabled, "updates are disabled");
    let manifest: String =
        db.query_row("SELECT manifest FROM staged_update WHERE id=1", [], |row| {
            row.get(0)
        })?;
    let manifest: Manifest = serde_json::from_str(&manifest)?;
    ensure!(
        stage_allowed(&state, &manifest.version, clock()?),
        "staged release is no longer eligible"
    );
    let path = update_coordination::verify(&profile()?.join("staged"), &manifest)?;
    Ok((path, manifest))
}

fn stage_update(request: StageRequest, now: i64) -> Result<Value> {
    let mut db = open_profile(false, true)?.context("configure and check updates first")?;
    initialize(&db)?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let state = State::read(&tx)?;
    ensure!(
        stage_allowed(&state, &request.manifest.version, now),
        "stage only an eligible discovered newer stable release"
    );
    let dir = profile()?.join("staged");
    match fs::symlink_metadata(&dir) {
        Ok(meta) => ensure!(meta.is_dir(), "unsafe staging directory"),
        Err(e) if e.kind() == ErrorKind::NotFound => create_directory(&dir)?,
        Err(e) => return Err(e.into()),
    }
    update_coordination::stage(&dir, &request.path, &request.manifest)?;
    tx.execute(
        "INSERT OR REPLACE INTO staged_update (id, manifest) VALUES (1, ?)",
        [serde_json::to_string(&request.manifest)?],
    )?;
    tx.commit()?;
    staged_report(Some(&db))
}

pub fn run(args: &Value, cli: bool) -> Result<Value> {
    let request: Request = serde_json::from_value(args.clone())?;
    let now = clock()?;
    if matches!(request.action, Action::Stage | Action::Staged) {
        ensure!(cli, "stage and inspect updates through the CLI");
        ensure!(
            request.policy.is_none(),
            "set update policy through configure"
        );
        return if matches!(request.action, Action::Stage) {
            stage_update(
                request
                    .stage
                    .context("provide a local artifact and trusted manifest")?,
                now,
            )
        } else {
            ensure!(request.stage.is_none(), "stage data requires stage action");
            staged_report(open_profile(false, false)?.as_ref())
        };
    }
    ensure!(request.stage.is_none(), "stage data requires stage action");
    let (state, source) = match request.action {
        Action::Configure => {
            ensure!(cli, "configure updates through the CLI");
            let policy = request.policy.context("provide an update policy")?;
            let db = open_profile(true, true)?.context("update profile unavailable")?;
            let policy = serde_json::to_value(policy)?;
            db.execute(
                "UPDATE updates SET policy = ? WHERE id = 1",
                [policy.as_str()],
            )?;
            let state = State::read(&db)?;
            let source = state.source(now);
            (state, source)
        }
        Action::Status | Action::Check => {
            ensure!(
                request.policy.is_none(),
                "set update policy through configure"
            );
            let check = matches!(request.action, Action::Check);
            if let Some(mut db) = open_profile(false, check)? {
                if check {
                    refresh(&mut db, now, false)?
                } else {
                    let state = State::read(&db)?;
                    let source = state.source(now);
                    (state, source)
                }
            } else {
                (State::default(), "disabled")
            }
        }
        Action::Stage | Action::Staged => unreachable!(),
    };
    let latest = state
        .usable(now)
        .filter(|_| state.policy != Policy::Disabled);
    let change = latest.and_then(release_change);
    Ok(json!({
        "policy": state.policy,
        "source": source,
        "current_version": CURRENT,
        "latest_version": latest,
        "checked_at": state.checked_at.filter(|_| latest.is_some()),
        "update_available": change.is_some(),
        "change": change,
        "eligible": change.is_some_and(|change| state.policy.eligible(change)),
        "install_automatic": false,
        "diagnostics": diagnostics(request.host_versions)
    }))
}

pub fn notice() -> Option<String> {
    notice_inner().ok().flatten()
}

fn notice_inner() -> Result<Option<String>> {
    let Some(mut db) = open_profile(false, true)? else {
        return Ok(None);
    };
    if !State::read(&db)?.policy.automatic() {
        return Ok(None);
    }
    let now = clock()?;
    refresh(&mut db, now, true)?;
    take_notice(&mut db, now)
}

fn take_notice(db: &mut Connection, now: i64) -> Result<Option<String>> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let state = State::read(&tx)?;
    if !state.policy.automatic() {
        return Ok(None);
    }
    let Some(version) = state.usable(now) else {
        return Ok(None);
    };
    if !release_change(version).is_some_and(|change| state.policy.eligible(change)) {
        return Ok(None);
    }
    let inserted = tx.execute(
        "INSERT OR IGNORE INTO notifications (version) VALUES (?)",
        [version],
    )?;
    tx.commit()?;
    Ok((inserted == 1).then(|| format!("Salem {version} is available. {RELEASES}")))
}

/// Read only the cached policy result. This never performs discovery or emits notices.
pub(crate) fn cached_status() -> Result<Value> {
    let Some(db) = open_profile(false, false)? else {
        return Ok(json!({"state":"disabled","available":false}));
    };
    let state = State::read(&db)?;
    let latest = state
        .usable(clock()?)
        .filter(|_| state.policy != Policy::Disabled);
    Ok(
        json!({"state":state.source(clock()?), "available":latest.and_then(release_change).is_some(),
        "version":latest, "checked_at":state.checked_at.filter(|_| latest.is_some())}),
    )
}

/// Scheduled discovery respects the existing per-user update policy.
pub(crate) fn background_check(
    stop: &std::sync::atomic::AtomicBool,
    timeout: Duration,
) -> Result<()> {
    if let Some(mut db) = open_profile(false, true)? {
        if State::read(&db)?.policy.automatic() {
            refresh_with_cancel(&mut db, clock()?, true, Some(stop), timeout)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn background_retry_is_deferred_without_network() -> Result<()> {
        let mut db = Connection::open_in_memory()?;
        initialize(&db)?;
        db.execute("UPDATE updates SET policy='notify', attempted_at=1000", [])?;
        let stop = std::sync::atomic::AtomicBool::new(false);
        assert!(
            refresh_with_cancel(&mut db, 1001, true, Some(&stop), Duration::from_secs(1)).is_err()
        );
        assert_eq!(State::read(&db)?.attempted_at, Some(1000));
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn release_reader_cancels_and_times_out_without_waiting_for_child() {
        use std::sync::atomic::AtomicBool;
        let child = || {
            Command::new("/bin/sleep")
                .arg("10")
                .stdout(Stdio::piped())
                .spawn()
                .unwrap()
        };
        let start = std::time::Instant::now();
        assert!(collect_release(
            child(),
            Some(&AtomicBool::new(true)),
            Duration::from_secs(30)
        )
        .is_err());
        assert!(collect_release(child(), None, Duration::from_millis(30)).is_err());
        assert!(start.elapsed() < Duration::from_secs(3));
    }

    #[test]
    #[ignore]
    fn release_wait_child() {
        if let Some(path) = std::env::var_os("SALEM_TEST_RELEASE_CHILD") {
            std::fs::write(path, b"ready").unwrap();
            std::thread::sleep(Duration::from_secs(10));
        }
    }

    #[test]
    fn release_reader_cancels_a_running_child() {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::Arc;
        let marker = std::env::temp_dir().join(format!(
            "salem-release-child-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "updates::tests::release_wait_child", "--ignored"])
            .env("SALEM_TEST_RELEASE_CHILD", &marker)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let signal = stop.clone();
        let ready = marker.clone();
        let worker = std::thread::spawn(move || {
            let deadline = std::time::Instant::now() + Duration::from_secs(5);
            while !ready.exists() && std::time::Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(10));
            }
            let started = ready.exists();
            signal.store(true, Ordering::SeqCst);
            started
        });
        let start = std::time::Instant::now();
        assert!(collect_release(child, Some(&stop), Duration::from_secs(30)).is_err());
        let started = worker.join().unwrap();
        let _ = std::fs::remove_file(marker);
        assert!(started);
        assert!(start.elapsed() < Duration::from_secs(9));
    }

    #[test]
    fn notices_are_deduplicated_by_stable_version() -> Result<()> {
        let mut db = Connection::open_in_memory()?;
        initialize(&db)?;
        let now = 900;
        let major = env!("CARGO_PKG_VERSION_MAJOR").parse::<u64>()?;
        let first = format!("{}.1.0", major + 1);
        let second = format!("{}.2.0", major + 1);
        db.execute(
            "UPDATE updates SET policy='manual', latest=?, checked_at=?",
            params![first, now],
        )?;
        assert_eq!(take_notice(&mut db, now)?, None);
        db.execute("UPDATE updates SET policy='notify'", [])?;
        assert!(take_notice(&mut db, now)?.is_some_and(|note| note.contains(&first)));
        assert_eq!(take_notice(&mut db, now)?, None);
        db.execute("UPDATE updates SET latest=?", [second])?;
        assert!(take_notice(&mut db, now)?.is_some());
        db.execute("UPDATE updates SET latest=?", [first])?;
        assert_eq!(take_notice(&mut db, now)?, None);
        Ok(())
    }
}
