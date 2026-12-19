mod hooks;
mod cache;
mod client;
mod gitops;
mod handoff;
mod import;
mod install;
mod mcp;
mod model;
mod store;
mod strict;

use anyhow::Result;
use serde_json::{json, Value};

fn main() -> Result<()> {
    let op = std::env::args().nth(1).unwrap_or_default();
    match op.as_str(){
        ""|"help"|"--help"|"-h"=>println!("salem install-skill DIR | remove-skill DIR | status | detect | migrate | import | rollback | queue | batch | isolate | hook | intent | reconcile | patch | simulate | context | impact | invalidate | validate | revise | takeover | mcp | plan | next | checkpoint | complete | check | handoff | sync | merge-preview | reimport | audit | verify | block | unblock\nMutations read JSON on stdin. Use project root."),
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
        "mcp"=>mcp::serve()?,
        _=>{
            let args:Value=if matches!(op.as_str(),"status"|"simulate"|"detect"|"audit") && std::env::args().nth(2).as_deref()!=Some("--json"){json!({})}else{crate::strict::parse(std::io::read_to_string(std::io::stdin())?.as_bytes())?};
            println!("{}",store::run(&op,&args)?);
        }
    }
    Ok(())
}
