use crate::model::State;
#[path = "migration.rs"]
mod migration;
use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};
use std::borrow::Cow;
use std::fs::{self, File, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::Path;

fn check_dir(p: &Path) -> Result<()> {
    let info = fs::symlink_metadata(p)?;
    ensure!(info.is_dir(), "expected directory without symlinks");
    Ok(())
}

fn hash(v: &Value) -> String {
    struct HashWriter<'a>(&'a mut blake3::Hasher);
    impl Write for HashWriter<'_> {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.update(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut hasher = blake3::Hasher::new();
    let mut writer = BufWriter::new(HashWriter(&mut hasher));
    serde_json::to_writer(&mut writer, v).expect("serializing a JSON value cannot fail");
    writer.flush().expect("flushing a hash writer cannot fail");
    drop(writer);
    hasher.finalize().to_hex().to_string()
}

fn load(dir: &Path, cache: &Path) -> Result<(State, blake3::Hasher)> {
    load_prefix(dir, cache, None)
}
fn load_prefix(dir: &Path, cache: &Path, limit: Option<usize>) -> Result<(State, blake3::Hasher)> {
    let mut state = State::default();
    let mut paths = Vec::new();
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.extension().is_some_and(|e| e == "json") {
            paths.push(path);
        }
    }
    paths.sort();
    if let Some(n) = limit {
        ensure!((1..=paths.len()).contains(&n), "invalid base revision");
        paths.truncate(n);
    }
    let mut fingerprint = blake3::Hasher::new();
    fingerprint.update(b"salem/cache/13");
    let snapshot = if cache.file_name().is_some_and(|f| f != "unused")
        && cache
            .parent()
            .unwrap()
            .symlink_metadata()
            .is_ok_and(|m| m.is_dir())
    {
        crate::cache::load(cache).ok()
    } else {
        None
    };
    for (index, path) in paths.iter().enumerate() {
        ensure!(
            *path == dir.join(format!("{:08}.json", index + 1)),
            "invalid journal path"
        );
    }

    // A rejected snapshot costs a second read of the prefix, never a journal-sized buffer.
    if let Some((key, hit)) = snapshot.filter(|(_, hit)| hit.revision <= paths.len()) {
        let mut candidate = fingerprint.clone();
        for path in &paths[..hit.revision] {
            ensure!(path.symlink_metadata()?.is_file(), "unsafe event");
            let mut event = blake3::Hasher::new();
            event.update_reader(File::open(path)?)?;
            candidate.update(event.finalize().as_bytes());
        }
        if candidate.finalize().to_hex().as_str() == key {
            state = hit;
            fingerprint = candidate;
        }
    }
    for path in &paths[state.revision..] {
        let n = state.revision + 1;
        ensure!(path.symlink_metadata()?.is_file(), "unsafe event");
        let bytes = fs::read(path)?;
        fingerprint.update(blake3::hash(&bytes).as_bytes());
        let v: Value = crate::strict::parse(&bytes)?;
        let body = &v["body"];
        let digest = hash(body);
        ensure!(
            v["digest"] == digest
                && body["prior"] == state.digest
                && matches!(body["schema"].as_u64(), Some(1..=11)),
            "invalid event"
        );
        let schema = if matches!(body["schema"].as_u64(), Some(7..=11)) {
            &body["format"]
        } else {
            &body["schema"]
        };
        ensure!(
            matches!(schema.as_u64(), Some(1..=6)),
            "invalid event format"
        );
        let before_claim = matches!(body["op"].as_str(), Some("next" | "_defer"));
        if *schema == 3 && before_claim {
            state.adapt(&body["analysis"])?;
        }
        if *schema != 1 && body["op"] == "next" {
            state.replay_choice = Some(
                body["selected"]
                    .as_str()
                    .ok_or_else(|| anyhow::anyhow!("missing scheduling decision"))?
                    .to_string(),
            );
        }
        if *schema == 6 && body.get("analysis").is_some() {
            state.adapt(&body["analysis"])?;
        }
        let registry_edit = matches!(body["op"].as_str(), Some("patch" | "revise"));
        let now = if *schema == 6 || *schema == 4 || *schema == 5 && !registry_edit {
            body["issued"]
                .as_u64()
                .ok_or_else(|| anyhow::anyhow!("missing reservation time"))?
        } else {
            0
        };
        state.legacy_registry_reset = registry_edit && *schema != 5;
        state.grant_machine = body["machine"].as_str().map(str::to_owned);
        state.apply_at(body["op"].as_str().unwrap_or(""), &body["args"], now)?;
        if let Some(p) = body.get("point") {
            state.restore_point(p)?;
        }
        state.schema = body["schema"].as_u64().unwrap();
        state.grant_machine = None;
        state.legacy_registry_reset = false;
        if *schema == 5 && body["op"] == "claim" {
            state.bind_assignment(&body["args"])?;
        }
        if matches!(schema.as_u64(), Some(4 | 5)) && body.get("analysis").is_some()
            || *schema == 3 && !before_claim
        {
            state.adapt(&body["analysis"])?;
        }
        ensure!(state.revision == n, "duplicate event");
        if let Some(until) = body["lease_until"].as_u64() {
            state.lease_until = Some(until);
        }
        state.digest = digest;
    }
    Ok((state, fingerprint))
}

fn exchange(
    state: &State,
    base: &Path,
    dir: &Path,
    cache: &Path,
    args: &Value,
    export: bool,
) -> Result<Value> {
    let source = if export { args } else { &args["report"] };
    let revision = source["base_revision"]
        .as_u64()
        .and_then(|r| usize::try_from(r).ok())
        .ok_or_else(|| anyhow::anyhow!("missing base_revision"))?;
    let ancestor = load_prefix(dir, cache, Some(revision))?.0;
    state.exchange(base, &ancestor, args, export)
}

pub fn run(op: &str, args: &Value) -> Result<Value> {
    run_controlled(op, args, None)
}

fn acquire(file: &File, shared: bool, control: Option<&crate::mcp::Control>) -> Result<()> {
    loop {
        if let Some(c) = control {
            c.check()?;
        }
        let result = if shared {
            fs2::FileExt::try_lock_shared(file)
        } else {
            fs2::FileExt::try_lock_exclusive(file)
        };
        match result {
            Ok(()) => return Ok(()),
            Err(e)
                if e.kind() == std::io::ErrorKind::WouldBlock
                    || e.raw_os_error() == fs2::lock_contended_error().raw_os_error() =>
            {
                std::thread::sleep(std::time::Duration::from_millis(10))
            }
            Err(e) => return Err(e.into()),
        }
    }
}

pub(crate) fn run_controlled(
    op: &str,
    args: &Value,
    control: Option<&crate::mcp::Control>,
) -> Result<Value> {
    crate::daemon::dispatch(op, args, control)
}

pub(crate) fn run_embedded(
    op: &str,
    args: &Value,
    control: Option<&crate::mcp::Control>,
) -> Result<Value> {
    if let Some(c) = control {
        c.check()?;
    }
    ensure!(!op.starts_with('_'), "reserved operation");
    ensure!(
        args.is_object() || args.is_null(),
        "expected object arguments"
    );
    // Measurements are transport-only. Never write them to receipts or journals.
    let mut input_without_metrics = Cow::Borrowed(args);
    if op == "handoff" && args.get("measurements").is_some() {
        ensure!(
            crate::telemetry::valid_measurements(&args["measurements"]),
            "invalid handoff measurement fields"
        );
        input_without_metrics
            .to_mut()
            .as_object_mut()
            .unwrap()
            .remove("measurements");
    }
    let args = input_without_metrics.as_ref();
    if op == "combine" {
        return crate::combine::combine(args);
    }
    if op == "draft" {
        return State::draft(args);
    }
    if op == "validate" {
        let mut preview = State::default();
        let mut proposal = args.clone();
        proposal["revision"] = json!(0);
        preview.apply("plan", &proposal)?;
        return preview.summary();
    }
    let read_only = matches!(
        op,
        "intentions"
            | "recovery"
            | "preflight"
            | "roadmap"
            | "export-plan"
            | "changes"
            | "review-work"
    ) || op == "merge-preview"
        || matches!(
            op,
            "health"
                | "resume"
                | "preview"
                | "batch"
                | "audit"
                | "queue"
                | "status"
                | "context"
                | "decisions"
                | "projects"
                | "sync-export"
                | "sync-preview"
                | "migration-status"
                | "migration-preview"
                | "capabilities"
                | "proof-export"
                | "knowledge"
                | "recalculate"
                | "optimize"
                | "impact"
                | "simulate"
        );
    let cwd = std::env::current_dir()?.canonicalize()?;
    let base_path = crate::workspace_gate::current_root()?;
    let base = base_path.as_path();
    if op == "versioning" {
        return Ok(versioning());
    }
    if op == "git-changes" {
        return crate::gitops::changes(base);
    }
    if op == "artifacts" {
        let _lease = if args["action"] == "register" {
            let root = base.join(".salem");
            match fs::create_dir(&root) {
                Ok(()) => (),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
                Err(e) => return Err(e.into()),
            }
            check_dir(&root)?;
            Some(crate::workspace_gate::shared(&root)?)
        } else {
            None
        };
        if args["action"] == "register" {
            if let Some(c) = control {
                c.commit()?;
            }
        }
        return crate::artifacts::run(base, args);
    }
    if op == "sync" {
        anyhow::bail!("Git publishing removed. Run salem versioning for recovery options");
    }
    if op == "detect" {
        return Ok(crate::import::detect(base));
    }
    if op == "migrate" {
        return crate::import::preview(base, args);
    }
    let imported;
    let (op, args) = if op == "import" {
        let preview = crate::import::preview(base, args)?;
        ensure!(
            args["digest"] == preview["digest"],
            "source differs from reviewed preview"
        );
        let digest = preview["digest"].as_str().unwrap();
        imported = json!({"revision":args["revision"],"plan_id":args.get("plan_id").and_then(Value::as_str).unwrap_or("default"),
            "operation_id":format!("import-{}-{digest}",args["revision"]),
            "import_digest":digest,"tasks":preview["tasks"]});
        ("plan", &imported)
    } else {
        (op, args)
    };
    let path = base.join(".salem");
    let root = path.as_path();
    let id = args
        .get("plan_id")
        .map(|x| x.as_str().unwrap_or(""))
        .unwrap_or("default");
    ensure!(
        !id.is_empty()
            && id.len() <= 80
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b)),
        "invalid plan_id"
    );
    if op == "intentions" && args["profile"] == json!({"action":"catalog"}) {
        return State::default().intentions(base, args);
    }
    let cache = root.join("cache").join(format!("{id}.sqlite3"));
    let dir = if id == "default" {
        root.join("events")
    } else {
        root.join(format!("events-{id}"))
    };
    let mut input = Cow::Borrowed(args);
    if op == "plan" && input.get("policy").is_none() {
        let config = root.join("config.toml");
        if let Ok(meta) = config.symlink_metadata() {
            ensure!(meta.is_file(), "invalid project config");
            let settings: toml::Value = toml::from_str(&fs::read_to_string(config)?)?;
            if let Some(policy) = settings.get("policy") {
                input.to_mut()["policy"] = json!(policy
                    .as_str()
                    .ok_or_else(|| anyhow::anyhow!("expected policy string"))?);
            }
        }
    }
    let args = input.as_ref();
    if !root.try_exists()? {
        ensure!(fs::symlink_metadata(root).is_err(), "unsafe root");
        if op == "health" {
            return crate::workflow::health(&State::default(), base);
        }
        if op == "status" {
            return State::default().summary();
        }
        ensure!(op == "plan", "no plan in current directory");
        State::default().apply(op, args)?;
        fs::create_dir(root)?;
    }
    check_dir(root)?;
    // Coordinate embedded clients and daemon workers with update handoffs.
    let _update_lease = if read_only {
        None
    } else {
        Some(crate::workspace_gate::shared(root)?)
    };

    #[cfg(not(windows))]
    let lock = File::open(root)?;
    #[cfg(windows)]
    let lock = {
        // LockFileEx needs a regular file. Keep one stable handle target for
        // all plans and never follow an existing reparse point.
        use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
        let handle = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .custom_flags(0x0020_0000)
            .open(root.join("coordinator.lock"))?;
        let meta = handle.metadata()?;
        ensure!(
            meta.is_file() && meta.file_attributes() & 0x400 == 0,
            "unsafe lock"
        );
        handle
    };
    if read_only {
        acquire(&lock, true, control)?;
        if !dir.try_exists()? && op == "health" {
            return crate::workflow::health(&State::default(), base);
        }
        if !dir.try_exists()? && op == "status" {
            return State::default().summary();
        }
        check_dir(&dir)?;
        let state = load(&dir, &cache)?.0;
        match op {
            "migration-status" | "migration-preview" => return migration::info(root, id, &state),
            "intentions" => return state.intentions(base, args),
            "recovery" => return state.recovery(base),
            "preflight" => return state.preflight(base, args, false),
            "roadmap" => return state.roadmap(base, args),
            "capabilities" => return Ok(state.capabilities()),
            "proof-export" => return state.proof(base, args, op),
            "knowledge" => return state.knowledge(args),
            "recalculate" => return state.recalculate(base, args),
            "optimize" => return state.optimize(args),
            _ => {}
        }
        if matches!(op, "sync-export" | "sync-preview") {
            return exchange(&state, base, &dir, &cache, args, op == "sync-export");
        }
        let mut routed = Cow::Borrowed(args);
        if matches!(op, "batch" | "status" | "health" | "projects") {
            if let Some(p) = state.selector(base, &cwd, args)? {
                routed.to_mut()["project"] = json!(p);
            }
        }
        let args = routed.as_ref();
        if op == "projects" || (matches!(op, "health" | "status") && state.mapped()) {
            let mut view = if op == "health" {
                crate::workflow::health(&state, base)?
            } else {
                state.summary()?
            };
            if op == "projects" {
                view = json!({"revision":state.revision,"projects":view["projects"],"claims":view["claims"],"needs_review":view["needs_review"]});
            }
            if let Some(name) = args["project"].as_str().filter(|s| *s != "*") {
                view["selected_project"] = json!(name);
                view["project_status"] = view["projects"][name].clone();
            }
            return Ok(view);
        }
        if op == "health" {
            return crate::workflow::health(&state, base);
        }
        if op == "resume" {
            return crate::workflow::resume(&state, base, args);
        }
        if op == "batch" || (op == "simulate" && args.get("waves").is_some()) {
            let stale = state.audit(base)?;
            ensure!(
                stale["stale"] == json!([]),
                "stale verification evidence, audit and invalidate before forecasting"
            );
        }
        if op == "export-plan" {
            return Ok(state.export_plan());
        }
        if op == "changes" {
            let mut report = state.observe(base, true, state.active_id().as_deref())?;
            report.as_object_mut().unwrap().remove("stamps");
            report.as_object_mut().unwrap().remove("inventory");
            report["revision"] = json!(state.revision);
            return Ok(report);
        }
        if op == "review-work" {
            return crate::gitops::review(base, &state, args);
        }
        if op == "merge-preview" {
            return state.reimport(&crate::import::preview(base, args)?, args);
        }
        if op == "context" {
            return state.compile(base, args);
        }
        if op == "decisions" {
            return state.decision_lookup(args);
        }
        if op == "audit" {
            return state.audit(base);
        }
        return state.inspect(op, args);
    }
    acquire(&lock, false, control)?;
    if op == "plan" && !dir.try_exists()? {
        State::default().apply(op, args)?;
        fs::create_dir(&dir)?;
    }
    check_dir(&dir)?;
    let (mut state, mut fingerprint) = load(&dir, &cache)?;
    if op == "migration-rollback" {
        return migration::rollback(root, id, &dir, &state, args);
    }
    let before = state.revision;
    if before > 0 && state.schema < 8 {
        migration::prepare(root, id, &dir, &state)?;
    }
    let evidence;
    let (op, args) = if matches!(op, "attest" | "proof-import") {
        evidence = state.proof(base, args, op)?;
        ("_proof", &evidence)
    } else {
        (op, args)
    };
    let imported_report;
    let (op, args) = if op == "sync-apply" {
        let preview = exchange(&state, base, &dir, &cache, args, false)?;
        ensure!(
            args["revision"] == before && args["review"] == preview["review"],
            "stale review, run sync-preview"
        );
        ensure!(
            preview["conflicts"] == json!([]),
            "offline conflicts, run sync-preview"
        );
        imported_report = json!({"revision":before,"id":preview["id"],"evidence":preview["evidence"],"report":args["report"],"review":args["review"]});
        ("_report", &imported_report)
    } else {
        (op, args)
    };

    let mut routed = Cow::Borrowed(args);
    let mut op = op;
    let mut scoped = false;
    if matches!(op, "start" | "wave" | "next") {
        if let Some(p) = state.selector(base, &cwd, args)? {
            routed.to_mut()["project"] = json!(p);
        }
        scoped =
            routed["project"].as_str().is_some_and(|p| p != "*") || args.get("phase").is_some();
        if scoped && op == "start" {
            op = "wave";
            routed.to_mut()["limit"] = json!(1);
        }
    }
    let args = routed.as_ref();
    let everyday = matches!(op, "start" | "wave" | "finish" | "progress");
    let starting = op == "start";
    let wave = op == "wave";
    let mut request = Cow::Borrowed(args);
    let mut receipt_key = None;
    if everyday {
        if args.get("operation_id").is_some() {
            let rev = args["revision"]
                .as_u64()
                .ok_or_else(|| anyhow::anyhow!("revision required with operation_id"))?;
            let key = hash(&json!([op, args]));
            if rev < before as u64 {
                let event =
                    crate::strict::parse(&fs::read(dir.join(format!("{:08}.json", rev + 1)))?)?;
                if event["body"]["request_key"] == key {
                    let mut reply = event["body"]["receipt"].clone();
                    reply["replayed"] = json!(true);
                    reply["current_revision"] = json!(before);
                    return Ok(reply);
                }
                anyhow::bail!("revision mismatch");
            }
            receipt_key = Some(key);
        }
        if (starting || wave) && args.get("revision").is_none() {
            request.to_mut()["revision"] = json!(before);
        }
        ensure!(request["revision"] == before, "revision mismatch");
        if starting || wave {
            if state.active_id().is_some() {
                ensure!(!wave, "work already active");
                return crate::workflow::resume(&state, base, args);
            }
            ensure!(
                !state.has_claims() || (scoped && state.mapped()),
                "resume or finish reserved work"
            );
            let health = crate::workflow::health(&state, base)?;
            if !(health["health"] == "ready"
                || health["health"] == "review_needed"
                || scoped && state.mapped() && health["health"] == "active")
                || health["health"] == "review_needed"
                    && (wave
                        || health.get("affected").is_none()
                            && health["snapshot"]["ready"] == json!([]))
            {
                return Ok(health);
            }
            if wave {
                ensure!(
                    args.get("lease_seconds")
                        .is_none_or(|v| v.as_u64().is_some_and(|n| (1..=86400).contains(&n))),
                    "invalid lease"
                );
                ensure!(
                    args.get("worker").is_none_or(Value::is_string),
                    "invalid worker"
                );
                let batch = state.inspect("batch", &request)?;
                let ids = batch["ids"].as_array().unwrap();
                if ids.is_empty() {
                    return Ok(
                        json!({"revision":before,"assignments":[],"reasons":batch["reasons"],"required_action":"inspect prerequisites and file scopes"}),
                    );
                }
                let owner = request
                    .get("worker")
                    .and_then(Value::as_str)
                    .unwrap_or("worker");
                ensure!(!owner.trim().is_empty(), "missing worker");
                request.to_mut()["grants"] = Value::Array(ids.iter().enumerate().map(|(i, id)| json!({"id":id,"worker":format!("{}-{}",owner,i+1),"lease_seconds":args.get("lease_seconds").cloned().unwrap_or(json!(1800))})).collect());
            }
        }
    }
    let args = request.as_ref();
    let op = if starting {
        "next"
    } else if wave {
        "_wave"
    } else {
        op
    };
    let incoming;
    let (op, args) = if op == "reimport" {
        let upstream = crate::import::preview(base, args)?;
        ensure!(
            upstream["digest"] == args["digest"],
            "source changed since preview"
        );
        let result = state.reimport(&upstream, args)?;
        ensure!(result["mapping_required"] != true, "mapping required");
        ensure!(args["revision"] == result["revision"], "revision mismatch");
        if let Some(review) = result.get("review") {
            ensure!(
                review == &args["review"],
                "mapping changed or missing review, run merge-preview"
            );
        }
        ensure!(
            result["conflicts"] == json!([]),
            "conflicting migration; inspect merge-preview"
        );
        if result["unchanged"] == true {
            return state.summary();
        }
        incoming = json!({"revision":args["revision"],"tasks":result["tasks"],"baseline":result["baseline"]});
        ("_merged", &incoming)
    } else {
        (op, args)
    };
    let git_claim = op == "claim" && args.get("base").is_some();
    if git_claim {
        ensure!(
            args["base"] == crate::gitops::coordinator(base, &state)?,
            "coordinator HEAD changed"
        );
    }
    // Review under the coordinator lock. The journal stores the accepted commit
    // and grant revision, so replay never needs a checkout or a worker process.
    let mut submission = None;
    if matches!(op, "complete" | "finish") {
        if let Some(assigned) = args["id"].as_str().and_then(|id| state.assignment_base(id)) {
            submission = Some(crate::gitops::submission(base, &state, args, assigned)?);
        } else {
            ensure!(
                args.get("assignment_revision").is_none() && args.get("commit").is_none(),
                "no Git assignment"
            );
        }
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_secs();
    if let Some(until) = state.lease_until {
        if op == "takeover" {
            ensure!(now >= until, "lease is still valid");
        } else if matches!(
            op,
            "next"
                | "checkpoint"
                | "progress"
                | "finish"
                | "complete"
                | "block"
                | "intent"
                | "reconcile"
        ) {
            ensure!(now < until, "lease expired; reconcile and take over");
        }
    }
    if op == "isolate" {
        ensure!(!state.has_claims(), "finish reservations before isolation");
        return crate::gitops::isolate(base, &state, args);
    }
    if state.has_claims() && op == "next" {
        anyhow::bail!("use claim for parallel work, or finish existing reservations");
    }
    let parallel = state.has_claims() || op == "claim" || wave;
    let active = state.target(args);
    let mut analysis = Value::Null;
    let mut op = op;
    if matches!(op, "claim" | "_wave" | "takeover") {
        state.grant_machine = Some(crate::model::capabilities::machine());
        if op != "_wave" {
            state.can_execute(args["id"].as_str().or(active.as_deref()).unwrap_or(""))?;
        }
    }
    if op == "claim" && args["revision"] == before {
        let observed = state.observe(base, true, None)?;
        ensure!(
            !observed["affected"]
                .as_array()
                .unwrap()
                .contains(&args["id"]),
            "task inputs changed, refresh before claiming"
        );
    }
    if op == "next" && active.is_none() && args["revision"] == before {
        let external = state.observe(base, true, None)?;
        if external["stamps"] != json!({}) {
            state.adapt(&external)?;
            if state.must_defer() {
                op = "_defer";
            }
            analysis = external;
        }
    }
    if matches!(op, "next" | "claim" | "_wave") {
        ensure!(
            state.audit(base)?["stale"] == json!([]),
            "stale verification evidence, audit then invalidate affected work"
        );
    }
    if matches!(op, "check" | "verify" | "complete" | "finish" | "_report") {
        if let Some(key) = args["id"].as_str().or(active.as_deref()) {
            if matches!(op, "verify" | "check") {
                state.require_current(base, key)?;
            }
            state.guard(op, key, base)?;
        }
    }
    if matches!(op, "check" | "verify" | "complete" | "finish") {
        state.enforce(
            base,
            args,
            if parallel && matches!(op, "complete" | "finish") {
                "verify"
            } else if op == "finish" {
                "complete"
            } else {
                op
            },
        )?;
    }
    if op == "handoff" {
        state.validate_recipe(base, args)?;
    }
    let checked;
    let (op, args) = if op == "check" {
        state.require_handoffs(args["id"].as_str().unwrap_or_default())?;
        let Some(result) = state.check(base, args)? else {
            return state.summary();
        };
        checked = result;
        ("_checked", &checked)
    } else {
        (op, args)
    };
    if matches!(op, "next" | "checkpoint" | "complete") {
        if let Some(id) = active.as_deref() {
            state.can_execute(id)?;
        }
    }
    if scoped && op == "next" {
        let selected = state.scoped_next(args)?;
        if state.active_id().is_none() {
            state.replay_choice = Some(selected);
        }
    }
    let mut delivery = Cow::Borrowed(args);
    if op == "release-record" && args["revision"] == before {
        let mut future = state.clone();
        future.revision += 1;
        let report = future.roadmap(base, args)?;
        let snapshot = &report["releases"][0];
        ensure!(
            args["action"] != "published" || snapshot["status"] == "ready",
            "release is not ready"
        );
        delivery.to_mut()["snapshot"] = snapshot.clone();
    }
    if op == "intention" && args["action"] == "validate" && args["method"] == "profile_v1" {
        let task = args["task"].as_str().context("profile task required")?;
        let request =
            json!({"key":args["key"],"task":task,"profile":{"observation":args["observation"]}});
        let preview = state.intentions(base, &request)?;
        if args["outcome"] == "passed" {
            ensure!(
                preview["comparison"]["passed"] == true,
                "unresolved profile drift or missing evidence"
            );
        }
        delivery.to_mut()["profile_source"] = json!(state.source_key(base, task)?);
    }
    let args = delivery.as_ref();
    state.apply_at(op, args, now)?;
    if op == "intention"
        && args["action"] == "validate"
        && matches!(args["method"].as_str(), Some("design_v1" | "profile_v1"))
        && args["outcome"] == "passed"
    {
        let task = args["task"].as_str().context("design task required")?;
        let key = args["key"].as_str().context("design key required")?;
        let result = state.fidelity(base, task);
        let requirement = &result["requirements"][key];
        ensure!(
            requirement["valid"] == true
                && requirement["missing"] == json!([])
                && result["conflict"] == false,
            "unresolved intent drift, stale observation or missing reference"
        );
    }
    if !state.intentions_empty() && state.revision != before {
        if matches!(op, "verify" | "_checked") {
            let id = args["id"].as_str().context("missing task")?;
            ensure!(
                state.fidelity(base, id)["passed"] == true,
                "fidelity exception expired"
            );
        }
        if matches!(
            op,
            "next" | "claim" | "_wave" | "checkpoint" | "progress" | "finish" | "complete"
        ) {
            for id in args["grants"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|g| g["id"].as_str())
                .chain(args["id"].as_str())
                .chain(active.as_deref())
                .chain(state.active_id().as_deref())
            {
                ensure!(!state.contradiction(id), "intention conflict at commit");
            }
        }
    }
    let point = if state.revision != before {
        state.bind_point(base, op, args, active.as_deref())?
    } else {
        Value::Null
    };
    if git_claim && state.revision != before {
        state.bind_assignment(args)?;
    }
    if state.revision != before
        && matches!(
            op,
            "plan"
                | "_report"
                | "complete"
                | "finish"
                | "refresh"
                | "patch"
                | "revise"
                | "_merged"
                | "block"
        )
    {
        let scan = matches!(op, "_report" | "complete" | "finish" | "refresh" | "block");
        let delta = state.observe(
            base,
            scan,
            if op == "_report" {
                args["id"].as_str()
            } else if matches!(op, "complete" | "finish") {
                active.as_deref()
            } else {
                None
            },
        )?;
        if delta["stamps"] != json!({}) || matches!(op, "patch" | "revise" | "_merged") {
            state.adapt(&delta)?;
            analysis = delta;
        }
    }
    if state.revision != before
        && !parallel
        && matches!(op, "next" | "checkpoint" | "progress" | "takeover")
        && args.get("lease_seconds").is_some()
    {
        let ttl = args["lease_seconds"].as_u64().unwrap_or(0);
        ensure!(
            (1..=86400).contains(&ttl) && args["worker"].is_string(),
            "lease requires a worker and 1..86400 seconds"
        );
        state.lease_until = Some(now + ttl);
    }
    let mut result = state.summary()?;
    if matches!(op, "intent" | "reconcile") {
        result["effect"] = state.effect_receipt(op, args, state.revision != before)?;
    }
    if let Some(review) = submission {
        result["submission"] = review;
    }
    if matches!(op, "complete" | "finish") && state.revision != before {
        if let Some(id) = &active {
            result["linked_tasks"] = state.linked(id)?;
        }
    }
    if op == "plan" {
        result["versioning"] = versioning();
    }
    if !analysis.is_null()
        && (analysis["changes"] != json!([]) || analysis.get("unassigned").is_some())
    {
        let object = analysis.as_object_mut().unwrap();
        let stamps = object.remove("stamps");
        let inventory = object.remove("inventory");
        result["replan"] = analysis.clone();
        let object = analysis.as_object_mut().unwrap();
        if let Some(stamps) = stamps {
            object.insert("stamps".into(), stamps);
        }
        if let Some(inventory) = inventory {
            object.insert("inventory".into(), inventory);
        }
    }
    let selected = result["active"]["id"].clone();
    if everyday {
        result = crate::workflow::reply(&state, base, op, args, active.as_deref(), result)?;
    }
    if state.revision != before {
        let mut body = json!({"schema":2,"selected":selected,"lease_until":state.lease_until,"prior":state.digest,"op":op,"args":args});
        if !analysis.is_null() {
            body["schema"] = json!(3);
            body["analysis"] = analysis;
        }
        if parallel || op == "handoff" {
            body["schema"] = json!(4);
            body["issued"] = json!(now);
        }
        if git_claim || matches!(op, "patch" | "revise") && args.get("registry").is_some() {
            body["schema"] = json!(5);
        }
        if wave {
            body["schema"] = json!(6);
        }
        if let Some(key) = receipt_key {
            body["request_key"] = json!(key);
            let snapshot = result
                .as_object_mut()
                .and_then(|object| object.remove("snapshot"));
            body["receipt"] = result.clone();
            if let Some(snapshot) = snapshot {
                result["snapshot"] = snapshot;
            }
        }
        if let Some(host) = &state.grant_machine {
            body["machine"] = json!(host);
        }
        body["format"] = body["schema"].clone();
        // Older readers must never silently discard a release contract.
        if !point.is_null() {
            body["point"] = point;
        }
        state.schema = if state.schema >= 11 || op == "intention" {
            11
        } else if body.get("point").is_some() || state.schema >= 10 || op == "handoff" {
            10
        } else if state.schema >= 9
            || matches!(op, "release-set" | "release-record")
            || (op == "plan" && args.get("releases").is_some())
        {
            9
        } else {
            8
        };
        body["schema"] = json!(state.schema);
        let event = json!({"digest":hash(&body),"body":body});
        let path = dir.join(format!("{:08}.json", state.revision));
        if let Some(c) = control {
            c.commit()?;
        }
        let bytes = format!("{event}\n");
        publish(&dir, &path, bytes.as_bytes())?;
        fingerprint.update(blake3::hash(bytes.as_bytes()).as_bytes());
        state.digest = hash(&body);
        lock.sync_all()?;
    }
    if let Err(error) = crate::cache::save(&cache, fingerprint.finalize().to_hex().as_str(), &state)
    {
        eprintln!("cache skipped: {error}");
    }
    Ok(result)
}

// A stale scratch file may belong to an interrupted writer whose PID was reused.
// Never open or remove one that we did not create.
fn publish(dir: &Path, path: &Path, bytes: &[u8]) -> Result<()> {
    for attempt in 0..128 {
        let tmp = dir.join(format!(".{}.{attempt}.tmp", std::process::id()));
        let mut out = match OpenOptions::new().write(true).create_new(true).open(&tmp) {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.into()),
        };
        let write = out
            .write_all(bytes)
            .and_then(|_| out.sync_all())
            .and_then(|_| fs::hard_link(&tmp, path));
        drop(out);
        let cleanup = fs::remove_file(&tmp);
        write?;
        // Windows has no portable directory fsync. The file was flushed
        // before the atomic no-replace link above.
        #[cfg(not(windows))]
        File::open(dir)?.sync_all()?;
        if let Err(e) = cleanup {
            eprintln!("journal committed, temporary file retained: {e}");
        }
        return Ok(());
    }
    anyhow::bail!("journal scratch names exhausted; inspect temporary files")
}

fn versioning() -> Value {
    json!({
        "local":"Keep .salem/ private for personal progress. Ignore it in your VCS and back it up separately.",
        "plan":"Use salem export-plan to share reviewed task contracts without checkpoints or execution evidence. Import via salem plan in a fresh workspace.",
        "journal":"Share .salem/events/ or .salem/events-PLAN_ID/ with matching source files for exact resume. Review notes and paths for secrets. Use one writer per plan and never merge divergent event files.",
        "exclude":"Exclude .salem/cache/ and private trust profiles. Share .salem/config.toml only for reviewed team defaults.",
        "automatic_vcs_changes":false
    })
}
