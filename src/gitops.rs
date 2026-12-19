use anyhow::{ensure,Context,Result};
use serde_json::{Value,json};
use std::path::Path;
use std::process::Command;

fn git(base:&Path,args:&[&str])->Result<String>{
    let out=Command::new("git").current_dir(base).env("GIT_TERMINAL_PROMPT","0").args(args).output()?;
    ensure!(out.status.success(),"git {} failed, check permissions and history",args[0]);
    Ok(String::from_utf8(out.stdout)?.trim().to_string())
}

pub fn sync(base:&Path,id:&str,args:&Value)->Result<Value>{
    let remote=args["remote"].as_str().context("name an existing remote")?;
    ensure!(remote.bytes().all(|b|b.is_ascii_alphanumeric() || b"-_.".contains(&b)) && !remote.starts_with('-') && !remote.is_empty(),"invalid remote");
    let fetch=git(base,&["remote","get-url","--all",remote])?;
    let push=git(base,&["remote","get-url","--push","--all",remote])?;
    ensure!(fetch==push && push.lines().count()==1,"ambiguous remote URLs");
    let reference=format!("refs/heads/salem/{id}");
    let sha=git(base,&["rev-parse","--verify",&reference])?;
    ensure!(args["commit"]==sha,"review and specify the local handoff commit");
    ensure!(git(base,&["log","-1","--format=%s",&sha])?.starts_with(&format!("Salem {id} checkpoint ")),"unexpected handoff ref");
    let read=||->Result<String>{
        Ok(git(base,&["ls-remote","--refs",remote,&reference])?.split_whitespace().next().unwrap_or_default().to_owned())
    };
    let before=read()?;
    if before!=sha{
        git(base,&["push","--no-follow-tags",remote,&format!("{sha}:{reference}")])?;
    }
    ensure!(read()?==sha,"remote not confirmed");
    Ok(json!({"remote":remote,"reference":reference,"commit":sha,"remote_confirmed":true}))
}
