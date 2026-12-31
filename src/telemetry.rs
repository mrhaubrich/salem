//! Global opt-in. Nothing here reads a plan or accepts a project-supplied destination.
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    env,
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
mod efficiency;
mod execution;
pub(crate) use execution::observe;
mod provider;
mod schema;
use provider::{PostHog, Provider};
pub(crate) use schema::valid_measurements;
const LIMIT: usize = 128;
const BATCH: usize = 32;
const INTERVAL: u64 = 900;
const RETENTION: u64 = 7 * 86400;
const BYTES: u64 = 256 * 1024;

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
fn uuid() -> Result<String> {
    let mut bytes = [0u8; 16];
    getrandom::getrandom(&mut bytes)
        .ok()
        .context("randomness unavailable")?;
    bytes[6] = (bytes[6] & 15) | 64;
    bytes[8] = (bytes[8] & 63) | 128;
    let x = u128::from_be_bytes(bytes);
    Ok(format!(
        "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
        x >> 96,
        (x >> 80) as u16,
        (x >> 64) as u16,
        (x >> 48) as u16,
        x & 0xffffffffffff
    ))
}
fn valid_id(id: &str) -> bool {
    id.len() == 36
        && id.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            14 => b == b'4',
            19 => b"89ab".contains(&b),
            _ => b.is_ascii_hexdigit() && !b.is_ascii_uppercase(),
        })
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct State {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    execution: Option<efficiency::History>,
    version: u8,
    enabled: bool,
    id: String,
    queue: Vec<schema::Bucket>,
    frozen: usize,
    attempts: u8,
    next: u64,
}
impl State {
    fn enable() -> Result<Self> {
        Ok(Self {
            execution: None,
            version: 1,
            enabled: true,
            id: uuid()?,
            queue: vec![],
            frozen: 0,
            attempts: 0,
            next: 0,
        })
    }
    fn validate(&self) -> Result<()> {
        let mut ids = std::collections::HashSet::new();
        ensure!(
            self.version == 1
                && self
                    .execution
                    .as_ref()
                    .is_none_or(efficiency::History::valid)
                && (self.execution.is_some() || self.queue.iter().all(|b| !b.execution()))
                && self.enabled
                && valid_id(&self.id)
                && self.queue.len() <= LIMIT
                && self.frozen <= BATCH.min(self.queue.len())
                && self.attempts <= 5
                && (self.attempts == 0) == (self.frozen == 0)
                && self
                    .queue
                    .iter()
                    .all(|b| b.valid() && ids.insert(&b.uuid) && b.uuid != self.id),
            "invalid telemetry data"
        );
        Ok(())
    }
    fn discard_batch(&mut self) {
        self.queue.drain(..self.frozen);
        self.attempts = 0;
        self.frozen = 0;
    }
    fn prune(&mut self, t: u64) {
        if let Some(h) = &mut self.execution {
            h.prune(t);
        }
        let keep = |b: &schema::Bucket| {
            t.saturating_sub(b.created) < RETENTION && b.created <= t.saturating_add(60)
        };
        if !self.queue[..self.frozen].iter().all(keep) || (self.attempts == 5 && t >= self.next) {
            self.discard_batch();
        }
        self.queue.retain(keep);
    }
    fn due(&self, t: u64) -> bool {
        self.next <= t
            && (self.frozen > 0
                || self.queue.len() >= BATCH
                || self
                    .queue
                    .first()
                    .is_some_and(|b| t.saturating_sub(b.created) >= INTERVAL))
    }
    fn payloads(&self, count: usize) -> Vec<Value> {
        self.queue
            .iter()
            .take(count)
            .map(|b| b.payload(&self.id))
            .collect()
    }
}

fn isolated_test() -> bool {
    cfg!(debug_assertions) && env::var("SALEM_TELEMETRY_TEST").as_deref() == Ok("1")
}
fn ci() -> bool {
    [
        "CI",
        "GITHUB_ACTIONS",
        "GITLAB_CI",
        "JENKINS_URL",
        "BUILDKITE",
        "TF_BUILD",
        "CIRCLECI",
    ]
    .iter()
    .any(|s| env::var_os(s).is_some())
}

struct Store(PathBuf);
impl Store {
    fn global(production: bool) -> Result<Self> {
        #[cfg(windows)]
        let root = PathBuf::from(env::var_os("LOCALAPPDATA").context("no local config")?);
        #[cfg(not(windows))]
        let root = PathBuf::from(env::var_os("HOME").context("no home")?).join(
            if cfg!(target_os = "macos") {
                "Library/Application Support"
            } else {
                ".config"
            },
        );
        ensure!(root.is_absolute(), "absolute home required");
        let dir = root.join("salem").join(if production {
            "telemetry"
        } else {
            "telemetry-dev"
        });
        for path in dir.ancestors() {
            ensure!(
                !path.is_symlink() && !path.join(".git").exists() && !path.join(".salem").is_dir(),
                "unsafe telemetry location"
            );
        }
        Ok(Self(dir))
    }
    fn file(&self) -> PathBuf {
        self.0.join("state.json")
    }
    fn lock(&self, wait: bool) -> Result<File> {
        let p = self.0.join("lock");
        ensure!(
            !p.is_symlink() && (!p.exists() || p.is_file()),
            "invalid lock"
        );
        let f = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(p)?;
        if wait {
            fs2::FileExt::lock_exclusive(&f)?
        } else {
            let start = std::time::Instant::now();
            while let Err(e) = fs2::FileExt::try_lock_exclusive(&f) {
                if start.elapsed() >= Duration::from_millis(20) {
                    return Err(e.into());
                }
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        Ok(f)
    }
    fn load(&self) -> Result<State> {
        let p = self.file();
        ensure!(p.symlink_metadata()?.is_file(), "unsafe state");
        let mut bytes = vec![];
        File::open(p)?.take(BYTES + 1).read_to_end(&mut bytes)?;
        ensure!(bytes.len() <= BYTES as usize, "oversized queue");
        let state: State = serde_json::from_value(crate::strict::parse(&bytes)?)?;
        state.validate()?;
        Ok(state)
    }
    fn save(&self, s: &State) -> Result<()> {
        s.validate()?;
        let bytes = serde_json::to_vec(s)?;
        ensure!(bytes.len() <= BYTES as usize, "oversized queue");
        let tmp = self.0.join("pending");
        remove(&tmp)?;
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut file = opts.open(&tmp)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(tmp, self.file())?;
        #[cfg(unix)]
        File::open(&self.0)?.sync_all()?;
        Ok(())
    }
    fn disable(&self) -> Result<()> {
        if !self.0.try_exists()? {
            return Ok(());
        }
        let _lock = self.lock(true)?;
        remove(&self.file())?;
        remove(&self.0.join("pending"))?;
        #[cfg(unix)]
        File::open(&self.0)?.sync_all()?;
        Ok(())
    }
    fn enable(&self) -> Result<()> {
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(&self.0)?;
        let _lock = self.lock(true)?;
        if self.file().try_exists()? {
            self.load()?;
        } else {
            self.save(&State::enable()?)?;
        }
        Ok(())
    }
    fn consent(&self, id: &str) -> bool {
        self.load().is_ok_and(|s| s.id == id)
    }
    fn record(
        &self,
        op: &str,
        args: &Value,
        result: Option<&Value>,
        transport: &str,
    ) -> Result<bool> {
        if !self.file().is_file() {
            return Ok(false);
        }
        let _lock = self.lock(false)?;
        let mut state = self.load()?;
        let t = now();
        state.prune(t);
        state.collect(t, op, args, result, transport)?;
        self.save(&state)?;
        Ok(state.due(t))
    }
    fn flush(&self, provider: &impl Provider) -> Result<()> {
        if !self.file().is_file() {
            return Ok(());
        }
        let lock = self.lock(false)?;
        let mut s = self.load()?;
        let t = now();
        s.prune(t);
        if !s.due(t) {
            return self.save(&s);
        }
        if s.frozen == 0 {
            s.frozen = s.queue.len().min(BATCH);
        }
        // Freeze the exact prefix before I/O. Retries preserve IDs and counts.
        s.attempts += 1;
        let mut jitter = [0];
        getrandom::getrandom(&mut jitter)
            .ok()
            .context("randomness unavailable")?;
        s.next = t + (60 << (s.attempts - 1)) + u64::from(jitter[0] % 31);
        self.save(&s)?;
        drop(lock);
        let consent = || self.consent(&s.id);
        if !consent() {
            return Ok(());
        }
        let result = provider.upload(&s.payloads(s.frozen), &consent);
        let _lock = self.lock(true)?;
        if !self.file().is_file() {
            return Ok(());
        }
        let mut current = self.load()?;
        if current.id != s.id
            || current.attempts != s.attempts
            || current.queue.first().map(|b| &b.uuid) != Some(&s.queue[0].uuid)
        {
            return Ok(());
        }
        match result {
            provider::Response::Accepted => {
                current.discard_batch();
                current.next = now() + 60;
            }
            provider::Response::Limited(delay) => {
                current.next = now().saturating_add(delay.max(3600))
            }
            provider::Response::Retry => {}
        }
        if current.attempts == 5 {
            current.discard_batch();
        }
        self.save(&current)
    }
}
fn remove(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

pub(crate) fn record(op: &str, args: &Value, result: Option<&Value>, transport: &str) {
    if ci() || result.is_some_and(|r| r["replayed"] == true) {
        return;
    }
    let prod = PostHog::configured().is_some();
    if !prod && !isolated_test() {
        return;
    }
    let Ok(store) = Store::global(prod) else {
        return;
    };
    if !store.record(op, args, result, transport).unwrap_or(false) || !prod {
        return;
    }
    schedule();
}
fn schedule() {
    if let Ok(exe) = env::current_exe() {
        let mut cmd = Command::new(exe);
        cmd.args(["telemetry", "_flush"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            cmd.process_group(0);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        if let Ok(mut child) = cmd.spawn() {
            let _ = std::thread::Builder::new().spawn(move || child.wait());
        }
    }
}

pub(crate) fn command(sub: &str) -> Result<()> {
    ensure!(
        matches!(
            sub,
            "status"
                | "inspect"
                | "enable"
                | "disable"
                | "_flush"
                | "enable-execution"
                | "observe"
                | "report"
                | "retention"
        ),
        "telemetry enable|enable-execution|observe|report|retention|disable|status|inspect"
    );
    let provider = PostHog::configured();
    // Unconfigured release builds must still be able to revoke existing consent.
    // Debug builds never access a production profile.
    let store = Store::global(!cfg!(any(debug_assertions, test)))?;
    if sub == "_flush" {
        if let Some(p) = provider.filter(|_| !ci()) {
            let _ = store.flush(&p);
        }
        return Ok(());
    }
    if sub == "observe" {
        let input = crate::strict::parse(std::io::read_to_string(std::io::stdin())?.as_bytes())?;
        println!("{}", observe(&input, "cli")?);
        return Ok(());
    }
    if sub == "disable" {
        store.disable()?;
    }
    if matches!(sub, "enable" | "enable-execution") {
        ensure!(
            provider.is_some() || isolated_test(),
            "telemetry unavailable in this build"
        );
        ensure!(!ci(), "telemetry unavailable in CI");
        eprintln!("Optional telemetry helps improve Salem reliability and routing. Sends a random installation ID, version, OS, architecture, command/stage counts, routing, outcomes and optional numeric measurements to PostHog (US, https://us.i.posthog.com). Never sends code, prompts, project content, paths, secrets or raw arguments. Revoke and erase pending data with salem telemetry disable. Already received data cannot be recalled. Schema and privacy: TELEMETRY.md.");
        if sub == "enable-execution" {
            eprintln!("Also share aggregated execution measurements including model tier, provider category, effort, domain, pipeline, costs, failures and quality with PostHog US. Keep daily totals locally for 14 days by default. No task identifiers or prompts. Revoke with salem telemetry disable.");
        }
        store.enable().map_err(|_| {
            anyhow::anyhow!("cannot enable telemetry, disable to reset damaged state")
        })?;
    }
    let state = if store.file().try_exists()? {
        let _lock = store.lock(true)?;
        let mut s = store
            .load()
            .map_err(|_| anyhow::anyhow!("invalid telemetry state; run salem telemetry disable"))?;
        let t = now();
        s.prune(t);
        if sub == "enable-execution" {
            s.execution
                .get_or_insert_with(|| efficiency::History::new(t));
        }
        if sub == "retention" {
            let days = env::args()
                .nth(3)
                .context("retention expects 1..30 days")?
                .parse::<u64>()?;
            ensure!((1..=30).contains(&days), "retention expects 1..30 days");
            s.execution
                .as_mut()
                .context("execution telemetry disabled")?
                .days = days;
            s.prune(t);
        }
        if matches!(sub, "enable-execution" | "retention" | "report") {
            store.save(&s)?;
        }
        Some(s)
    } else {
        None
    };
    let mut out = json!({
        "enabled":state.is_some(),
        "execution_enabled":state.as_ref().is_some_and(|s|s.execution.is_some()),
        "queued":state.as_ref().map_or(0,|s|s.queue.len()),
        "upload_available":provider.is_some()&&!ci()&&provider::installed(),
        "attempts":state.as_ref().map_or(0,|s|s.attempts),
        "next_allowed":state.as_ref().map(|s|s.next)
    });
    if matches!(sub, "report" | "retention") {
        out["execution"] = state
            .as_ref()
            .and_then(|s| s.execution.as_ref())
            .context("execution telemetry disabled")?
            .report()?;
    }
    if sub == "inspect" {
        out["batch"] = json!(state.map(|s| s.payloads(LIMIT)).unwrap_or_default());
    }
    println!("{out}");
    Ok(())
}

#[cfg(test)]
mod tests;
