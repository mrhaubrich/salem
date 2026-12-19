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

pub fn changes(base: &Path) -> Result<Value> {
    let output = Command::new("git")
        .current_dir(base)
        .args([
            "--no-optional-locks",
            "status",
            "--porcelain=v1",
            "-z",
            "--no-renames",
            "--untracked-files=all",
            "--",
            ".",
            ":(exclude).salem",
        ])
        .output()?;
    ensure!(output.status.success(), "Git status unavailable");
    let mut files = Vec::new();
    for row in std::str::from_utf8(&output.stdout)?.split_terminator('\0') {
        ensure!(row.len() >= 4, "invalid Git status");
        files.push(json!({"status":&row[..2],"path":&row[3..]}));
    }
    Ok(json!({"files":files,"read_only":true}))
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
            && crate::canonical(&output)?
            && !output.starts_with(base)
            && output.read_dir()?.next().is_none(),
        "need a clean external directory"
    );
    let plan = state.inspect("batch", args)?;
    let ids = plan["ids"].as_array().unwrap();
    ensure!(!ids.is_empty(), "no declared, disjoint work");
    let head = coordinator(base, state)?;
    let mut assignments = Vec::new();
    let mut names = std::collections::BTreeSet::new();
    for id in ids {
        let key = id.as_str().unwrap();
        ensure!(
            names.insert(key.to_ascii_lowercase()),
            "worktree names differ only in case"
        );
        let dest = output.join(key);
        let directory = dest.to_str().context("expected UTF-8 path")?;
        let contract = state.compile(base, &json!({"id":key}))?;
        assignments.push(json!({"id":key,"directory":directory,"contract":contract}));
    }
    for (index, assignment) in assignments.iter().enumerate() {
        let directory = assignment["directory"].as_str().unwrap();
        if let Err(error) = git(base, &["worktree", "add", "--detach", directory, &head]) {
            let mut retained = Vec::new();
            for earlier in assignments[..index].iter().rev() {
                let path = earlier["directory"].as_str().unwrap();
                // Never force removal. A hook or a concurrent edit may have left work here.
                if git(Path::new(path), &["rev-parse", "HEAD"]).as_deref().ok()
                    != Some(head.as_str())
                    || git(
                        Path::new(path),
                        &[
                            "status",
                            "--porcelain",
                            "--ignored",
                            "--untracked-files=all",
                        ],
                    )
                    .map_or(true, |s| !s.is_empty())
                    || git(base, &["worktree", "remove", path]).is_err()
                {
                    retained.push(path);
                }
            }
            anyhow::bail!("{error}; inspect failed destination {directory}; retained earlier worktrees {retained:?}");
        }
    }
    Ok(json!({"base":head,"assignments":assignments,"revision":state.revision,"batch":plan}))
}

pub(crate) fn coordinator(base: &Path, state: &crate::model::State) -> Result<String> {
    ensure!(
        git(base, &["rev-parse", "--show-prefix"])?.is_empty(),
        "run from the Git root"
    );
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
    Ok(head)
}

pub fn review(base: &Path, state: &crate::model::State, args: &Value) -> Result<Value> {
    ensure!(args["revision"] == state.revision, "revision mismatch");
    let head = coordinator(base, state)?;
    ensure!(args["base"] == head, "coordinator HEAD changed");
    let id = args["id"].as_str().context("task ID required")?;
    ensure!(
        state.summary()?["ready"]
            .as_array()
            .unwrap()
            .contains(&args["id"]),
        "task is not ready"
    );
    let contract = state.compile(base, &json!({"id":id}))?;
    ensure!(
        args["fingerprint"] == contract["fingerprint"],
        "assignment fingerprint mismatch"
    );
    review_commit(base, state, args, &head, &contract)
}

pub(crate) fn submission(
    base: &Path,
    state: &crate::model::State,
    args: &Value,
    assigned: &str,
) -> Result<Value> {
    ensure!(args["revision"] == state.revision, "revision mismatch");
    let head = coordinator(base, state)?;
    ensure!(
        head == assigned,
        "coordinator HEAD changed since assignment"
    );
    let contract = state.compile(base, &json!({"id":args["id"]}))?;
    review_commit(base, state, args, &head, &contract)
}

fn review_commit(
    base: &Path,
    state: &crate::model::State,
    args: &Value,
    head: &str,
    contract: &Value,
) -> Result<Value> {
    let id = &args["id"];
    let commit = args["commit"].as_str().context("worker commit required")?;
    ensure!(
        commit.len() == head.len() && commit.bytes().all(|b| b.is_ascii_hexdigit()),
        "full worker commit ID required"
    );
    ensure!(
        git(
            base,
            &["rev-parse", "--verify", &format!("{commit}^{{commit}}")]
        )? == commit,
        "expected a commit object"
    );
    git(base, &["merge-base", "--is-ancestor", head, commit])?;
    let out = Command::new("git")
        .current_dir(base)
        .args([
            "diff",
            "--raw",
            "--no-renames",
            "--no-ext-diff",
            "--no-textconv",
            "-z",
            head,
            commit,
            "--",
        ])
        .output()?;
    ensure!(out.status.success(), "cannot compare worker changes");
    let raw = std::str::from_utf8(&out.stdout)?;
    let mut fields = raw.split_terminator('\0');
    let mut changes = Vec::new();
    while let Some(meta) = fields.next() {
        let path = fields.next().context("missing diff path")?;
        let parts: Vec<_> = meta.trim_start_matches(':').split_whitespace().collect();
        ensure!(
            parts.len() == 5
                && parts[..2]
                    .iter()
                    .all(|m| matches!(*m, "000000" | "100644" | "100755")),
            "only regular file changes supported"
        );
        ensure!(
            !path.split('/').any(|s| matches!(
                s.to_ascii_lowercase().as_str(),
                ".git" | ".salem" | ".." | "." | ""
            )) && !path.contains('\\')
                && !path.chars().any(char::is_control),
            "reserved or ambiguous path"
        );
        ensure!(
            contract["files"]
                .as_array()
                .unwrap()
                .iter()
                .any(|v| v == path),
            "undeclared change: {path}"
        );
        changes.push(json!({"file":path,"status":parts[4]}));
    }
    ensure!(!changes.is_empty(), "worker diff is empty");
    ensure!(
        git(base, &["rev-parse", "HEAD"])? == head,
        "HEAD changed during review"
    );
    Ok(
        json!({"id":id,"revision":state.revision,"base":head,"commit":commit,"changes":changes,
        "scope_matches":true,"requires_verification":true,"check":contract["check"]}),
    )
}
