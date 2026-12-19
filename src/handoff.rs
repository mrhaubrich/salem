use crate::model::{check::scoped, State};
use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;

struct TemporaryIndex(PathBuf);
impl Drop for TemporaryIndex {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

pub fn create(base: &Path, dir: &Path, id: &str, args: &Value, state: &State) -> Result<Value> {
    ensure!(
        args["revision"].as_u64() == Some(state.revision as u64),
        "revision mismatch"
    );
    let summary = state.summary()?;
    let allowed = summary["active"]["files"]
        .as_array()
        .context("handoff requires an active task")?;
    let names: Vec<String> = serde_json::from_value(args["files"].clone())?;
    ensure!(
        !names.is_empty()
            && names.len() == allowed.len()
            && allowed.iter().all(|v| names.iter().any(|n| v == n)),
        "supply exactly the active task file list"
    );
    let exec = |args: &[&str], index: Option<&Path>| -> Result<String> {
        let mut cmd = Command::new("git");
        cmd.current_dir(base)
            .env("GIT_LITERAL_PATHSPECS", "1")
            .env_remove("GIT_INDEX_FILE")
            .args(args);
        if let Some(path) = index {
            cmd.env("GIT_INDEX_FILE", path);
        }
        let out = cmd.output()?;
        ensure!(
            out.status.success(),
            "git {} failed: {}",
            args[0],
            String::from_utf8_lossy(&out.stderr)
        );
        Ok(String::from_utf8(out.stdout)?.trim().to_owned())
    };
    let run = |args: &[&str]| exec(args, None);
    ensure!(
        Path::new(&run(&["rev-parse", "--show-toplevel"])?) == base,
        "use repository root"
    );
    let gitdir = PathBuf::from(run(&["rev-parse", "--absolute-git-dir"])?);
    let head = run(&["rev-parse", "--verify", "HEAD"])?;
    let reference = format!("refs/heads/salem/{id}");
    ensure!(
        run(&["branch", "--show-current"])? != format!("salem/{id}"),
        "use a separate working branch"
    );
    let previous = run(&["for-each-ref", "--format=%(objectname)", &reference])?;
    if !previous.is_empty() {
        ensure!(
            run(&["log", "-1", "--format=%s", &previous])?
                .starts_with(&format!("Salem {id} checkpoint ")),
            "existing ref is not a Salem checkpoint"
        );
        ensure!(
            !run(&["worktree", "list", "--porcelain"])?
                .lines()
                .any(|line| line == format!("branch {reference}")),
            "handoff ref is checked out"
        );
    }
    let parent = if previous.is_empty() {
        &head
    } else {
        ensure!(
            run(&["merge-base", &previous, &head])? == head,
            "checkpoint history diverged from HEAD"
        );
        &previous
    };
    let temporary = gitdir.join(format!("salem-index-{}-{}", id, std::process::id()));
    ensure!(
        temporary.symlink_metadata().is_err(),
        "stale temporary index"
    );
    let index = TemporaryIndex(temporary);
    let staged = |a: &[&str]| exec(a, Some(&index.0));
    staged(&["read-tree", parent])?;
    let deleted: Vec<String> = match args.get("delete") {
        Some(value) => serde_json::from_value(value.clone())?,
        None => Vec::new(),
    };
    for (i, name) in deleted.iter().enumerate() {
        ensure!(
            names.contains(name) && !deleted[..i].contains(name),
            "delete must be a unique subset of files"
        );
    }
    for name in names {
        let remove = deleted.contains(&name);
        if remove {
            let path = Path::new(&name);
            ensure!(
                path.components()
                    .all(|part| matches!(part, std::path::Component::Normal(_)))
                    && !path.starts_with(".git")
                    && !path.starts_with(".salem")
                    && base
                        .join(path)
                        .symlink_metadata()
                        .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound),
                "delete requires a missing relative file"
            );
            let entry = run(&["ls-tree", parent, "--", &name])?;
            let tracked = if entry.is_empty() {
                run(&["ls-tree", &head, "--", &name])?
            } else {
                entry
            };
            ensure!(
                tracked.starts_with("100644 blob ") || tracked.starts_with("100755 blob "),
                "delete requires a tracked regular file"
            );
        } else {
            scoped(base, &name)?;
        }
        ensure!(
            run(&["diff", "--cached", "--name-only", "--", &name])?.is_empty(),
            "mixed staged edits in scope"
        );
        if remove {
            staged(&["update-index", "--force-remove", "--", &name])?;
        } else {
            staged(&["add", "--", &name])?;
        }
    }
    let relative = dir
        .strip_prefix(base)?
        .to_str()
        .context("non UTF-8 journal path")?;
    let events: Vec<_> = (1..=state.revision)
        .map(|n| format!("{relative}/{n:08}.json"))
        .collect();
    let prior = run(&["ls-tree", "-r", "--name-only", parent, "--", relative])?;
    ensure!(
        prior.lines().zip(&events).all(|(a, b)| a == b) && prior.lines().count() <= events.len(),
        "checkpoint journal is ahead or inconsistent"
    );
    for chunk in events.chunks(256) {
        let mut args = vec!["add", "--"];
        args.extend(chunk.iter().map(String::as_str));
        staged(&args)?;
    }
    ensure!(
        staged(&[
            "diff",
            "--cached",
            "--no-renames",
            "--diff-filter=a",
            "--name-only",
            parent,
            "--",
            relative
        ])?
        .is_empty(),
        "checkpoint journal diverged"
    );
    let tree = staged(&["write-tree"])?;
    let commit =
        if !previous.is_empty() && run(&["rev-parse", &format!("{previous}^{{tree}}")])? == tree {
            previous.clone()
        } else {
            let commit = run(&[
                "commit-tree",
                &tree,
                "-p",
                parent,
                "-m",
                &format!("Salem {id} checkpoint {}", state.revision),
            ])?;
            run(&["update-ref", &reference, &commit, &previous])?;
            commit
        };
    Ok(
        json!({"commit":commit,"reference":reference,"remote_confirmed":false,"revision":state.revision}),
    )
}
