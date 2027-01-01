//! Local diagnostics contain counters and health states only.
use serde_json::{json, Value};
use std::path::Path;

pub fn resources() -> Value {
    #[cfg(target_os = "linux")]
    {
        let rss = std::fs::read_to_string("/proc/self/status")
            .ok()
            .and_then(|s| {
                s.lines().find_map(|line| {
                    line.strip_prefix("VmRSS:")
                        .and_then(|n| n.split_whitespace().next()?.parse::<u64>().ok())
                })
            });
        let ticks = std::fs::read_to_string("/proc/self/stat")
            .ok()
            .and_then(|s| {
                let fields: Vec<_> = s.rsplit_once(')')?.1.split_whitespace().collect();
                Some(
                    fields
                        .get(11)?
                        .parse::<u64>()
                        .ok()?
                        .saturating_add(fields.get(12)?.parse::<u64>().ok()?),
                )
            });
        json!({"resident_kib":rss,"cpu_ticks":ticks})
    }
    #[cfg(not(target_os = "linux"))]
    json!({"resident_kib":null,"cpu_ticks":null})
}

/// Inspect only bounded, regular SQLite snapshots. No project content is returned.
pub fn storage() -> Value {
    let cache = Path::new(".salem/cache");
    let mut checked = 0usize;
    let mut failed = 0usize;
    let mut truncated = false;
    match std::fs::symlink_metadata(cache) {
        Ok(meta) if meta.is_dir() => match std::fs::read_dir(cache) {
            Ok(entries) => {
                for entry in entries {
                    let Ok(entry) = entry else {
                        failed += 1;
                        continue;
                    };
                    let path = entry.path();
                    if path.extension().and_then(|e| e.to_str()) != Some("sqlite3") {
                        continue;
                    }
                    if checked + failed >= 64 {
                        truncated = true;
                        break;
                    }
                    let healthy = (|| -> rusqlite::Result<bool> {
                        let meta = std::fs::symlink_metadata(&path)
                            .map_err(|_| rusqlite::Error::InvalidPath(path.clone()))?;
                        if !meta.is_file() {
                            return Ok(false);
                        }
                        let db = rusqlite::Connection::open_with_flags(
                            &path,
                            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY
                                | rusqlite::OpenFlags::SQLITE_OPEN_NOFOLLOW,
                        )?;
                        db.execute_batch("PRAGMA trusted_schema=OFF;")?;
                        let result: String =
                            db.query_row("PRAGMA quick_check(1)", [], |r| r.get(0))?;
                        Ok(result == "ok")
                    })()
                    .unwrap_or(false);
                    if healthy {
                        checked += 1;
                    } else {
                        failed += 1;
                    }
                }
            }
            Err(_) => failed += 1,
        },
        Ok(_) => failed += 1,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
        Err(_) => failed += 1,
    }
    json!({"healthy_snapshots":checked,"failed_snapshots":failed,"truncated":truncated,
        "state":if failed > 0 {"degraded"} else if checked == 0 {"unknown"} else {"healthy"}})
}

/// Count live reservations across the workspace's plans. Failure is conservative:
/// an unreadable plan prevents an update handoff.
pub fn active_tasks() -> anyhow::Result<usize> {
    let root = crate::workspace_gate::current_root()?.join(".salem");
    if !root.is_dir() {
        return Ok(0);
    }
    let mut count = crate::guard::outstanding(&root)?;
    for entry in std::fs::read_dir(root)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        let id = if name == "events" {
            "default"
        } else if let Some(id) = name.strip_prefix("events-") {
            id
        } else {
            continue;
        };
        anyhow::ensure!(entry.file_type()?.is_dir(), "unsafe plan journal");
        let status = crate::store::run_embedded("status", &json!({"plan_id":id}), None)?;
        count += status["claims"].as_object().map_or(0, |v| v.len());
        if !status["active"].is_null() {
            count += 1;
        }
    }
    Ok(count)
}
