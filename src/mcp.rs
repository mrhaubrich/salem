use crate::store;
use anyhow::Result;
use serde_json::{json, Value};
use std::io::{self, BufRead, Write};

fn tools() -> Vec<Value> {
    [
        ("claim","Reserve a disjoint ready task for one worker",vec!["revision","id","worker","lease_seconds"]),
        ("batch","Preview compatible tasks with disjoint declared files",vec![]),
        ("intent","Journal planned external effect before starting",vec!["revision","key","note"]),
        ("reconcile","Resolve a pending effect as applied or absent",vec!["revision","key","outcome","evidence"]),
        ("queue","Page task IDs and status",vec![]),
        ("versioning","Explain local storage, plan sharing and journal recovery",vec![]),
        ("export-plan","Export reviewed contracts without runtime history",vec![]),
        ("changes","Preview file and declaration impacts without applying them",vec![]),
        ("refresh","Record external changes and hold affected work for review",vec!["revision"]),
        ("resolve","Retain a reviewed contract with evidence after a file change",vec!["revision","id","evidence"]),
        ("status","Inspect the current plan",vec![]),
        ("audit","Inspect stale verification inputs",vec![]),
        ("detect","List planning source candidates",vec![]),
        ("migrate","Preview an untrusted source without applying it",vec!["source"]),
        ("context","Inspect one task and its constraints",vec!["id"]),
        ("impact","List affected IDs without changing state",vec!["id"]),
        ("simulate","Preview order or forecast parallel work with waves",vec![]),
        ("validate","Check tasks without writing",vec!["tasks"]),
        ("preview","Preview a revision or patch and show progress at risk",vec!["revision"]),
        ("patch","Apply partial task changes after review",vec!["revision"]),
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
                _=>json!({"type":"string"}),
            };
        }
        if matches!(name,"batch"|"simulate"){
            props["limit"]=json!({"type":"integer","minimum":1,"maximum":32});
            props["effort_budget"]=json!({"type":"integer","minimum":1});
            props["profile"]=json!({"type":"string","enum":["default","shortest","critical"]});
            if name=="simulate"{
                props["waves"]=json!({"type":"integer","minimum":1,"maximum":100});
                props["workers"]=json!({"type":"integer","minimum":1,"maximum":32});
                props["unavailable_resources"]=json!({"type":"array","items":{"type":"string"}});
            }
        }
        if name=="claim"{props["base"]=json!({"type":"string"});}
        if name=="complete"{
            props["commit"]=json!({"type":"string"});
            props["assignment_revision"]=json!({"type":"integer","minimum":1});
        }
        if matches!(name,"checkpoint"|"block"|"complete"){props["id"]=json!({"type":"string"});}
        if matches!(name,"claim"|"next"|"checkpoint"){props["lease_seconds"]=json!({"type":"integer","minimum":1,"maximum":86400});}
        if name=="queue" {
            props["offset"]=json!({"type":"integer","minimum":0});
            props["limit"]=json!({"type":"integer","minimum":1,"maximum":200});
            props["format"]=json!({"type":"string","enum":["auto","json","toon","tokens"]});
        }
        props["plan_id"]=json!({"type":"string"});
        if matches!(name,"intent"|"reconcile"|"checkpoint"|"block"|"next"|"complete"){props["worker"]=json!({"type":"string"});}
        if name!="preview" && required.contains(&"revision") { props["operation_id"]=json!({"type":"string"}); }
        if name=="context" {
            props["symbols"]=json!({"type":"array","items":{"type":"string"}});
            props["session"]=json!({"type":"string","minLength":1,"maxLength":128});
            props["known"]=json!({"type":"string"});
            props["budget_tokens"]=json!({"type":"integer","minimum":1});
            props["budget_bytes"]=json!({"type":"integer","minimum":1}); }
        if required.contains(&"tasks") || matches!(name,"preview"|"patch") {
            props["tasks"]=json!({"type":"array","items":{"type":"object",
                    "required":["id","phase","objective","steps","acceptance","requires","importance","difficulty"],
                    "properties":{"id":{"type":"string"},"phase":{"type":"string"},"objective":{"type":"string"},
                    "steps":{"type":"array","items":{"type":"string"}},"acceptance":{"type":"string"},
                    "requires":{"type":"array","items":{"type":"string"}},
                    "importance":{"type":"integer","minimum":1,"maximum":5},
                    "difficulty":{"type":"integer","minimum":1,"maximum":5}}}});
            props["registry"]=json!({"type":"object"});
            props["policy"]=json!({"type":"string","enum":["global","strict","adaptive"]});
            let task=&mut props["tasks"]["items"]["properties"];
            task["origin"]=json!({"type":"object"});
            task["parent"]=json!({"type":"string"});
            task["check"]=json!({"type":"string"});
            task["effort"]=json!({"type":"integer","minimum":1});
            for field in ["risk","urgency","uncertainty"] { task[field]=json!({"type":"integer","minimum":0,"maximum":5}); }
            for field in ["forbid_imports","provides","uses","constraints","files","resources","milestones","requirements","decisions"] {
                task[field]=json!({"type":"array","items":{"type":"string"}});
            }
        }
        if matches!(name,"preview"|"patch") {
            props["upsert"]=props["tasks"].clone();
            props["remove"]=json!({"type":"array","items":{"type":"string"}});
            if name=="patch"{props.as_object_mut().unwrap().remove("tasks");}
        }
        json!({"name":name,"description":description,"inputSchema":{"type":"object","properties":props,
            "required":required,"additionalProperties":false}})
    }).collect()
}

use std::collections::HashMap;
use std::sync::{
    atomic::{AtomicU8, Ordering},
    mpsc, Arc, Mutex,
};

// Only one side may win the transition out of pending.
#[derive(Default)]
pub(crate) struct Control(AtomicU8);
impl Control {
    fn cancel(&self) {
        let _ = self
            .0
            .compare_exchange(0, 1, Ordering::SeqCst, Ordering::SeqCst);
    }
    pub(crate) fn check(&self) -> Result<()> {
        anyhow::ensure!(self.0.load(Ordering::SeqCst) != 1, "request cancelled");
        Ok(())
    }
    pub(crate) fn commit(&self) -> Result<()> {
        anyhow::ensure!(
            self.0
                .compare_exchange(0, 2, Ordering::SeqCst, Ordering::SeqCst)
                .is_ok(),
            "request cancelled"
        );
        Ok(())
    }
}

fn error(id: &Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
}

fn valid_args(schema: &Value, args: &Value) -> bool {
    let Some(fields) = args.as_object() else {
        return false;
    };
    if schema["required"]
        .as_array()
        .unwrap()
        .iter()
        .any(|k| !fields.contains_key(k.as_str().unwrap()))
    {
        return false;
    }
    fields.iter().all(|(name, v)| {
        let rule = &schema["properties"][name];
        let typed = match rule["type"].as_str() {
            Some("integer") => v.as_u64().is_some_and(|n| {
                n >= rule["minimum"].as_u64().unwrap_or(0)
                    && n <= rule["maximum"].as_u64().unwrap_or(u64::MAX)
            }),
            Some("array") => v.is_array(),
            Some("object") => v.is_object(),
            Some("string") => v.is_string(),
            _ => false,
        };
        typed
            && rule["enum"]
                .as_array()
                .is_none_or(|options| options.contains(v))
    })
}

fn reply(req: &Value, control: &Control) -> Value {
    let id = &req["id"];
    let p = &req["params"];
    let result = match req["method"].as_str().unwrap_or("") {
        "initialize" => {
            json!({"protocolVersion":match p["protocolVersion"].as_str(){Some("2025-11-25")=>"2025-11-25",Some("2025-03-26")=>"2025-03-26",_=>"2025-06-18"},"capabilities":{"tools":{}},
            "serverInfo":{"name":"salem","version":env!("CARGO_PKG_VERSION")}})
        }
        "ping" => json!({}),
        "tools/list" => json!({"tools":tools()}),
        "tools/call" => {
            let Some(tool) = tools().into_iter().find(|t| t["name"] == p["name"]) else {
                return error(id, -32602, "unknown or missing tool");
            };
            let empty = json!({});
            let args = p.get("arguments").unwrap_or(&empty);
            if !valid_args(&tool["inputSchema"], args) {
                return error(id, -32602, "invalid tool arguments");
            }
            let res = store::run_controlled(p["name"].as_str().unwrap(), args, Some(control));
            if control.check().is_err() {
                return error(id, -32800, "request cancelled");
            }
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
                            v["step"] = if v["active"].is_null() {
                                args["step"].clone()
                            } else {
                                v["active"]["step"].clone()
                            };
                            v.as_object_mut().unwrap().remove("active");
                        }
                    }
                    v.to_string()
                }
                Err(e) => {
                    let message = e.to_string();
                    let kind = match message.as_str() {
                        "revision mismatch" | "operation_id conflict" => "conflict",
                        "no plan in current directory" | "unknown task" => "not_found",
                        _ => "operation_failed",
                    };
                    return json!({"jsonrpc":"2.0","id":id,"result":{"isError":true,
                      "content":[{"type":"text","text":message}],"_meta":{"salem/error":kind}}});
                }
            };
            json!({"isError":failed,"content":[{"type":"text","text":text}]})
        }
        _ => {
            return json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":"unknown method or tool"}})
        }
    };
    json!({"jsonrpc":"2.0","id":id,"result":result})
}

fn send(value: &Value) -> Result<()> {
    let mut out = io::stdout().lock();
    writeln!(out, "{value}")?;
    out.flush()?;
    Ok(())
}

pub fn serve() -> Result<()> {
    let pending = Arc::new(Mutex::new(HashMap::<String, Arc<Control>>::new()));
    let requests = Arc::clone(&pending);
    let (tx, rx) = mpsc::channel::<(Value, Arc<Control>)>();
    let worker = std::thread::spawn(move || -> Result<()> {
        for (req, token) in rx {
            let mut response = if token.check().is_err() {
                error(&req["id"], -32800, "request cancelled")
            } else {
                reply(&req, &token)
            };
            let mut map = requests.lock().unwrap();
            if token.check().is_err() {
                response = error(&req["id"], -32800, "request cancelled");
            }
            map.remove(&req["id"].to_string());
            drop(map);
            send(&response)?;
        }
        Ok(())
    });
    for line in io::stdin().lock().split(b'\n') {
        let Ok(req) = crate::strict::parse(&line?) else {
            send(&error(&Value::Null, -32700, "parse error"))?;
            continue;
        };
        let id = &req["id"];
        if req["jsonrpc"] != "2.0"
            || !req["method"].is_string()
            || (req.get("id").is_some() && !(id.is_string() || id.is_i64() || id.is_u64()))
        {
            send(&error(&Value::Null, -32600, "invalid request"))?;
            continue;
        }
        if req.get("id").is_none() {
            if req["method"] == "notifications/cancelled" {
                if let Some(token) = pending
                    .lock()
                    .unwrap()
                    .get(&req["params"]["requestId"].to_string())
                {
                    token.cancel();
                }
            }
            continue;
        }
        if req.get("params").is_some_and(|p| !p.is_object()) {
            send(&error(id, -32602, "invalid params"))?;
            continue;
        }
        let token = Arc::new(Control::default());
        {
            let mut map = pending.lock().unwrap();
            if map.contains_key(&id.to_string()) {
                drop(map);
                send(&error(id, -32600, "duplicate pending ID"))?;
                continue;
            }
            if map.len() >= 256 {
                drop(map);
                send(&error(id, -32000, "request queue full"))?;
                continue;
            }
            map.insert(id.to_string(), Arc::clone(&token));
        }
        tx.send((req, token))
            .map_err(|_| anyhow::anyhow!("MCP worker stopped"))?;
    }
    drop(tx);
    worker
        .join()
        .map_err(|_| anyhow::anyhow!("MCP worker panicked"))?
}
