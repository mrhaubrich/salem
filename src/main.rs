mod artifacts;
mod benchmark_report;
mod budget;
mod cache;
mod calibration;
mod client;
mod combine;
mod daemon;
mod daemon_service;
mod gitops;
mod guard;
mod maintenance;

mod hooks;
mod import;
mod install;
mod mcp;
mod model;
mod policy_eval;
mod routing;
mod store;
mod strict;
mod telemetry;
mod updates;
mod workflow;

use anyhow::Result;
use serde_json::{json, Value};
use std::io::IsTerminal;

// Windows canonicalize returns verbatim paths even for ordinary drive paths.
// Compare the resolved spelling without accepting links or parent traversal.
fn canonical(path: &std::path::Path) -> std::io::Result<bool> {
    let resolved = path.canonicalize()?;
    #[cfg(windows)]
    if let Some(name) = resolved.to_str() {
        if let Some(drive) = name.strip_prefix(r"\\?\") {
            return Ok(resolved == path || std::path::Path::new(drive) == path);
        }
    }
    Ok(resolved == path)
}

fn main() -> Result<()> {
    let mut op = std::env::args().nth(1).unwrap_or_default();
    if matches!(
        op.as_str(),
        "start" | "resume" | "health" | "status" | "help" | "--help" | "-h" | ""
    ) && std::io::stderr().is_terminal()
        && !std::env::args().any(|a| a == "--json")
    {
        if let Some(notice) = updates::notice() {
            eprintln!("{notice}")
        }
    }
    #[cfg(unix)]
    if op == "check-writers" {
        let p = std::env::args_os()
            .nth(2)
            .ok_or_else(|| anyhow::anyhow!("installation directory required"))?;
        return install::check_writers(std::path::Path::new(&p));
    }
    #[cfg(unix)]
    let _writer = if matches!(
        op.as_str(),
        "--version"
            | "-V"
            | "client"
            | "upgrade-skill"
            | "rollback-skill"
            | "install-skill"
            | "remove-skill"
    ) {
        None
    } else {
        install::writer_lease()?
    };
    let migration = op == "migration";
    if migration {
        let sub = std::env::args().nth(2).unwrap_or_default();
        anyhow::ensure!(
            matches!(sub.as_str(), "status" | "preview" | "rollback"),
            "migration status|preview|rollback"
        );
        op = format!("migration-{sub}");
    }
    match op.as_str(){
        "daemon"=>println!("{}",daemon::command(&std::env::args().nth(2).unwrap_or_default())?),
        "telemetry"=>telemetry::command(&std::env::args().nth(2).unwrap_or_default())?,
        "--version"|"-V"=>println!("salem {}",env!("CARGO_PKG_VERSION")),
        ""|"help"|"--help"|"-h"=>println!("salem plan | start | progress | finish | resume | health | revise | mcp --everyday\nAdvanced: daemon start|stop|restart|status|enable|disable|logs|doctor|foreground | benchmark-report | policy-evaluate | update | upgrade-skill DIR | rollback-skill DIR | guard | telemetry enable|enable-execution|observe|report|retention|disable|status|inspect | knowledge | recalculate | intention | intentions | recovery | artifacts | handoff | preflight | roadmap | release-set | release-record | --version | install-skill DIR | remove-skill DIR | draft | advise | status | detect | migrate | import | rollback | queue | batch | isolate | review-work | hook | intent | reconcile | patch | simulate | migration status|preview|rollback | optimize | capabilities | attest | proof-export | proof-import | projects | combine | sync-export | sync-preview | sync-apply | context | decisions | impact | preview | invalidate | validate | revise | takeover | mcp | plan | next | claim | checkpoint | complete | check | versioning | export-plan | changes | refresh | resolve | git-changes | merge-preview | reimport | audit | verify | block | unblock\nMutations read JSON on stdin. Use project root."),
        "upgrade-skill"|"rollback-skill"=>{let path=std::env::args_os().nth(2).ok_or_else(||anyhow::anyhow!("missing skills directory"))?;println!("{}",install::transition(std::path::Path::new(&path),op=="rollback-skill")?);},
        "install-skill"|"remove-skill"=>{
            let path=std::env::args_os().nth(2).ok_or_else(||anyhow::anyhow!("missing skills directory"))?;
            println!("{}",install::skill(std::path::Path::new(&path),op=="remove-skill")?);
        }
        "client"=>{
            let args:Vec<_>=std::env::args().skip(2).collect();
            anyhow::ensure!(args.len()==3,"salem client NAME preview|install|remove ABSOLUTE_PATH");
            println!("{}",client::configure(&args[0],&args[1],std::path::Path::new(&args[2]))?);
        }
        "hook"=>println!("{}",hooks::hook(&crate::strict::parse(std::io::read_to_string(std::io::stdin())?.as_bytes())?)?),
        "advise"=>{
            let args=crate::strict::parse(std::io::read_to_string(std::io::stdin())?.as_bytes())?;
            let result=routing::advise(&args);
            telemetry::record("advise",&args,result.as_ref().ok(),"cli");
            println!("{}",result?);
        },
        "mcp"=>mcp::serve()?,
        _=>{
            let flag=std::env::args().nth(if migration{3}else{2});
            let no_input=matches!(op.as_str(),"roadmap"|"migration-status"|"migration-preview"|"capabilities"|"optimize"|"projects"|"versioning"|"export-plan"|"changes"|"git-changes"|"status"|"health"|"simulate"|"detect"|"audit") && flag.as_deref()!=Some("--json")
                || matches!(op.as_str(),"start"|"resume") && std::io::stdin().is_terminal();
            let raw=if no_input {String::new()}else{std::io::read_to_string(std::io::stdin())?};
            let mut args=if no_input || raw.trim().is_empty() && matches!(op.as_str(),"start"|"resume"){json!({})}else{crate::strict::parse(raw.as_bytes())?};
            if op=="start" && flag.as_deref()==Some("--parallel"){
                anyhow::ensure!(args.is_object() && args.get("parallel").is_none() && args.get("limit").is_none(),"provide one parallel count");
                args["parallel"]=json!(std::env::args().nth(3).map(|s|s.parse::<u64>()).transpose()?.unwrap_or(4));
            }
            let result=if op=="benchmark-report"{benchmark_report::run(&args)}else if op=="policy-evaluate"{policy_eval::run(&args)}else if op=="update"{updates::run(&args,true)}else if op=="guard"{guard::run(&args,true)}else if matches!(op.as_str(),"start"|"resume"|"finish"|"progress"|"health"){
                workflow::run(&op,&args,None)
            } else {
                let compact=match args.as_object_mut().and_then(|m|m.remove("verbosity")).as_ref().map(Value::as_str){
                    Some(Some("compact"))=>true,None|Some(Some("full"))=>false,_=>anyhow::bail!("invalid verbosity")
                };
                store::run(&op,&args).map(|reply|model::present(&op,reply,compact))
            };
            telemetry::record(&op,&args,result.as_ref().ok(),"cli");
            if std::env::var("SALEM_USAGE").as_deref()==Ok("1"){
                let text=match &result{Ok(v)=>v.to_string(),Err(e)=>e.to_string()};
                let v=result.as_ref().ok();
                let operation=match op.as_str(){
                    "start"|"resume"|"progress"|"finish"|"health"|"plan"|"revise"|"status"|"next"|"claim"|"checkpoint"|"complete"|"context"|"batch"|"changes"|"audit"=>op.as_str(),
                    _=>"other",
                };
                let task_id=args.get("id").or(args.get("task_id"))
                    .or_else(||v.and_then(|x|x["task"].get("id")))
                    .or_else(||v.and_then(|x|x.get("id")))
                    .and_then(Value::as_str)
                    .filter(|id|!id.is_empty() && id.bytes().all(|b|b.is_ascii_alphanumeric() || b"-_".contains(&b)));
                eprintln!("{}",json!({"transport":"cli","kind":"tool","operation":operation,
                    "encoding":"o200k_base","estimated":result.is_err(),
                    "request_tokens":model::source::tokens(raw.trim_end_matches(['\n','\r'])),
                    "reply_tokens":model::source::tokens(&text),"task_id":task_id,
                    "retry":v.is_some_and(|x|x["replayed"]==true)}));
            }
            println!("{}",result?);
        }
    }
    Ok(())
}
