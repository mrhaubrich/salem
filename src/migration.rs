//! An upgrade appends to the existing hash chain. Keep a byte-for-byte recovery point.
use super::*;
use anyhow::Context;

fn backup(root: &Path, id: &str) -> std::path::PathBuf {
    root.join(format!("before-v5-{id}"))
}

fn copy(from: &Path, to: &Path, count: usize) -> Result<()> {
    fs::create_dir(to)?;
    for i in 1..=count {
        let name = format!("{i:08}.json");
        let input = from.join(&name);
        ensure!(
            input.symlink_metadata()?.is_file(),
            "unsafe migration source"
        );
        let mut out = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(to.join(name))?;
        std::io::copy(&mut File::open(input)?, &mut out)?;
        out.sync_all()?;
    }
    #[cfg(not(windows))]
    File::open(to)?.sync_all()?;
    Ok(())
}
fn fresh(root: &Path, kind: &str, id: &str) -> std::path::PathBuf {
    root.join(format!(
        "{kind}-{id}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ))
}
fn verified(dir: &Path) -> Result<State> {
    check_dir(dir)?;
    Ok(load_prefix(dir, &dir.join("unused"), None)?.0)
}
pub(super) fn info(root: &Path, id: &str, state: &State) -> Result<Value> {
    let dir = backup(root, id);
    let mut info = json!({"revision":state.revision,"plan_id":id,"current_schema":state.schema,"target_schema":state.schema.max(8),
        "pending":state.schema<8,"backup":null,"platforms":state.capabilities()["tasks"],
        "rules":{"requires":"hard","files":"write","linux/windows/macos":"verification targets","gpu/native-editor":"machine exclusive","other":"exclusive"}});
    if dir.symlink_metadata().is_ok() {
        check_dir(&dir)?;
        let saved = verified(&dir.join("events"))?;
        info["backup"] = json!({"revision":saved.revision,"digest":saved.digest,"path":dir.file_name().and_then(|s|s.to_str())});
    }
    Ok(info)
}
pub(super) fn prepare(root: &Path, id: &str, dir: &Path, state: &State) -> Result<()> {
    if state.revision == 0 || state.schema >= 8 {
        return Ok(());
    }
    let target = backup(root, id);
    if target.symlink_metadata().is_ok() {
        let report = info(root, id, state)?;
        ensure!(
            report["backup"]["digest"] == state.digest,
            "existing backup differs; preserve and move it before upgrading"
        );
        return Ok(());
    }
    let stage = fresh(root, ".saving", id);
    fs::create_dir(&stage)?;
    let events = stage.join("events");
    copy(dir, &events, state.revision)?;
    ensure!(
        verified(&events)?.digest == state.digest,
        "backup validation failed"
    );
    let mut report = info(root, id, state)?;
    report["digest"] = json!(state.digest);
    let mut file = File::create_new(stage.join("migration.json"))?;
    file.write_all(&serde_json::to_vec_pretty(&report)?)?;
    file.sync_all()?;
    drop(file);
    #[cfg(not(windows))]
    File::open(&stage)?.sync_all()?;
    fs::rename(stage, target)?;
    #[cfg(not(windows))]
    File::open(root)?.sync_all()?;
    Ok(())
}

pub(super) fn rollback(
    root: &Path,
    id: &str,
    dir: &Path,
    state: &State,
    args: &Value,
) -> Result<Value> {
    ensure!(
        state.schema >= 8 && args["revision"] == state.revision,
        "expected current migrated revision"
    );
    let report = info(root, id, state)?;
    let digest = report["backup"]["digest"]
        .as_str()
        .context("no recovery backup")?;
    ensure!(
        args["digest"] == digest,
        "provide backup digest from migration status"
    );
    let saved = backup(root, id).join("events");
    let count = verified(&saved)?.revision;
    ensure!(
        count < state.revision
            && load_prefix(dir, &dir.join("unused"), Some(count))?.0.digest == digest,
        "unrelated recovery point"
    );
    let restore = fresh(root, ".restore", id);
    copy(&saved, &restore, count)?;
    ensure!(
        verified(&restore)?.digest == digest,
        "invalid restored journal"
    );
    let archive = fresh(root, "after-v5", id);
    fs::rename(dir, &archive)?;
    if let Err(e) = fs::rename(&restore, dir) {
        fs::rename(&archive, dir).context("restore failed, recover archived events manually")?;
        return Err(e.into());
    }
    #[cfg(not(windows))]
    File::open(root)?.sync_all()?;
    Ok(
        json!({"restored":count,"archived":archive.file_name().and_then(|s|s.to_str()),"restore_matching_source":true}),
    )
}
