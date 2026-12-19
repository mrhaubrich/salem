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

fn load(dir: &Path) -> Result<State> {
    let mut state = State::default();
    let mut paths = Vec::new();
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.extension().is_some_and(|e| e == "json") {
            paths.push(path);
        }
    }
    paths.sort();
    for path in paths {
        let n = state.revision + 1;
        ensure!(
            path == dir.join(format!("{n:08}.json")),
            "gap or conflict in journal"
        );
        ensure!(fs::symlink_metadata(&path)?.is_file(), "unsafe event");
        let v: Value = serde_json::from_slice(&fs::read(path)?)?;
        let body = &v["body"];
        let digest = hash(body);
        ensure!(
            v["digest"] == digest && body["prior"] == state.digest && body["schema"] == 1,
            "invalid event"
        );
        state.apply(body["op"].as_str().unwrap_or(""), &body["args"])?;
        ensure!(state.revision == n, "duplicate event");
        state.digest = digest;
    }
    Ok(state)
}

pub fn run(op: &str, args: &Value) -> Result<Value> {
    if op == "validate" {
        let mut preview = State::default();
        preview.apply("plan", &json!({"revision":0,"tasks":args["tasks"]}))?;
        return preview.summary();
    }
    let read_only = matches!(op, "status" | "context" | "impact" | "simulate");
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
    let path = base.join(".salem");
    let root = path.as_path();
    let dir = root.join("events");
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
    if op == "plan" && !dir.try_exists()? {
        fs::create_dir(&dir)?;
    }
    check_dir(&dir)?;
    let lock = File::open(root)?;
    if read_only {
        fs2::FileExt::lock_shared(&lock)?;
        return load(&dir)?.inspect(op, args);
    }
    fs2::FileExt::lock_exclusive(&lock)?;
    let mut state = load(&dir)?;
    let before = state.revision;
    state.apply(op, args)?;
    let result = state.summary()?;
    if state.revision != before {
        let body = json!({"schema":1,"prior":state.digest,"op":op,"args":args});
        let event = json!({"digest":hash(&body),"body":body});
        let path = dir.join(format!("{:08}.json", state.revision));
        let tmp = dir.join(format!(".{}.tmp", std::process::id()));
        let mut out = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        writeln!(out, "{event}")?;
        out.sync_all()?;
        fs::hard_link(&tmp, path)?;
        fs::remove_file(tmp)?;
        File::open(&dir)?.sync_all()?;
        lock.sync_all()?;
    }
    Ok(result)
}
