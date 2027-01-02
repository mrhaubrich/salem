//! Optional per-project local coordinator. The journal remains authoritative.
use crate::local_transport::{self, Stream};
use anyhow::{bail, ensure, Context, Result};
use serde_json::{json, Value};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{
    atomic::{AtomicBool, AtomicUsize, Ordering},
    Arc,
};
use std::time::{Duration, Instant};

static TRANSITION_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
const PROTOCOL: u64 = 1;
const MAX: usize = 8 * 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(30);

fn root() -> Result<PathBuf> {
    Ok(std::env::current_dir()?.canonicalize()?)
}
fn home() -> Result<PathBuf> {
    let base = std::env::var_os("SALEM_DAEMON_HOME")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME")
                .or_else(|| std::env::var_os("USERPROFILE"))
                .map(|p| PathBuf::from(p).join(".local/state/salem/daemon"))
        })
        .context("daemon home unavailable")?;
    ensure!(base.is_absolute(), "daemon home must be absolute");
    Ok(base)
}
fn dir(root: &Path) -> Result<PathBuf> {
    let hash = blake3::hash(root.as_os_str().as_encoded_bytes())
        .to_hex()
        .to_string();
    Ok(home()?.join(&hash[..24]))
}
fn private_dir(path: &Path) -> Result<()> {
    if !path.exists() {
        let mut b = fs::DirBuilder::new();
        b.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            b.mode(0o700);
        }
        b.create(path)?;
    }
    let meta = fs::symlink_metadata(path)?;
    ensure!(
        meta.is_dir() && !meta.file_type().is_symlink(),
        "unsafe daemon directory"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        ensure!(
            meta.uid() == unsafe { libc::geteuid() } && meta.mode() & 0o077 == 0,
            "daemon directory must be private"
        );
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
        let directory = OpenOptions::new()
            .access_mode(0x0006_0080) // READ_CONTROL | WRITE_DAC | FILE_READ_ATTRIBUTES
            .custom_flags(0x0220_0000) // BACKUP_SEMANTICS | OPEN_REPARSE_POINT
            .open(path)?;
        ensure!(
            directory.metadata()?.file_attributes() & 0x400 == 0,
            "unsafe daemon directory"
        );
        crate::windows_pipe::secure_runtime_file(&directory, true)?;
    }
    Ok(())
}
fn open_private(path: &Path, create_new: bool) -> Result<File> {
    if let Ok(meta) = fs::symlink_metadata(path) {
        ensure!(
            meta.is_file() && !meta.file_type().is_symlink(),
            "unsafe runtime file"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            ensure!(
                meta.uid() == unsafe { libc::geteuid() } && meta.mode() & 0o077 == 0,
                "runtime file must be private"
            );
        }
    }
    let mut o = OpenOptions::new();
    o.read(true)
        .write(true)
        .create(!create_new)
        .create_new(create_new);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600).custom_flags(libc::O_NOFOLLOW);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        o.access_mode(0xC006_0000) // GENERIC_READ | GENERIC_WRITE | READ_CONTROL | WRITE_DAC
            .custom_flags(0x0020_0000); // OPEN_REPARSE_POINT
    }
    let file = o.open(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let meta = file.metadata()?;
        ensure!(
            meta.is_file() && meta.uid() == unsafe { libc::geteuid() } && meta.mode() & 0o077 == 0,
            "unsafe opened runtime file"
        );
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        let meta = file.metadata()?;
        ensure!(
            meta.is_file() && meta.file_attributes() & 0x400 == 0,
            "unsafe opened runtime file"
        );
        crate::windows_pipe::secure_runtime_file(&file, false)?;
    }
    Ok(file)
}
// Only fixed event names are recorded. Request arguments and error messages
// never enter the diagnostic log.
fn log_event(directory: &Path, event: &str) -> Result<()> {
    use std::io::Seek;
    use std::sync::Mutex;
    static LOG_LOCK: Mutex<()> = Mutex::new(());
    ensure!(
        matches!(event, "started" | "stopped" | "request_failed"),
        "invalid log event"
    );
    let _guard = LOG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let path = directory.join("events.log");
    let previous = directory.join("events.previous.log");
    let file = open_private(&path, false)?;
    if file.metadata()?.len() >= 64 * 1024 {
        drop(file);
        if previous.try_exists()? {
            let _ = open_private(&previous, false)?;
            fs::remove_file(&previous)?;
        }
        fs::rename(&path, &previous)?;
    } else {
        drop(file);
    }
    let mut file = open_private(&path, false)?;
    file.seek(std::io::SeekFrom::End(0))?;
    let timestamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_secs();
    writeln!(file, "{{\"time\":{timestamp},\"event\":\"{event}\"}}")?;
    Ok(())
}

// Ignore malformed or foreign log records rather than exposing their contents.
fn safe_log_line(line: &str) -> Option<String> {
    let value: Value = serde_json::from_str(line).ok()?;
    let time = value["time"].as_u64()?;
    let event = value["event"].as_str()?;
    if !matches!(event, "started" | "stopped" | "request_failed") {
        return None;
    }
    Some(format!("{{\"time\":{time},\"event\":\"{event}\"}}\n"))
}

fn read_logs(directory: &Path) -> Result<String> {
    let mut output = String::new();
    for name in ["events.previous.log", "events.log"] {
        let path = directory.join(name);
        if !path.try_exists()? {
            continue;
        }
        let mut contents = String::new();
        open_private(&path, false)?
            .take(64 * 1024)
            .read_to_string(&mut contents)?;
        for line in contents.lines() {
            if let Some(safe) = safe_log_line(line) {
                output.push_str(&safe);
            }
        }
    }
    Ok(output)
}

fn workspace_id() -> Result<String> {
    Ok(blake3::hash(root()?.as_os_str().as_encoded_bytes())
        .to_hex()
        .to_string())
}

fn environment_fingerprint() -> String {
    let mut h = blake3::Hasher::new();
    for key in [
        "SALEM_MODEL_BUDGET",
        "SALEM_TRUST",
        "HOME",
        "USERPROFILE",
        "LOCALAPPDATA",
        "XDG_CONFIG_HOME",
        "PATH",
    ] {
        h.update(key.as_bytes());
        if let Some(value) = std::env::var_os(key) {
            h.update(value.as_encoded_bytes());
        }
        h.update(&[0]);
    }
    h.finalize().to_hex().to_string()
}
fn send(s: &mut Stream, v: &Value) -> Result<()> {
    let data = serde_json::to_vec(v)?;
    ensure!(data.len() <= MAX, "frame too large");
    s.write_all(&(data.len() as u32).to_be_bytes())?;
    s.write_all(&data)?;
    Ok(())
}
// Bound the entire frame, including a slowly delivered header.
fn read_until(
    s: &mut Stream,
    bytes: &mut [u8],
    deadline: Instant,
    control: Option<&crate::mcp::Control>,
) -> Result<()> {
    let mut offset = 0;
    while offset < bytes.len() {
        if let Some(c) = control {
            c.check()?;
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        ensure!(
            !remaining.is_zero(),
            "daemon frame timed out; execution status may be unknown"
        );
        let poll = remaining.as_millis().clamp(1, 100) as u64;
        #[cfg(unix)]
        match local_transport::read_ready(s, poll as i32) {
            Ok(true) => (),
            Ok(false) => continue,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e.into()),
        }
        #[cfg(windows)]
        s.set_read_timeout(Some(Duration::from_millis(poll)))?;
        match s.read(&mut bytes[offset..]) {
            Ok(0) => bail!("daemon closed the connection"),
            Ok(n) => offset += n,
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock
                        | std::io::ErrorKind::TimedOut
                        | std::io::ErrorKind::Interrupted
                ) => {}
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}

fn receive_deadline(
    s: &mut Stream,
    timeout: Duration,
    control: Option<&crate::mcp::Control>,
) -> Result<Value> {
    let deadline = Instant::now() + timeout;
    let mut len = [0; 4];
    read_until(s, &mut len, deadline, control)?;
    let n = u32::from_be_bytes(len) as usize;
    ensure!(n <= MAX, "frame too large");
    let mut bytes = vec![0; n];
    read_until(s, &mut bytes, deadline, control)?;
    Ok(crate::strict::parse(&bytes)?)
}

fn receive(s: &mut Stream) -> Result<Value> {
    receive_deadline(s, TIMEOUT, None)
}

fn receive_controlled(s: &mut Stream, control: &crate::mcp::Control) -> Result<Value> {
    receive_deadline(s, TIMEOUT, Some(control))
}

#[derive(serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct RequestScope {
    workspace: String,
    plan: String,
    authority: String,
    deadline_ms: u64,
    cancellation: String,
}

impl RequestScope {
    fn plan(args: &Value) -> Result<String> {
        ensure!(args.is_object(), "request arguments must be an object");
        let plan = match args.get("plan_id") {
            Some(value) => value.as_str().context("invalid plan ID")?,
            None => "default",
        };
        ensure!(
            !plan.is_empty()
                && plan.len() <= 80
                && plan
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b)),
            "invalid plan ID"
        );
        Ok(plan.into())
    }

    fn local(args: &Value, controlled: bool) -> Result<Self> {
        Ok(Self {
            workspace: workspace_id()?,
            plan: Self::plan(args)?,
            authority: "workspace".into(),
            deadline_ms: 30000,
            cancellation: if controlled {
                "acknowledged"
            } else {
                "disconnect"
            }
            .into(),
        })
    }

    fn validate(&self, args: &Value, controlled: bool) -> Result<()> {
        ensure!(
            self.workspace == workspace_id()? && self.plan == Self::plan(args)?,
            "request workspace or plan mismatch"
        );
        ensure!(
            self.authority == "workspace",
            "host authority is unavailable to daemon clients"
        );
        ensure!(
            (1..=30000).contains(&self.deadline_ms),
            "invalid request deadline"
        );
        ensure!(
            self.cancellation
                == if controlled {
                    "acknowledged"
                } else {
                    "disconnect"
                },
            "invalid cancellation mode"
        );
        Ok(())
    }
}

fn client_connected(stream: &Stream, deadline: Instant) -> Result<()> {
    ensure!(Instant::now() < deadline, "request deadline exceeded");
    match local_transport::peek(stream) {
        Ok(0) => bail!("request cancelled"),
        Ok(_) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => Ok(()),
        Err(e) => Err(e.into()),
    }
}

fn remote_control(
    stream: &Stream,
    deadline: Instant,
    acknowledged: bool,
) -> Result<crate::mcp::Control> {
    let check_stream = stream.try_clone()?;
    let commit_stream = stream.try_clone()?;
    Ok(crate::mcp::Control::remote(
        move || client_connected(&check_stream, deadline),
        move || {
            ensure!(Instant::now() < deadline, "request deadline exceeded");
            if !acknowledged {
                return Ok(());
            }
            let mut stream = commit_stream.try_clone()?;
            send(&mut stream, &json!({"kind":"commit"}))?;
            let ack = receive(&mut stream)?;
            ensure!(ack["commit"] == true, "request cancelled");
            Ok(())
        },
    ))
}

fn connect(d: &Path) -> Result<(Stream, String)> {
    let p = d.join("endpoint.json");
    ensure!(p.try_exists()?, "daemon endpoint unavailable");
    let mut f = open_private(&p, false)?;
    // Opening a missing endpoint must never create one.
    let mut buf = String::new();
    (&mut f).take(4096).read_to_string(&mut buf)?;
    let v: Value = serde_json::from_str(&buf)?;
    let token = v["token"].as_str().context("missing token")?.to_owned();
    let s = local_transport::connect(d, &v)?;
    s.set_write_timeout(Some(TIMEOUT))?;
    Ok((s, token))
}
fn remote_allowed(op: &str) -> bool {
    matches!(
        op,
        "health"
            | "status"
            | "audit"
            | "changes"
            | "roadmap"
            | "plan"
            | "next"
            | "claim"
            | "checkpoint"
            | "progress"
            | "block"
            | "unblock"
    )
}

pub fn dispatch(op: &str, args: &Value, control: Option<&crate::mcp::Control>) -> Result<Value> {
    let mode = std::env::var("SALEM_RUNTIME_MODE").unwrap_or_else(|_| "embedded".into());
    ensure!(
        matches!(mode.as_str(), "auto" | "embedded" | "daemon"),
        "invalid runtime mode"
    );
    // Host-sensitive operations always execute in the caller.
    if !remote_allowed(op) || (op == "claim" && args.get("base").is_some()) {
        if mode == "daemon" {
            bail!("operation requires embedded execution");
        }
        return crate::store::run_embedded(op, args, control);
    }
    if mode == "embedded" {
        return crate::store::run_embedded(op, args, control);
    }
    let d = dir(&root()?)?;
    // Only a missing endpoint proves absence. Unsafe or malformed endpoints
    // must never cause an embedded fallback.
    match d.join("endpoint.json").symlink_metadata() {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            if mode == "auto" {
                return crate::store::run_embedded(op, args, control);
            }
            bail!("daemon unavailable");
        }
        Err(e) => return Err(e.into()),
        Ok(_) => (),
    }
    let (mut stream, token) = connect(&d).context("daemon endpoint rejected or unavailable")?;
    {
        // Negotiate before dispatching any operation.
        send(
            &mut stream,
            &json!({"protocol":PROTOCOL,"token":token,"op":"_hello","workspace":workspace_id()?,"args":{}}),
        )?;
        let hello = receive(&mut stream)?;
        ensure!(hello["ok"] == true, "daemon handshake rejected");
        let compatible = hello["protocol"] == PROTOCOL
            && hello["version"] == env!("CARGO_PKG_VERSION")
            && hello["ok"] == true
            && hello["result"]["environment"] == environment_fingerprint();
        if !compatible {
            if mode == "auto" {
                return crate::store::run_embedded(op, args, control);
            }
            bail!("incompatible daemon or runtime environment");
        }
        if let Some(c) = control {
            c.check()?;
        }
        send(
            &mut stream,
            &json!({"protocol":PROTOCOL,"token":token,"op":op,"args":args,"controlled":control.is_some(),"scope":RequestScope::local(args, control.is_some())?}),
        )?;
        let reply = if let Some(c) = control {
            let first = receive_controlled(&mut stream, c)?;
            if first["kind"] == "commit" {
                let committed = c.commit();
                let ack = send(&mut stream, &json!({"commit":committed.is_ok()}));
                committed?;
                ack.context(
                    "daemon commit acknowledgement failed; execution status may be unknown",
                )?;
                receive_controlled(&mut stream, c)
                    .context("daemon response unavailable; execution status may be unknown")?
            } else {
                first
            }
        } else {
            receive(&mut stream)
                .context("daemon response unavailable; execution status may be unknown")?
        };
        ensure!(
            reply["protocol"] == PROTOCOL && reply["version"] == env!("CARGO_PKG_VERSION"),
            "incompatible response; execution status may be unknown"
        );
        if reply["ok"] != true {
            bail!(
                "{}",
                reply["error"].as_str().unwrap_or("daemon operation failed")
            );
        }
        if let Some(c) = control {
            c.check()?;
        }
        Ok(reply["result"].clone())
    }
}
fn response(result: Result<Value>) -> Value {
    match result {
        Ok(v) => {
            json!({"protocol":PROTOCOL,"version":env!("CARGO_PKG_VERSION"),"ok":true,"result":v})
        }
        Err(e) => {
            json!({"protocol":PROTOCOL,"version":env!("CARGO_PKG_VERSION"),"ok":false,"error":e.to_string()})
        }
    }
}
fn serve(
    mut s: Stream,
    token: String,
    stop: Arc<AtomicBool>,
    started: Instant,
    active: Arc<AtomicUsize>,
    gate: Arc<crate::update_coordination::Gate>,
    update_lock: Arc<std::sync::Mutex<Option<File>>>,
) -> Result<()> {
    local_transport::peer(&s)?;
    s.set_write_timeout(Some(TIMEOUT))?;
    let mut authenticated = false;
    loop {
        let req = match receive_deadline(&mut s, Duration::from_secs(2), None) {
            Ok(v) => v,
            Err(_) => return Ok(()),
        };
        if req["token"] != token {
            return Ok(());
        }
        let result = (|| {
            ensure!(req["protocol"] == PROTOCOL, "incompatible protocol");
            let op = req["op"].as_str().context("missing operation")?;
            if !authenticated {
                ensure!(op == "_hello", "handshake required");
                ensure!(req["workspace"] == workspace_id()?, "workspace mismatch");
                authenticated = true;
                return Ok(json!({"ready":true,"environment":environment_fingerprint()}));
            }
            match op {
                "_status" => Ok(
                    json!({"available":true,"compatible":true,"version":env!("CARGO_PKG_VERSION"),"pid":std::process::id(),"uptime_seconds":started.elapsed().as_secs(),"connected_clients":active.load(Ordering::SeqCst).saturating_sub(1),"active_operations":gate.active(),"protocol":PROTOCOL,"maintenance":crate::maintenance::status(),"resources":crate::daemon_diagnostics::resources(),"update_prepared":gate.ready()}),
                ),
                "_prepare_update" => {
                    let _transition = TRANSITION_LOCK.lock().unwrap_or_else(|e| e.into_inner());
                    let transition = match req["transition"].as_str() {
                        Some("activate") => crate::update_coordination::Transition::Activate,
                        Some("rollback") => crate::update_coordination::Transition::Rollback,
                        _ => bail!("invalid update transition"),
                    };
                    let target =
                        if matches!(transition, crate::update_coordination::Transition::Activate) {
                            crate::updates::verified_stage()?.1.version
                        } else {
                            req["version"]
                                .as_str()
                                .context("rollback requires a target version")?
                                .to_owned()
                        };
                    let transition_name =
                        if matches!(transition, crate::update_coordination::Transition::Activate) {
                            "activate"
                        } else {
                            "rollback"
                        };
                    let mut held = update_lock.lock().unwrap_or_else(|e| e.into_inner());
                    ensure!(held.is_none(), "daemon is already prepared");
                    let lease = crate::workspace_gate::exclusive()?;
                    ensure!(
                        gate.try_drain_idle(),
                        "daemon is already prepared or has active operations"
                    );
                    let preparation = (|| -> Result<Value> {
                        let tasks = crate::daemon_diagnostics::active_tasks()?;
                        ensure!(tasks == 0, "active tasks prevent update");
                        let permit = gate.permit(transition)?;
                        let _ = permit.transition;
                        let receipt = crate::workspace_gate::record(
                            &crate::workspace_gate::current_root()?,
                            transition_name,
                            &target,
                        )?;
                        Ok(
                            json!({"ready":true,"transition":transition_name,"version":target,"receipt":receipt}),
                        )
                    })();
                    if preparation.is_err() {
                        gate.cancel();
                    } else {
                        *held = Some(lease);
                    }
                    preparation
                }
                "_resume" => {
                    let _transition = TRANSITION_LOCK.lock().unwrap_or_else(|e| e.into_inner());
                    let mut held = update_lock.lock().unwrap_or_else(|e| e.into_inner());
                    let receipt = req["receipt"].as_str().context("update receipt required")?;
                    // The persistent marker continues to reject writers while the lease is released.
                    *held = None;
                    // Keep admission closed if cancellation fails.
                    crate::workspace_gate::cancel(
                        &crate::workspace_gate::current_root()?,
                        receipt,
                    )?;
                    gate.cancel();
                    Ok(json!({"resumed":true}))
                }
                "_stop" => {
                    stop.store(true, Ordering::SeqCst);
                    // Keep the wake connection open until accept consumes it.
                    // Windows can otherwise discard a disconnected pipe before
                    // ConnectNamedPipe sees it and block on the next instance.
                    if let Ok((mut wake, _)) = connect(&dir(&root()?)?) {
                        let _ = read_until(
                            &mut wake,
                            &mut [0],
                            Instant::now() + Duration::from_secs(2),
                            None,
                        );
                    }
                    Ok(json!({"stopping":true}))
                }
                _ => {
                    ensure!(!stop.load(Ordering::SeqCst), "daemon stopping");
                    ensure!(remote_allowed(op), "operation requires embedded execution");
                    ensure!(
                        op != "claim" || req["args"].get("base").is_none(),
                        "Git assignments require embedded execution"
                    );
                    let controlled = req["controlled"] == true;
                    let scope: RequestScope = serde_json::from_value(req["scope"].clone())?;
                    scope.validate(&req["args"], controlled)?;
                    let deadline = Instant::now() + Duration::from_millis(scope.deadline_ms);
                    let _admission = gate.enter()?;
                    let control = remote_control(&s, deadline, controlled)?;
                    crate::store::run_embedded(op, &req["args"], Some(&control))
                }
            }
        })();
        send(&mut s, &response(result))?;
        if authenticated && req["op"] != "_hello" {
            return Ok(());
        }
    }
}
fn foreground() -> Result<()> {
    let d = dir(&root()?)?;
    private_dir(&d)?;
    let lock = open_private(&d.join("daemon.lock"), false)?;
    fs2::FileExt::try_lock_exclusive(&lock).context("daemon already running or starting")?;
    let executable = std::env::current_exe()?.canonicalize()?;
    let removal_marker = executable
        .parent()
        .context("missing executable directory")?
        .join(".salem-removing");
    match removal_marker.symlink_metadata() {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
        Err(e) => return Err(e.into()),
        Ok(_) => bail!("Salem installation is being removed"),
    }
    let (listener, mut address) = local_transport::bind(&d)?;
    let mut bytes = [0u8; 32];
    getrandom::getrandom(&mut bytes).map_err(|e| anyhow::anyhow!("randomness unavailable: {e}"))?;
    let token = blake3::hash(&bytes).to_hex().to_string();
    let endpoint = d.join("endpoint.json");
    // Only the lock owner replaces stale endpoint data.
    if endpoint.exists() {
        let _ = open_private(&endpoint, false)?;
        fs::remove_file(&endpoint)?;
    }
    let mut file = open_private(&endpoint, true)?;
    address["token"] = json!(token);
    address["workspace"] = json!(workspace_id()?);
    address["executable"] = json!(executable);
    file.write_all(&serde_json::to_vec(&address)?)?;
    file.sync_all()?;
    drop(file);
    let _ = log_event(&d, "started");
    let stop = Arc::new(AtomicBool::new(false));
    let active = Arc::new(AtomicUsize::new(0));
    let gate = Arc::new(crate::update_coordination::Gate::default());
    let update_lock = Arc::new(std::sync::Mutex::new(None));
    let started = Instant::now();
    let maintenance_stop = stop.clone();
    let maintenance = std::thread::spawn(move || crate::maintenance::run(&maintenance_stop));
    let mut workers = Vec::new();
    while !stop.load(Ordering::SeqCst) {
        workers.retain(|w: &std::thread::JoinHandle<()>| !w.is_finished());
        match listener.accept() {
            Ok((s, _)) => {
                if stop.load(Ordering::SeqCst) {
                    break;
                }
                // Apply backpressure while all workers are busy. Do not drop
                // an accepted connection that may already contain a request.
                while active.load(Ordering::SeqCst) >= 8 && !stop.load(Ordering::SeqCst) {
                    std::thread::sleep(Duration::from_millis(5));
                }
                if stop.load(Ordering::SeqCst) {
                    break;
                }
                active.fetch_add(1, Ordering::SeqCst);
                let (t, st, a, log_dir, g, u) = (
                    token.clone(),
                    stop.clone(),
                    active.clone(),
                    d.clone(),
                    gate.clone(),
                    update_lock.clone(),
                );
                workers.push(std::thread::spawn(move || {
                    if serve(s, t, st, started, a.clone(), g, u).is_err() {
                        let _ = log_event(&log_dir, "request_failed");
                    }
                    a.fetch_sub(1, Ordering::SeqCst);
                }));
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => continue,
            Err(e) => return Err(e.into()),
        }
    }
    drop(listener);
    stop.store(true, Ordering::SeqCst);
    maintenance.thread().unpark();
    let _ = maintenance.join();
    for worker in workers {
        let _ = worker.join();
    }
    let _ = log_event(&d, "stopped");
    let _ = fs::remove_file(endpoint);
    local_transport::cleanup(&d);
    drop(lock);
    Ok(())
}
fn control(d: &Path, op: &str) -> Result<Value> {
    let (mut s, token) = connect(d)?;
    send(
        &mut s,
        &json!({"protocol":PROTOCOL,"token":token,"op":"_hello","workspace":workspace_id()?,"args":{}}),
    )?;
    let h = receive(&mut s)?;
    ensure!(
        h["ok"] == true && h["protocol"] == PROTOCOL && h["version"] == env!("CARGO_PKG_VERSION"),
        "incompatible daemon"
    );
    if op == "_hello" {
        return Ok(json!({"available":true,"compatible":true,"version":h["version"]}));
    }
    send(
        &mut s,
        &json!({"protocol":PROTOCOL,"token":token,"op":op,"args":{}}),
    )?;
    let v = receive(&mut s)?;
    ensure!(v["ok"] == true, "daemon control failed");
    Ok(v["result"].clone())
}
fn start(d: &Path) -> Result<Value> {
    if let Ok(v) = control(d, "_status") {
        return Ok(v);
    }
    private_dir(d)?;
    let exe = std::env::current_exe()?;
    let log = open_private(&d.join("daemon.log"), false)?;
    // Bound log growth before each launch.
    if log.metadata()?.len() > 1024 * 1024 {
        log.set_len(0)?;
    }
    let mut child = Command::new(exe)
        .args(["daemon", "foreground"])
        .current_dir(root()?)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::from(log))
        .spawn()?;
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        if let Ok(v) = control(d, "_status") {
            return Ok(v);
        }
        if let Some(status) = child.try_wait()? {
            // A simultaneous starter may have won the lock.
            if let Ok(v) = control(d, "_status") {
                return Ok(v);
            }
            bail!("daemon startup failed ({status}); inspect daemon logs");
        }
        ensure!(Instant::now() < deadline, "daemon startup timed out");
        std::thread::sleep(Duration::from_millis(100));
    }
}
fn stop(d: &Path) -> Result<Value> {
    if control(d, "_hello").is_err() {
        return Ok(json!({"available":false}));
    }
    control(d, "_stop")?;
    let deadline = Instant::now() + Duration::from_secs(35);
    loop {
        let lock = open_private(&d.join("daemon.lock"), false)?;
        if fs2::FileExt::try_lock_exclusive(&lock).is_ok() {
            break;
        }
        ensure!(Instant::now() < deadline, "daemon shutdown timed out");
        std::thread::sleep(Duration::from_millis(100));
    }
    Ok(json!({"available":false}))
}

// Unregister this workspace's startup and retire only its owned endpoint.
// Keep the lock inode and logs so a concurrent starter cannot acquire a
// different lock for the same workspace.
fn uninstall(d: &Path, root: &Path) -> Result<Value> {
    let executable = std::env::current_exe()?.canonicalize()?;
    crate::daemon_service::verify_owner(&executable, root)?;
    let endpoint = d.join("endpoint.json");
    match endpoint.symlink_metadata() {
        Ok(_) => {
            let mut contents = String::new();
            open_private(&endpoint, false)?
                .take(4096)
                .read_to_string(&mut contents)?;
            let record: Value = serde_json::from_str(&contents)?;
            ensure!(
                record["executable"] == json!(executable),
                "daemon endpoint belongs to another installation"
            );
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
        Err(e) => return Err(e.into()),
    }
    stop(d)?;
    crate::daemon_service::verify_owner(&executable, root)?;
    crate::daemon_service::configure(false, &std::env::current_exe()?, root)?;
    match d.symlink_metadata() {
        Ok(_) => {
            private_dir(d)?;
            let lock = open_private(&d.join("daemon.lock"), false)?;
            fs2::FileExt::try_lock_exclusive(&lock)
                .context("daemon still running; stop it before uninstalling")?;
            let endpoint = d.join("endpoint.json");
            match endpoint.symlink_metadata() {
                Ok(_) => {
                    let _ = open_private(&endpoint, false)?;
                    fs::remove_file(endpoint)?;
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
                Err(e) => return Err(e.into()),
            }
            local_transport::remove_stale(d)?;
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
        Err(e) => return Err(e.into()),
    }
    Ok(json!({"autostart":false,"endpoint_removed":true,"project_data_preserved":true}))
}
fn prepare_update(d: &Path, transition: &str, version: Option<&str>) -> Result<Value> {
    ensure!(
        matches!(transition, "activate" | "rollback"),
        "expected activate or rollback"
    );
    let (mut s, token) = connect(d)?;
    send(
        &mut s,
        &json!({"protocol":PROTOCOL,"token":token,"op":"_hello","workspace":workspace_id()?,"args":{}}),
    )?;
    let hello = receive(&mut s)?;
    ensure!(
        hello["ok"] == true
            && hello["protocol"] == PROTOCOL
            && hello["version"] == env!("CARGO_PKG_VERSION"),
        "incompatible daemon"
    );
    send(
        &mut s,
        &json!({"protocol":PROTOCOL,"token":token,"op":"_prepare_update","transition":transition,"version":version}),
    )?;
    let result = receive(&mut s)?;
    ensure!(
        result["ok"] == true,
        "update preparation failed: {}",
        result["error"]
    );
    Ok(result["result"].clone())
}
pub fn command(sub: &str) -> Result<Value> {
    let r = root()?;
    let d = dir(&r)?;
    match sub {
        "foreground" => {
            foreground()?;
            Ok(json!({"stopped":true}))
        }
        "prepare-update" => prepare_update(&d, &std::env::args().nth(3).unwrap_or_else(|| "activate".into()), std::env::args().nth(4).as_deref()),
        "resume" => {
            let receipt = std::env::args().nth(3).context("update receipt required")?;
            let (mut stream, token) = connect(&d)?;
            send(&mut stream, &json!({"protocol":PROTOCOL,"token":token,"op":"_hello","workspace":workspace_id()?}))?;
            let hello = receive(&mut stream)?;
            ensure!(hello["ok"] == true && hello["version"] == env!("CARGO_PKG_VERSION"), "incompatible daemon");
            send(&mut stream, &json!({"protocol":PROTOCOL,"token":token,"op":"_resume","receipt":receipt}))?;
            let reply = receive(&mut stream)?;
            ensure!(reply["ok"] == true, "resume failed: {}", reply["error"]);
            Ok(reply["result"].clone())
        },
        "start" => start(&d),
        "stop" => stop(&d),
        "uninstall" => uninstall(&d, &r),
        "restart" => {
            stop(&d)?;
            start(&d)
        }
        "status" => {
            Ok(control(&d, "_status").unwrap_or(json!({"available":false,"compatible":false})))
        }
        "doctor" => Ok(
            json!({"status":control(&d,"_status").unwrap_or(json!({"available":false,"compatible":false})),"protocol":PROTOCOL,"transport":if cfg!(windows) { "named_pipe_sid" } else { "unix_socket_uid" },"storage":crate::daemon_diagnostics::storage()}),
        ),
        "logs" => Ok(json!({"logs":read_logs(&d)?})),
        "enable" | "disable" => {
            crate::daemon_service::configure(sub == "enable", &std::env::current_exe()?, &r)?;
            Ok(json!({"autostart":sub=="enable"}))
        }
        _ => bail!("daemon start|stop|restart|status|enable|disable|uninstall|logs|doctor|foreground|prepare-update|resume"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair() -> (Stream, Stream) {
        #[cfg(unix)]
        {
            Stream::pair().unwrap()
        }
        #[cfg(windows)]
        {
            static SERIAL: AtomicUsize = AtomicUsize::new(0);
            let name = format!(
                r"\\.\pipe\salem-test-{}-{}",
                std::process::id(),
                SERIAL.fetch_add(1, Ordering::SeqCst)
            );
            let listener = local_transport::Listener::bind(&name).unwrap();
            let client = std::thread::spawn(move || Stream::connect(&name).unwrap());
            let (server, _) = listener.accept().unwrap();
            (client.join().unwrap(), server)
        }
    }

    #[test]
    fn request_scope_rejects_cross_plan_and_host_authority() {
        let args = json!({"plan_id":"one"});
        let mut scope = RequestScope::local(&args, false).unwrap();
        assert!(scope.validate(&args, false).is_ok());
        assert!(scope.validate(&json!({"plan_id":"two"}), false).is_err());
        assert!(scope.validate(&args, true).is_err());
        scope.authority = "host".into();
        assert!(scope.validate(&args, false).is_err());
        scope.authority = "workspace".into();
        scope.deadline_ms = 0;
        assert!(scope.validate(&args, false).is_err());
        assert!(RequestScope::local(&json!({"plan_id":"../other"}), false).is_err());
    }

    #[test]
    fn logs_drop_unknown_events_and_fields() {
        assert!(safe_log_line(r#"{"time":1,"event":"secret"}"#).is_none());
        let line = safe_log_line(r#"{"time":1,"event":"started","secret":"hidden"}"#).unwrap();
        assert!(!line.contains("hidden"));
    }

    #[test]
    fn log_rotation_is_bounded_and_redacts_under_concurrent_writers() {
        let dir = std::env::temp_dir().join(format!(
            "salem-log-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        private_dir(&dir).unwrap();
        let file = open_private(&dir.join("events.log"), true).unwrap();
        file.set_len(64 * 1024).unwrap();
        drop(file);
        let mut workers = Vec::new();
        for _ in 0..4 {
            let dir = dir.clone();
            workers.push(std::thread::spawn(move || {
                for _ in 0..20 {
                    log_event(&dir, "started").unwrap();
                }
            }));
        }
        for worker in workers {
            worker.join().unwrap();
        }
        assert!(dir.join("events.previous.log").exists());
        let logs = read_logs(&dir).unwrap();
        assert_eq!(logs.lines().count(), 80);
        assert!(logs.lines().all(|line| line.contains("\"started\"")));
        assert!(log_event(&dir, "secret").is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn slow_frame_has_an_absolute_deadline() {
        let (mut client, mut server) = pair();
        let writer = std::thread::spawn(move || {
            for _ in 0..8 {
                if client.write_all(&[0]).is_err() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(40));
            }
        });
        let start = Instant::now();
        assert!(receive_deadline(&mut server, Duration::from_millis(100), None).is_err());
        assert!(start.elapsed() < Duration::from_secs(2));
        drop(server);
        writer.join().unwrap();
    }

    #[test]
    fn daemon_rejects_host_sensitive_operations() {
        assert!(remote_allowed("health"));
        for op in ["check", "complete", "finish", "artifacts"] {
            assert!(!remote_allowed(op), "{op}");
        }
        let (mut client, server) = pair();
        let worker = std::thread::spawn(move || {
            serve(
                server,
                "secret".into(),
                Arc::new(AtomicBool::new(false)),
                Instant::now(),
                Arc::new(AtomicUsize::new(1)),
                Arc::new(crate::update_coordination::Gate::default()),
                Arc::new(std::sync::Mutex::new(None)),
            )
            .unwrap();
        });
        send(
            &mut client,
            &json!({"protocol":PROTOCOL,"token":"secret","op":"_hello","workspace":workspace_id().unwrap(),"args":{}}),
        )
        .unwrap();
        assert_eq!(receive(&mut client).unwrap()["ok"], true);
        send(
            &mut client,
            &json!({"protocol":PROTOCOL,"token":"secret","op":"check","args":{}}),
        )
        .unwrap();
        let response = receive(&mut client).unwrap();
        assert_eq!(response["ok"], false);
        assert!(response["error"].as_str().unwrap().contains("embedded"));
        worker.join().unwrap();
    }

    #[test]
    fn remote_commit_requires_acknowledgement() {
        for allowed in [false, true] {
            let (mut client, server) = pair();
            let worker = std::thread::spawn(move || {
                let control = remote_control(&server, Instant::now() + TIMEOUT, true).unwrap();
                control.check().unwrap();
                control.commit().is_ok()
            });
            assert_eq!(receive(&mut client).unwrap()["kind"], "commit");
            send(&mut client, &json!({"commit":allowed})).unwrap();
            assert_eq!(worker.join().unwrap(), allowed);
        }
    }

    #[test]
    fn disconnected_client_cannot_commit() {
        let (client, server) = pair();
        drop(client);
        let control = remote_control(&server, Instant::now() + TIMEOUT, true).unwrap();
        assert!(control.commit().is_err());
    }
}
