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

fn sources(base: &Path) -> Vec<String> {
    let mut found: Vec<String> = FILES
        .iter()
        .filter(|name| {
            base.join(**name)
                .symlink_metadata()
                .is_ok_and(|m| m.is_file())
        })
        .map(|s| s.to_string())
        .collect();
    let safe_dir = |path: &Path| path.symlink_metadata().is_ok_and(|m| m.is_dir());
    if safe_dir(&base.join(".planning"))
        && base
            .join(".planning/ROADMAP.md")
            .symlink_metadata()
            .is_ok_and(|m| m.is_file())
    {
        found.push(".planning/ROADMAP.md".into());
    }
    for prefix in ["specs", "openspec/changes"] {
        if !prefix
            .split('/')
            .scan(base.to_path_buf(), |dir, s| {
                dir.push(s);
                Some(safe_dir(dir))
            })
            .all(|v| v)
        {
            continue;
        }
        if let Ok(dirs) = base.join(prefix).read_dir() {
            for item in dirs.flatten() {
                if !safe_dir(&item.path()) {
                    continue;
                }
                let path = item.path().join("tasks.md");
                if path.symlink_metadata().is_ok_and(|m| m.is_file()) {
                    if let Some(s) = path.strip_prefix(base).ok().and_then(|p| p.to_str()) {
                        found.push(s.to_string());
                    }
                }
            }
        }
    }
    for name in [".beads/issues.jsonl", ".taskmaster/tasks/tasks.json"] {
        if crate::model::check::scoped(base, name).is_ok() {
            found.push(name.to_owned());
        }
    }
    found.sort();
    found
}

pub fn detect(base: &Path) -> Value {
    let sources = sources(base);
    let candidates: Vec<_> = DIRS
        .iter()
        .filter(|s| base.join(**s).symlink_metadata().is_ok_and(|m| m.is_dir()))
        .collect();
    json!({"sources":sources,"directory_hints":candidates})
}

pub fn preview(base: &Path, args: &Value) -> Result<Value> {
    let source = args["source"].as_str().context("source required")?;
    ensure!(
        sources(base).iter().any(|s| s == source),
        "unsupported source"
    );
    let path = base.join(source);
    let meta = path.symlink_metadata()?;
    ensure!(
        meta.is_file() && meta.len() <= 2_000_000,
        "expected regular file up to 2 MB"
    );
    let input = fs::read_to_string(path)?;
    let digest = blake3::hash(input.as_bytes()).to_hex().to_string();
    let mut tasks = Vec::new();
    if matches!(
        source,
        ".beads/issues.jsonl" | ".taskmaster/tasks/tasks.json"
    ) {
        tasks = external(source, &input, &digest)?;
    } else if source == "backlog.json" {
        let rows: Vec<Row> = serde_json::from_value(crate::strict::parse(input.as_bytes())?)?;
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
fn external(source: &str, input: &str, digest: &str) -> Result<Vec<Value>> {
    let beads = source.ends_with("jsonl");
    let rows: Vec<Value> = if beads {
        input
            .lines()
            .filter(|s| !s.trim().is_empty())
            .map(|line| crate::strict::parse(line.as_bytes()))
            .collect::<serde_json::Result<_>>()?
    } else {
        let doc = crate::strict::parse(input.as_bytes())?;
        ensure!(
            doc.get("version").is_none(),
            "review versioned Task Master data before importing"
        );
        let rows = doc
            .get("tasks")
            .or_else(|| doc["master"].get("tasks"))
            .context("expected a tasks array")?;
        serde_json::from_value(rows.clone())?
    };
    let key = |v: &Value| -> Result<String> {
        if let Some(s) = v.as_str() {
            return Ok(s.to_owned());
        }
        Ok(format!("T{}", v.as_u64().context("invalid source ID")?))
    };
    let mut out = Vec::new();
    for r in rows {
        let id = key(&r["id"])?;
        let title = r["title"].as_str().context("missing title")?;
        let mut deps = Vec::new();
        if let Some(xs) = r.get("dependencies").filter(|v| !v.is_null()) {
            for dep in xs.as_array().context("invalid dependencies")? {
                if beads {
                    if dep["type"] == "blocks" {
                        deps.push(key(&dep["depends_on_id"])?);
                    }
                } else {
                    deps.push(key(dep)?);
                }
            }
        }
        let complete = matches!(r["status"].as_str(), Some("closed" | "done" | "completed"));
        let objective = format!("{} {}", title, r["description"].as_str().unwrap_or(""));
        out.push(json!({"id":id,"phase":"Imported","requires":deps,
            "objective":objective.trim(),"acceptance":r["testStrategy"].as_str().filter(|s|!s.is_empty()).unwrap_or("Independent review required"),
            "steps":["Reconcile implementation","Verify acceptance"],"importance":3,"difficulty":3,
            "origin":{"source":source,"digest":digest,"key":r["id"],"reported_complete":complete}}));
    }
    Ok(out)
}
