use crate::model::State;
use anyhow::{ensure, Result};
use serde_json::{json, Value};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::Path;

fn check_dir(p: &Path) -> Result<()> {
    let info = fs::symlink_metadata(p)?;
    ensure!(info.is_dir(), "expected directory without symlinks");
    Ok(())
}

fn hash(v: &Value) -> String {
    blake3::hash(v.to_string().as_bytes()).to_hex().to_string()
}

fn load(dir: &Path, cache: &Path) -> Result<(State, blake3::Hasher)> {
    let mut state = State::default();
    let mut paths = Vec::new();
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.extension().is_some_and(|e| e == "json") {
            paths.push(path);
        }
    }
    paths.sort();
    let mut fingerprint = blake3::Hasher::new();
    fingerprint.update(b"salem/cache/4");
    let mut snapshot = if cache
        .parent()
        .unwrap()
        .symlink_metadata()
        .is_ok_and(|m| m.is_dir())
    {
        crate::cache::load(cache).ok()
    } else {
        None
    };
    let mut records = Vec::new();
    for (index, path) in paths.into_iter().enumerate() {
        ensure!(
            path == dir.join(format!("{:08}.json", index + 1))
                && path.symlink_metadata()?.is_file(),
            "invalid journal path"
        );
        let bytes = fs::read(&path)?;
        fingerprint.update(blake3::hash(&bytes).as_bytes());
        records.push((path, bytes));
        // Only reuse a snapshot after hashing its entire journal prefix.
        if snapshot.as_ref().is_some_and(|(key, hit)| {
            hit.revision == index + 1 && fingerprint.finalize().to_hex().as_str() == key
        }) {
            state = snapshot.take().unwrap().1;
            records.clear();
        }
    }
    for (path, bytes) in records {
        let n = state.revision + 1;
        ensure!(
            path == dir.join(format!("{n:08}.json")),
            "gap or conflict in journal"
        );
        ensure!(fs::symlink_metadata(&path)?.is_file(), "unsafe event");
        let v: Value = crate::strict::parse(&bytes)?;
        let body = &v["body"];
        let digest = hash(body);
        ensure!(
            v["digest"] == digest
                && body["prior"] == state.digest
                && matches!(body["schema"].as_u64(), Some(1 | 2)),
            "invalid event"
        );
        if body["schema"] == 2 && body["op"] == "next" {
            state.replay_choice = Some(
                body["selected"]
                    .as_str()
                    .ok_or_else(|| anyhow::anyhow!("missing scheduling decision"))?
                    .to_string(),
            );
        }
        state.apply(body["op"].as_str().unwrap_or(""), &body["args"])?;
        ensure!(state.revision == n, "duplicate event");
        if let Some(until) = body["lease_until"].as_u64() {
            state.lease_until = Some(until);
        }
        state.digest = digest;
    }
    Ok((state, fingerprint))
}

pub fn run(op: &str, args: &Value) -> Result<Value> {
    ensure!(!op.starts_with('_'), "reserved operation");
    ensure!(
        args.is_object() || args.is_null(),
        "expected object arguments"
    );
    if op == "validate" {
        let mut preview = State::default();
        let mut proposal = args.clone();
        proposal["revision"] = json!(0);
        preview.apply("plan", &proposal)?;
        return preview.summary();
    }
    let read_only = op == "merge-preview"
        || matches!(
            op,
            "batch" | "audit" | "queue" | "status" | "context" | "impact" | "simulate"
        );
    let cwd = std::env::current_dir()?;
    let base = cwd
        .ancestors()
        .find(|p| {
            p.join(".salem").symlink_metadata().is_ok() || p.join(".git").symlink_metadata().is_ok()
        })
        .unwrap_or(&cwd);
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
    if op == "sync" {
        return crate::gitops::sync(base, id, args);
    }
    let cache = root.join("cache").join(format!("{id}.sqlite3"));
    let dir = if id == "default" {
        root.join("events")
    } else {
        root.join(format!("events-{id}"))
    };
    let mut input = args.clone();
    if op == "plan" && input.get("policy").is_none() {
        let config = root.join("config.toml");
        if let Ok(meta) = config.symlink_metadata() {
            ensure!(meta.is_file(), "invalid project config");
            let settings: toml::Value = toml::from_str(&fs::read_to_string(config)?)?;
            if let Some(policy) = settings.get("policy") {
                input["policy"] = json!(policy
                    .as_str()
                    .ok_or_else(|| anyhow::anyhow!("expected policy string"))?);
            }
        }
    }
    let args = &input;
    if !root.try_exists()? {
        ensure!(fs::symlink_metadata(root).is_err(), "unsafe root");
        if op == "status" {
            return State::default().summary();
        }
        ensure!(op == "plan", "no plan in current directory");
        State::default().apply(op, args)?;
        fs::create_dir(root)?;
    }
    check_dir(root)?;

    let lock = File::open(root)?;
    if read_only {
        fs2::FileExt::lock_shared(&lock)?;
        if !dir.try_exists()? && op == "status" {
            return State::default().summary();
        }
        check_dir(&dir)?;
        let state = load(&dir, &cache)?.0;
        if op == "merge-preview" {
            return state.reimport(&crate::import::preview(base, args)?);
        }
        if op == "context" {
            return state.compile(base, args);
        }
        if op == "audit" {
            return state.audit(base);
        }
        return state.inspect(op, args);
    }
    fs2::FileExt::lock_exclusive(&lock)?;
    if op == "plan" && !dir.try_exists()? {
        State::default().apply(op, args)?;
        fs::create_dir(&dir)?;
    }
    check_dir(&dir)?;
    let (mut state, mut fingerprint) = load(&dir, &cache)?;
    let before = state.revision;
    let incoming;
    let (op, args) = if op == "reimport" {
        let upstream = crate::import::preview(base, args)?;
        ensure!(
            upstream["digest"] == args["digest"],
            "source changed since preview"
        );
        let result = state.reimport(&upstream)?;
        ensure!(
            result["conflicts"] == json!([]),
            "conflicting migration; inspect merge-preview"
        );
        incoming = json!({"revision":args["revision"],"tasks":result["tasks"],"baseline":upstream["tasks"]});
        ("_merged", &incoming)
    } else {
        (op, args)
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_secs();
    if let Some(until) = state.lease_until {
        if op == "takeover" {
            ensure!(now >= until, "lease is still valid");
        } else if matches!(
            op,
            "next" | "checkpoint" | "complete" | "block" | "intent" | "reconcile"
        ) {
            ensure!(now < until, "lease expired; reconcile and take over");
        }
    }
    if op == "isolate" {
        return crate::gitops::isolate(base, &state, args);
    }
    if op == "handoff" {
        return crate::handoff::create(base, &dir, id, args, &state);
    }
    if op == "next" {
        ensure!(
            state.audit(base)?["stale"] == json!([]),
            "stale verification evidence, audit then invalidate affected work"
        );
    }
    if matches!(op, "check" | "verify" | "complete") {
        state.enforce(base, args, op)?;
    }
    let checked;
    let (op, args) = if op == "check" {
        checked = state.check(base, args)?;
        ("_checked", &checked)
    } else {
        (op, args)
    };
    state.apply(op, args)?;
    if state.revision != before
        && matches!(op, "next" | "checkpoint" | "takeover")
        && args.get("lease_seconds").is_some()
    {
        let ttl = args["lease_seconds"].as_u64().unwrap_or(0);
        ensure!(
            (1..=86400).contains(&ttl) && args["worker"].is_string(),
            "lease requires a worker and 1..86400 seconds"
        );
        state.lease_until = Some(now + ttl);
    }
    let result = state.summary()?;
    if state.revision != before {
        let body = json!({"schema":2,"selected":result["active"]["id"],"lease_until":state.lease_until,"prior":state.digest,"op":op,"args":args});
        let event = json!({"digest":hash(&body),"body":body});
        let path = dir.join(format!("{:08}.json", state.revision));
        let tmp = dir.join(format!(".{}.tmp", std::process::id()));
        let mut out = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        let bytes = format!("{event}\n");
        out.write_all(bytes.as_bytes())?;
        fingerprint.update(blake3::hash(bytes.as_bytes()).as_bytes());
        state.digest = hash(&body);
        out.sync_all()?;
        fs::hard_link(&tmp, path)?;
        fs::remove_file(tmp)?;
        File::open(&dir)?.sync_all()?;
        lock.sync_all()?;
    }
    if let Err(error) = crate::cache::save(&cache, fingerprint.finalize().to_hex().as_str(), &state)
    {
        eprintln!("cache skipped: {error}");
    }
    Ok(result)
}
