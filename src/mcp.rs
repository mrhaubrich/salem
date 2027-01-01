use crate::store;
use anyhow::Result;
use serde_json::{json, Value};
use std::io::{self, BufRead, Write};

fn tools() -> Vec<Value> {
    [
        ("benchmark-report","Summarize paired benchmark observations",vec!["report"]),
        ("policy-evaluate","Compare and replay reviewed versioned execution policies without dispatch",vec!["report"]),
        ("update","Inspect release compatibility and check under the existing update policy",vec!["report"]),
        ("guard","Inspect or reserve local execution budgets, settle usage and classify failures",vec!["report"]),
        ("execution_observe","Submit one finalized measured task only with existing explicit expanded consent",vec!["observation"]),
        ("intentions","Inspect intent history, baseline differences and task fidelity",vec![]),
        ("intention","Record a proposal, owner decision or per-task validation",vec!["revision","action","key","actor","reason"]),
        ("recovery","Inspect durable checkpoints and unresolved effects",vec![]),
        ("artifacts","Register or inspect portable assets",vec!["action"]),
        ("handoff","Record a versioned role result",vec!["revision","id","role","version","contract","input","output","evidence"]),
        ("preflight","Inspect eligibility and refresh role advice without claiming",vec!["id"]),
        ("advise","Resolve model and reasoning for one role or all roles without dispatch",vec!["task"]),
        ("roadmap","Inspect releases, gates, history and optional comparison",vec![]),
        ("release-set","Set ordered release contracts",vec!["revision","releases"]),
        ("release-record","Checkpoint a release or record a reviewed external outcome",vec!["revision","id","action","evidence"]),
        ("claim","Reserve a disjoint ready task for one worker",vec!["revision","id","worker","lease_seconds"]),
        ("capabilities","Show host and required platform evidence",vec![]),
        ("knowledge","Negotiate optional task-scoped knowledge through the host",vec!["id"]),
        ("recalculate","Dry-run role pipelines and preview portable task changes",vec![]),
        ("optimize","Preview parallelism and review proposed dependencies",vec![]),
        ("migration-status","Check journal migration",vec![]),
        ("migration-preview","Preview journal migration",vec![]),
        ("attest","Record local platform evidence",vec!["revision","id","evidence"]),
        ("proof-export","Export platform evidence",vec!["id"]),
        ("proof-import","Accept reviewed platform evidence",vec!["revision","id","proof","approve"]),
        ("batch","Preview compatible tasks with disjoint declared files",vec![]),
        ("intent","Journal planned external effect before starting",vec!["revision","key","note"]),
        ("reconcile","Resolve a pending effect as applied or absent",vec!["revision","key","outcome","evidence"]),
        ("queue","Page task IDs and status",vec![]),
        ("versioning","Explain local storage, plan sharing and journal recovery",vec![]),
        ("export-plan","Export reviewed contracts without runtime history",vec![]),
        ("changes","Preview file and declaration impacts without applying them",vec![]),
        ("refresh","Record external changes and hold affected work for review",vec!["revision"]),
        ("resolve","Retain a reviewed contract with evidence after a file change",vec!["revision","id","evidence"]),
        ("combine","Preview a new project plan from named plan exports",vec!["plan_id","sources"]),
        ("sync-export","Export a completed offline task report",vec!["id","base_revision"]),
        ("sync-preview","Review a peer report against local work",vec!["report"]),
        ("sync-apply","Accept a reviewed report pending local verification",vec!["report","revision","review"]),
        ("projects","Inspect project progress and cross-project prerequisites",vec![]),
        ("status","Inspect the current plan",vec![]),
        ("audit","Inspect stale verification inputs",vec![]),
        ("detect","List planning source candidates",vec![]),
        ("migrate","Preview an untrusted source without applying it",vec!["source"]),
        ("context","Inspect one task and its constraints",vec!["id"]),
        ("decisions","Search decision records or inspect scoped decisions for a task",vec![]),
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
                "revision"|"base_revision"|"step"=>json!({"type":"integer","minimum":0}),
                "approve"=>json!({"type":"boolean"}),
                "observation"|"proof"|"sources"|"report"=>json!({"type":"object"}),
                _=>json!({"type":"string"}),
            };
        }
        if name=="intentions" {props["profile"]=json!({"type":"object","description":"List profile domains or compare observed checks to an approved revision"});props["design"]=json!({"type":"object","description":"Resolve an approved design by task and key, route tools or compare an observation"});for k in ["key","task"]{props[k]=json!({"type":"string"});}props["compare"]=json!({"type":"object"});}
        if name=="intention" {
            props["observation"]=json!({"type":"object"});
            for k in ["target","expires"]{props[k]=json!({"type":"integer","minimum":1});}
            for k in ["task","method","outcome","evidence","deviation"]{props[k]=json!({"type":"string"});}
            props["authorized"]=json!({"type":"boolean"});
            props["content"]=json!({"type":"object"});
        }
        if matches!(name,"checkpoint"|"complete"){props["durable"]=json!({"type":"boolean"});}
        if name=="artifacts"{for key in ["id","source"]{props[key]=json!({"type":"string"});}props["revision"]=json!({"type":"integer","minimum":1});props["authorized"]=json!({"type":"boolean"});props["metadata"]=json!({"type":"object"});}
        if name=="handoff"{props["measurements"]=json!({"type":"object"});props["version"]=json!({"type":"integer","minimum":1});for key in ["input","output"]{props[key]=json!({"type":"object"});}props["worker"]=json!({"type":"string"});props["delegation"]=json!({"type":"boolean"});}
        if matches!(name,"advise"|"preflight"|"recalculate") {
            for field in ["task","catalog","refreshed_catalog","preferences","override","failures","runtime"] {
                props[field]=json!({"type":"object"});
            }
            props["budget"]=json!({"type":"string","enum":["strict","guided","flexible"]});
            props["calibration"]=json!({"type":"object"});
            props["role"]=json!({"type":"string"});
            props["profile"]=json!({"type":"string","enum":["balanced","economy","quality","performance"]});
        }
        if matches!(name,"knowledge"|"preflight"|"recalculate"){props["knowledge"]=json!({"type":"object"});}
        if name=="recalculate"{
            for k in ["task","role"]{props.as_object_mut().unwrap().remove(k);}
            for k in ["phase","class"]{props[k]=json!({"type":"string"});}
            props["ids"]=json!({"type":"array","items":{"type":"string"}});
        }
        if name=="preflight"{props.as_object_mut().unwrap().remove("task");props["known"]=json!({"type":"string"});}
        if name=="roadmap"{ for key in ["id","compare"] {props[key]=json!({"type":"string"});} }
        if matches!(name,"release-set"|"plan"|"validate"){props["releases"]=json!({"type":"array","items":{"type":"object"}});}
        if name=="release-record"{
            for key in ["authorized","receipt_verified"]{props[key]=json!({"type":"boolean"});}
            props["receipt"]=json!({"type":"string"});
            props["references"]=json!({"type":"object"});
        }
        if name=="optimize"{props["id"]=json!({"type":"string"});}
        if matches!(name,"batch"|"simulate"){
            props["limit"]=json!({"type":"integer","minimum":1,"maximum":32});
            props["effort_budget"]=json!({"type":"integer","minimum":1});
            props["profile"]=json!({"type":"string","enum":["default","shortest","critical","portable"]});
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
        if matches!(name,"status"|"batch"|"projects"|"next"){props["project"]=json!({"type":"string"});}
        if matches!(name,"batch"|"next"){props["phase"]=json!({"type":"string"});}
        if matches!(name,"intent"|"reconcile"|"checkpoint"|"block"|"next"|"complete"){props["worker"]=json!({"type":"string"});}
        if !matches!(name,"preview"|"sync-apply") && required.contains(&"revision") { props["operation_id"]=json!({"type":"string"}); }
        if name=="context" {
            props["role"]=json!({"type":"string","description":"Salem handoff role for an intent-aware packet"});
            props["reuse"]=json!({"type":"object","required":["access","provider","index"],"additionalProperties":false,"properties":{"access":{"type":"string"},"provider":{"type":"string"},"index":{"type":"string"}}});
            props["retained"]=json!({"type":"array","maxItems":64,"items":{"type":"string"}});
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
            props["projects"]=json!({"type":"object"});
            props["policy"]=json!({"type":"string","enum":["global","strict","adaptive"]});
            let task=&mut props["tasks"]["items"]["properties"];
            task["origin"]=json!({"type":"object"});
            task["parent"]=json!({"type":"string"});
            task["check"]=json!({"type":"string"});
            task["effort"]=json!({"type":"integer","minimum":1});
            for field in ["risk","urgency","uncertainty"] { task[field]=json!({"type":"integer","minimum":0,"maximum":5}); }
            task["dependencies"]=json!({"type":"array","items":{"type":"object"}});
            for field in ["execution","verification","routing"]{task[field]=json!({"type":"object"});}
            for field in ["forbid_imports","provides","uses","constraints","write_symbols","read_symbols","read_files","shared_resources","files","resources","milestones","requirements","decisions"] {
                task[field]=json!({"type":"array","items":{"type":"string"}});
            }
        }
        if name=="decisions" {
            props["id"]=json!({"type":"string"});
            props["q"]=json!({"type":"string"});
            props["task"]=json!({"type":"string"});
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

// Keep the original catalog and its validation behavior for advanced clients.
// Build schemas once per server rather than once for each tool invocation.
fn everyday_tools() -> Vec<Value> {
    let mut catalog: Vec<_> = tools()
        .into_iter()
        .filter(|t| {
            matches!(
                t["name"].as_str(),
                Some("advise" | "plan" | "revise" | "status")
            )
        })
        .collect();
    for tool in &mut catalog {
        if tool["name"] == "status" {
            tool["description"] = json!("Inspect workspace health and required actions");
            tool["inputSchema"]["properties"]["verbosity"] =
                json!({"type":"string","enum":["compact","full"]});
        }
    }
    for (name, description) in [
        (
            "start",
            "Select or resume work with context. Set parallel to reserve independent assignments.",
        ),
        ("resume", "Recover assigned work and context."),
        (
            "progress",
            "Optionally record one step and note or a batch of steps.",
        ),
        (
            "finish",
            "Report completion with evidence, subject to verification.",
        ),
    ] {
        let mut props = json!({
            "revision":{"type":"integer","minimum":0},
            "plan_id":{"type":"string"},
            "operation_id":{"type":"string"},
            "worker":{"type":"string"},
            "verbosity":{"type":"string","enum":["compact","full"]}
        });
        let mut required = Vec::new();
        if name == "start" {
            props["project"] = json!({"type":"string"});
            props["phase"] = json!({"type":"string"});
            props["limit"] = json!({"type":"integer","minimum":1,"maximum":32});
            props["parallel"] = json!({"oneOf":[{"const":true},props["limit"]]});
        } else {
            for key in ["id", "task_id"] {
                props[key] = json!({"type":"string"});
            }
        }
        if name != "finish" {
            props["lease_seconds"] = json!({"type":"integer","minimum":1,"maximum":86400});
        }
        if matches!(name, "progress" | "finish") {
            props["durable"] = json!({"type":"boolean"});
            required.push("revision");
            props["steps"] = json!({"type":"array","items":{"type":"object",
                "required":["step","note"],"additionalProperties":false,
                "properties":{"step":{"type":"integer","minimum":1},"note":{"type":"string"}}}});
            if name == "finish" {
                required.push("evidence");
                props["evidence"] = json!({"type":"string"});
            } else {
                props["step"] = json!({"type":"integer","minimum":1});
                props["note"] = json!({"type":"string"});
            }
        }
        catalog.push(json!({"name":name,"description":description,
            "inputSchema":{"type":"object","properties":props,"required":required,"additionalProperties":false}}));
    }
    catalog
}

use std::collections::{HashMap, VecDeque};
use std::sync::{
    atomic::{AtomicU8, Ordering},
    mpsc, Arc, Mutex,
};

// Only one side may win the transition out of pending.
#[derive(Default)]
pub(crate) struct Control {
    state: AtomicU8,
    remote_check: Option<Box<dyn Fn() -> anyhow::Result<()> + Send + Sync>>,
    remote_commit: Option<Box<dyn Fn() -> anyhow::Result<()> + Send + Sync>>,
}
impl Control {
    pub(crate) fn remote(
        check: impl Fn() -> anyhow::Result<()> + Send + Sync + 'static,
        commit: impl Fn() -> anyhow::Result<()> + Send + Sync + 'static,
    ) -> Self {
        Self {
            state: AtomicU8::new(0),
            remote_check: Some(Box::new(check)),
            remote_commit: Some(Box::new(commit)),
        }
    }
    fn cancel(&self) {
        let _ = self
            .state
            .compare_exchange(0, 1, Ordering::SeqCst, Ordering::SeqCst);
    }
    pub(crate) fn check(&self) -> Result<()> {
        anyhow::ensure!(self.state.load(Ordering::SeqCst) != 1, "request cancelled");
        if let Some(check) = &self.remote_check {
            check()?;
        }
        Ok(())
    }
    pub(crate) fn commit(&self) -> Result<()> {
        anyhow::ensure!(
            self.state
                .compare_exchange(0, 2, Ordering::SeqCst, Ordering::SeqCst)
                .is_ok(),
            "request cancelled"
        );
        if let Some(commit) = &self.remote_commit {
            commit()?;
        }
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
        if name == "parallel" && rule["oneOf"].is_array() {
            return v == true || v.as_u64().is_some_and(|n| (1..=32).contains(&n));
        }
        let typed = match rule["type"].as_str() {
            Some("integer") => v.as_u64().is_some_and(|n| {
                n >= rule["minimum"].as_u64().unwrap_or(0)
                    && n <= rule["maximum"].as_u64().unwrap_or(u64::MAX)
            }),
            Some("array") => v.is_array(),
            Some("boolean") => v.is_boolean(),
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

fn reply(req: &Value, control: &Control, catalog: &[Value], everyday: bool) -> Value {
    let id = &req["id"];
    let p = &req["params"];
    let result = match req["method"].as_str().unwrap_or("") {
        "initialize" => {
            json!({"protocolVersion":match p["protocolVersion"].as_str(){Some("2025-11-25")=>"2025-11-25",Some("2025-03-26")=>"2025-03-26",_=>"2025-06-18"},"capabilities":{"tools":{}},
            "serverInfo":{"name":"salem","version":env!("CARGO_PKG_VERSION")}})
        }
        "ping" => json!({}),
        "tools/list" => json!({"tools":catalog}),
        "tools/call" => {
            let Some(tool) = catalog.iter().find(|t| t["name"] == p["name"]) else {
                return error(id, -32602, "unknown or missing tool");
            };
            let empty = json!({});
            let args = p.get("arguments").unwrap_or(&empty);
            if !valid_args(&tool["inputSchema"], args)
                || (everyday
                    && args["steps"].as_array().is_some_and(|steps| {
                        steps.iter().any(|step| {
                            !valid_args(&tool["inputSchema"]["properties"]["steps"]["items"], step)
                        })
                    }))
            {
                return error(id, -32602, "invalid tool arguments");
            }
            let op = p["name"].as_str().unwrap();
            let res = if op == "benchmark-report" {
                crate::benchmark_report::run(&args["report"])
            } else if op == "policy-evaluate" {
                crate::policy_eval::run(&args["report"])
            } else if op == "update" {
                crate::updates::run(&args["report"], false)
            } else if op == "guard" {
                crate::guard::run(&args["report"], false)
            } else if op == "execution_observe" {
                crate::telemetry::observe(&args["observation"], "mcp")
            } else if op == "advise" {
                crate::routing::advise(args)
            } else if everyday {
                crate::workflow::run(op, args, Some(control))
            } else {
                store::run_controlled(op, args, Some(control))
            };
            if control.check().is_err() {
                return error(id, -32800, "request cancelled");
            }
            crate::telemetry::record(op, args, res.as_ref().ok(), "mcp");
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

/// Exact wire counts excluding the line delimiter. No prompt, evidence, raw
/// operation ID or request text is written to diagnostics. Only recent hashes
/// are kept to recognize retry traffic within this process.
struct Usage {
    kind: &'static str,
    operation: &'static str,
    request_tokens: usize,
    estimated: bool,
    retry: bool,
    task_id: Option<String>,
}

impl Usage {
    fn measure(req: &Value, line: &[u8], recent: &mut VecDeque<blake3::Hash>) -> Self {
        let p = &req["params"];
        let args = &p["arguments"];
        let kind = match req["method"].as_str() {
            Some("tools/list") => "schema",
            Some("tools/call") => "tool",
            _ => "protocol",
        };
        let mut retry = false;
        if let Some(id) = args.get("operation_id").and_then(Value::as_str) {
            let hash = blake3::hash(
                json!([args["plan_id"].as_str().unwrap_or("default"), id])
                    .to_string()
                    .as_bytes(),
            );
            retry = recent.contains(&hash);
            if !retry {
                recent.truncate(1023);
                recent.push_front(hash);
            }
        }
        let operation = match kind {
            "schema" => "tools/list",
            "tool" => match p["name"].as_str() {
                Some("advise") => "advise",
                Some("start") => "start",
                Some("resume") => "resume",
                Some("progress") => "progress",
                Some("finish") => "finish",
                Some("next") => "next",
                Some("claim") => "claim",
                Some("checkpoint") => "checkpoint",
                Some("complete") => "complete",
                Some("status") => "status",
                Some("context") => "context",
                Some("plan") => "plan",
                Some("revise") => "revise",
                _ => "other",
            },
            _ => "protocol",
        };
        let task_id = args
            .get("id")
            .or_else(|| args.get("task_id"))
            .and_then(Value::as_str)
            .filter(|id| {
                id.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
            })
            .map(String::from);
        let text = String::from_utf8_lossy(line);
        Self {
            kind,
            operation,
            request_tokens: crate::model::source::tokens(&text),
            estimated: matches!(text, std::borrow::Cow::Owned(_)),
            retry,
            task_id,
        }
    }

    fn emit(self, response: &Value, wire: &str) {
        let payload: Value = response["result"]["content"][0]["text"]
            .as_str()
            .and_then(|text| serde_json::from_str(text).ok())
            .unwrap_or_default();
        let task_id = self
            .task_id
            .as_deref()
            .or_else(|| payload["task"]["id"].as_str())
            .or_else(|| payload["active"]["id"].as_str())
            .or_else(|| payload["id"].as_str());
        let retry = self.retry || payload["replayed"] == true;
        let fields = json!({"transport":"mcp","kind":self.kind,"operation":self.operation,"task_id":task_id,
            "encoding":"o200k_base","estimated":self.estimated,"request_tokens":self.request_tokens,
            "reply_tokens":crate::model::source::tokens(wire),"retry":retry});
        // Diagnostics must not fail a committed operation when stderr closes.
        let _ = writeln!(io::stderr().lock(), "{fields}");
    }
}

fn send(value: &Value, usage: Option<Usage>) -> Result<()> {
    let wire = usage.map(|meter| {
        let wire = value.to_string();
        meter.emit(value, &wire);
        wire
    });
    let mut out = io::stdout().lock();
    if let Some(text) = wire {
        writeln!(out, "{text}")?;
    } else {
        writeln!(out, "{value}")?;
    }
    out.flush()?;
    Ok(())
}

pub fn serve() -> Result<()> {
    let everyday = std::env::args().nth(2).as_deref() == Some("--everyday");
    let catalog = if everyday { everyday_tools() } else { tools() };
    let metered = std::env::var("SALEM_USAGE").as_deref() == Ok("1");
    let mut recent = VecDeque::new();
    let pending = Arc::new(Mutex::new(HashMap::<String, Arc<Control>>::new()));
    let requests = Arc::clone(&pending);
    let (tx, rx) = mpsc::channel::<(Value, Arc<Control>, Option<Usage>)>();
    let worker = std::thread::spawn(move || -> Result<()> {
        for (req, token, usage) in rx {
            let mut response = if token.check().is_err() {
                error(&req["id"], -32800, "request cancelled")
            } else {
                reply(&req, &token, &catalog, everyday)
            };
            let mut map = requests.lock().unwrap();
            if token.check().is_err() {
                response = error(&req["id"], -32800, "request cancelled");
            }
            map.remove(&req["id"].to_string());
            drop(map);
            send(&response, usage)?;
        }
        Ok(())
    });
    for line in io::stdin().lock().split(b'\n') {
        let line = line?;
        let Ok(req) = crate::strict::parse(&line) else {
            let usage = metered.then(|| Usage::measure(&Value::Null, &line, &mut recent));
            send(&error(&Value::Null, -32700, "parse error"), usage)?;
            continue;
        };
        let usage = metered.then(|| Usage::measure(&req, &line, &mut recent));
        let id = &req["id"];
        if req["jsonrpc"] != "2.0"
            || !req["method"].is_string()
            || (req.get("id").is_some() && !(id.is_string() || id.is_i64() || id.is_u64()))
        {
            send(&error(&Value::Null, -32600, "invalid request"), usage)?;
            continue;
        }
        if req.get("id").is_none() {
            if let Some(meter) = usage {
                meter.emit(&Value::Null, "");
            }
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
            send(&error(id, -32602, "invalid params"), usage)?;
            continue;
        }
        let token = Arc::new(Control::default());
        {
            let mut map = pending.lock().unwrap();
            if map.contains_key(&id.to_string()) {
                drop(map);
                send(&error(id, -32600, "duplicate pending ID"), usage)?;
                continue;
            }
            if map.len() >= 256 {
                drop(map);
                send(&error(id, -32000, "request queue full"), usage)?;
                continue;
            }
            map.insert(id.to_string(), Arc::clone(&token));
        }
        tx.send((req, token, usage))
            .map_err(|_| anyhow::anyhow!("MCP worker stopped"))?;
    }
    drop(tx);
    worker
        .join()
        .map_err(|_| anyhow::anyhow!("MCP worker panicked"))?
}
