use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};
use std::path::Path;
use std::process::Command;

fn git(base: &Path, args: &[&str]) -> Result<String> {
    let out = Command::new("git")
        .current_dir(base)
        .env("GIT_TERMINAL_PROMPT", "0")
        .args(args)
        .output()?;
    ensure!(
        out.status.success(),
        "git {} failed, check permissions and history",
        args[0]
    );
    Ok(String::from_utf8(out.stdout)?.trim().to_string())
}

pub fn sync(base: &Path, id: &str, args: &Value) -> Result<Value> {
    let remote = args["remote"].as_str().context("name an existing remote")?;
    ensure!(
        remote
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
            && !remote.starts_with('-')
            && !remote.is_empty(),
        "invalid remote"
    );
    let fetch = git(base, &["remote", "get-url", "--all", remote])?;
    let push = git(base, &["remote", "get-url", "--push", "--all", remote])?;
    ensure!(
        fetch == push && push.lines().count() == 1,
        "ambiguous remote URLs"
    );
    let reference = format!("refs/heads/salem/{id}");
    let sha = git(base, &["rev-parse", "--verify", &reference])?;
    ensure!(
        args["commit"] == sha,
        "review and specify the local handoff commit"
    );
    ensure!(
        git(base, &["log", "-1", "--format=%s", &sha])?
            .starts_with(&format!("Salem {id} checkpoint ")),
        "unexpected handoff ref"
    );
    let read = || -> Result<String> {
        Ok(git(base, &["ls-remote", "--refs", remote, &reference])?
            .split_whitespace()
            .next()
            .unwrap_or_default()
            .to_owned())
    };
    let before = read()?;
    if before != sha {
        git(
            base,
            &[
                "push",
                "--no-follow-tags",
                remote,
                &format!("{sha}:{reference}"),
            ],
        )?;
    }
    ensure!(read()? == sha, "remote not confirmed");
    Ok(json!({"remote":remote,"reference":reference,"commit":sha,"remote_confirmed":true}))
}

pub fn isolate(base: &Path, state: &crate::model::State, args: &Value) -> Result<Value> {
    ensure!(
        args["revision"].as_u64() == Some(state.revision as u64),
        "revision mismatch"
    );
    let output = std::path::PathBuf::from(
        args["directory"]
            .as_str()
            .context("existing empty output directory required")?,
    );
    ensure!(
        output.is_absolute()
            && output.canonicalize()? == output
            && !output.starts_with(base)
            && output.read_dir()?.next().is_none(),
        "need a clean external directory"
    );
    let plan = state.inspect("batch", args)?;
    let ids = plan["ids"].as_array().unwrap();
    ensure!(!ids.is_empty(), "no declared, disjoint work");
    ensure!(
        state.summary()?["active"].is_null() && state.audit(base)?["stale"] == json!([]),
        "finish active work or reconcile stale inputs first"
    );
    ensure!(
        git(
            base,
            &[
                "status",
                "--porcelain",
                "--untracked-files=all",
                "--",
                ".",
                ":(exclude).salem"
            ]
        )?
        .is_empty(),
        "commit pending source changes first"
    );
    let head = git(base, &["rev-parse", "--verify", "HEAD"])?;
    let mut assignments = Vec::new();
    for id in ids {
        let key = id.as_str().unwrap();
        let dest = output.join(key);
        let contract = state.compile(base, &json!({"id":key}))?;
        git(
            base,
            &[
                "worktree",
                "add",
                "--detach",
                dest.to_str().context("expected UTF-8 path")?,
                &head,
            ],
        )?;
        assignments.push(json!({"directory":dest,"contract":contract}));
    }
    Ok(json!({"base":head,"assignments":assignments,"revision":state.revision}))
}
