use crate::store;
use anyhow::Result;
use serde_json::{json, Value};
use std::io::{self, BufRead, Write};

fn tools() -> Vec<Value> {
    [
        ("batch","Preview compatible tasks with disjoint declared files",vec![]),
        ("intent","Journal planned external effect before starting",vec!["revision","key","note"]),
        ("reconcile","Resolve a pending effect as applied or absent",vec!["revision","key","outcome","evidence"]),
        ("queue","Page task IDs and status",vec![]),
        ("status","Inspect the current plan",vec![]),
        ("audit","Inspect stale verification inputs",vec![]),
        ("detect","List planning source candidates",vec![]),
        ("migrate","Preview an untrusted source without applying it",vec!["source"]),
        ("context","Inspect one task and its constraints",vec!["id"]),
        ("impact","List affected IDs without changing state",vec!["id"]),
        ("simulate","Preview a topological order",vec![]),
        ("validate","Check tasks without writing",vec!["tasks"]),
        ("revise","Replace contracts and invalidate affected work",vec!["revision","tasks"]),
        ("plan","Create a plan from task contracts",vec!["revision","tasks"]),
        ("next","Resume active task or select highest importance ready task",vec!["revision"]),
        ("checkpoint","Record next completed step (starts at 1)",vec!["revision","step","note"]),
        ("complete","Report completion pending independent review",vec!["revision","evidence"]),
        ("block","Suspend active task with reason",vec!["revision","note"]),
    ].into_iter().map(|(name,description,required)|{
        let mut props=json!({});
        for &key in &required {
            props[key]=match key{
                "revision"|"step"=>json!({"type":"integer","minimum":0}),
                "tasks"=>json!({"type":"array","items":{"type":"object",
                    "required":["id","phase","objective","steps","acceptance","requires","importance","difficulty"],
                    "properties":{"id":{"type":"string"},"phase":{"type":"string"},"objective":{"type":"string"},
                    "steps":{"type":"array","items":{"type":"string"}},"acceptance":{"type":"string"},
                    "requires":{"type":"array","items":{"type":"string"}},
                    "importance":{"type":"integer","minimum":1,"maximum":5},
                    "difficulty":{"type":"integer","minimum":1,"maximum":5}}}}),
                _=>json!({"type":"string"}),
            };
        }
        if name=="batch"{props["limit"]=json!({"type":"integer","minimum":1,"maximum":32});}
        if matches!(name,"next"|"checkpoint"){props["lease_seconds"]=json!({"type":"integer","minimum":1,"maximum":86400});}
        if name=="queue" {
            props["offset"]=json!({"type":"integer","minimum":0});
            props["limit"]=json!({"type":"integer","minimum":1,"maximum":200});
            props["format"]=json!({"type":"string","enum":["auto","json","toon","tokens"]});
        }
        props["plan_id"]=json!({"type":"string"});
        if matches!(name,"intent"|"reconcile"|"checkpoint"|"block"|"next"|"complete"){props["worker"]=json!({"type":"string"});}
        if required.contains(&"revision") { props["operation_id"]=json!({"type":"string"}); }
        if name=="context" {
            props["symbols"]=json!({"type":"array","items":{"type":"string"}});
            props["known"]=json!({"type":"string"});
            props["budget_tokens"]=json!({"type":"integer","minimum":1});
            props["budget_bytes"]=json!({"type":"integer","minimum":1}); }
        if required.contains(&"tasks") {
            props["registry"]=json!({"type":"object"});
            props["policy"]=json!({"type":"string","enum":["global","strict","adaptive"]});
            let task=&mut props["tasks"]["items"]["properties"];
            task["origin"]=json!({"type":"object"});
            task["parent"]=json!({"type":"string"});
            task["check"]=json!({"type":"string"});
            task["effort"]=json!({"type":"integer","minimum":1});
            for field in ["risk","urgency","uncertainty"] { task[field]=json!({"type":"integer","minimum":0,"maximum":5}); }
            for field in ["forbid_imports","provides","uses","constraints","files","milestones","requirements","decisions"] {
                task[field]=json!({"type":"array","items":{"type":"string"}});
            }
        }
        json!({"name":name,"description":description,"inputSchema":{"type":"object","properties":props,
            "required":required,"additionalProperties":false}})
    }).collect()
}

fn reply(req: &Value) -> Value {
    let id = &req["id"];
    let p = &req["params"];
    let result = match req["method"].as_str().unwrap_or("") {
        "initialize" => {
            json!({"protocolVersion":match p["protocolVersion"].as_str(){Some("2025-11-25")=>"2025-11-25",Some("2025-03-26")=>"2025-03-26",_=>"2025-06-18"},"capabilities":{"tools":{}},
            "serverInfo":{"name":"salem","version":env!("CARGO_PKG_VERSION")}})
        }
        "ping" => json!({}),
        "tools/list" => json!({"tools":tools()}),
        "tools/call" if tools().iter().any(|t| t["name"] == p["name"]) => {
            let res = store::run(p["name"].as_str().unwrap_or(""), &p["arguments"]);
            let failed = res.is_err();
            let text = match res {
                Ok(mut v) => {
                    if matches!(
                        p["name"].as_str(),
                        Some("next" | "checkpoint" | "block" | "complete")
                    ) {
                        v["ready_count"] = json!(v["ready"].as_array().map_or(0, Vec::len));
                        for key in ["states", "ready", "milestones"] {
                            v.as_object_mut().unwrap().remove(key);
                        }
                        if p["name"] == "checkpoint" {
                            v["step"] = v["active"]["step"].clone();
                            v.as_object_mut().unwrap().remove("active");
                        }
                    }
                    v.to_string()
                }
                Err(e) => e.to_string(),
            };
            json!({"isError":failed,"content":[{"type":"text","text":text}]})
        }
        _ => {
            return json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":"unknown method or tool"}})
        }
    };
    json!({"jsonrpc":"2.0","id":id,"result":result})
}

pub fn serve() -> Result<()> {
    for line in io::stdin().lock().lines() {
        let response = match crate::strict::parse(line?.as_bytes()) {
            Ok(req) if req.get("id").is_some() => reply(&req),
            Ok(_) => continue,
            Err(_) => {
                json!({"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"parse error"}})
            }
        };
        println!("{response}");
        io::stdout().flush()?;
    }
    Ok(())
}
