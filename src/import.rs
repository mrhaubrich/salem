use anyhow::{bail, ensure, Context, Result};
use serde::Deserialize;
use serde_json::{json, Value};
use std::fs;
use std::path::Path;

const FILES: &[&str] = &[
    "backlog.json",
    "TODO.md",
    "PLAN.md",
    "ROADMAP.md",
    "tasks.md",
];
const DIRS: &[&str] = &[
    ".planning",
    ".specify",
    "openspec",
    ".beads",
    ".specweave",
    ".taskmaster",
    "_bmad",
];

#[derive(Deserialize)]
struct Row {
    id: u64,
    phase: String,
    requires: Vec<u64>,
    deliverable: String,
    test: String,
}

pub fn detect(base: &Path) -> Value {
    let sources: Vec<_> = FILES
        .iter()
        .filter(|s| base.join(**s).symlink_metadata().is_ok_and(|m| m.is_file()))
        .collect();
    let candidates: Vec<_> = DIRS
        .iter()
        .filter(|s| base.join(**s).symlink_metadata().is_ok_and(|m| m.is_dir()))
        .collect();
    json!({"sources":sources,"directory_hints":candidates})
}

pub fn preview(base: &Path, args: &Value) -> Result<Value> {
    let source = args["source"].as_str().context("source required")?;
    ensure!(FILES.contains(&source), "unsupported source");
    let path = base.join(source);
    let meta = path.symlink_metadata()?;
    ensure!(
        meta.is_file() && meta.len() <= 2_000_000,
        "expected regular file up to 2 MB"
    );
    let input = fs::read_to_string(path)?;
    let digest = blake3::hash(input.as_bytes()).to_hex().to_string();
    let mut tasks = Vec::new();
    if source == "backlog.json" {
        let rows: Vec<Row> = serde_json::from_str(&input)?;
        for r in rows {
            let deps: Vec<_> = r.requires.iter().map(|n| format!("T{n}")).collect();
            tasks.push(json!({"id":format!("T{}",r.id),"phase":r.phase,
                "requires":deps,"objective":r.deliverable,"acceptance":r.test,
                "steps":["Reconcile existing work and define a failing test","Implement remaining scope","Run acceptance checks"],
                "importance":3,"difficulty":3,"origin":{"source":source,"digest":digest,"key":r.id,"reported_complete":false}}));
        }
    } else {
        let mut fence: Option<&str> = None;
        for (index, line) in input.lines().enumerate() {
            let line = line.trim_start();
            if let Some(tag) = fence {
                if line.starts_with(tag) {
                    fence = None;
                }
                continue;
            }
            if line.starts_with("```") || line.starts_with("~~~") {
                fence = Some(&line[..3]);
                continue;
            }
            let Some(item) = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) else {
                continue;
            };
            let done = item.starts_with("[x] ") || item.starts_with("[X] ");
            if !done && !item.starts_with("[ ] ") {
                continue;
            }
            let objective = item[4..].trim();
            ensure!(
                !objective.is_empty(),
                "empty checkbox on line {}",
                index + 1
            );
            tasks.push(json!({"id":format!("L{}",index+1),"phase":"Imported",
                "requires":[],"objective":objective,"acceptance":"Independent review required before verification",
                "steps":["Confirm scope and acceptance criteria","Reconcile existing work","Verify result"],
                "importance":3,"difficulty":3,"origin":{"source":source,"digest":digest,"key":index+1,"reported_complete":done}}));
        }
    }
    if tasks.is_empty() {
        bail!("no supported tasks found");
    }
    Ok(json!({"preview":true,"digest":digest,"tasks":tasks}))
}
