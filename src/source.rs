#[path = "packets.rs"]
mod packets;
#[path = "rotation.rs"]
mod rotation;
use super::{check::scoped, State};
use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};
use std::{collections::BTreeSet, path::Path, sync::OnceLock};
use tiktoken_rs::CoreBPE;

pub fn tokens(text: &str) -> usize {
    static ENCODER: OnceLock<CoreBPE> = OnceLock::new();
    // Share only digests and counts across MCP requests, never source text.
    static COUNTS: std::sync::Mutex<VecDeque<(blake3::Hash, usize)>> =
        std::sync::Mutex::new(VecDeque::new());
    let key = blake3::hash(text.as_bytes());
    if let Ok(cache) = COUNTS.lock() {
        if let Some((_, value)) = cache.iter().find(|(k, _)| *k == key) {
            return *value;
        }
    }
    let count = ENCODER
        .get_or_init(|| tiktoken_rs::o200k_base().expect("embedded o200k_base"))
        .encode_ordinary(text)
        .len();
    if let Ok(mut cache) = COUNTS.lock() {
        cache.truncate(255);
        cache.push_front((key, count));
    }
    count
}

use std::{cell::RefCell, collections::VecDeque, ops::Range, rc::Rc};

struct Declaration {
    name: Range<usize>,
    body: Range<usize>,
    signature: Range<usize>,
    line: usize,
}

type Key = (u8, blake3::Hash);
type Index = Rc<Vec<Declaration>>;

thread_local! {
    static INDEXES: RefCell<VecDeque<(Key, Index)>> = const { RefCell::new(VecDeque::new()) };
}

fn indexed(key: Key, build: impl FnOnce() -> Result<Vec<Declaration>>) -> Result<Index> {
    INDEXES.with(|slot| {
        let mut entries = slot.borrow_mut();
        if let Some(pos) = entries.iter().position(|(k, _)| *k == key) {
            let hit = entries.remove(pos).unwrap();
            let index = Rc::clone(&hit.1);
            entries.push_front(hit);
            return Ok(index);
        }
        let index = Rc::new(build()?);
        if index.len() <= 4096 {
            entries.truncate(63);
            entries.push_front((key, Rc::clone(&index)));
        }
        Ok(index)
    })
}

pub(super) type Digests = std::collections::BTreeMap<String, Vec<String>>;
pub(super) fn signatures(file: &str, text: &str) -> (Digests, Digests) {
    let (mode, lang): (u8, tree_sitter::Language) =
        match Path::new(file).extension().and_then(|s| s.to_str()) {
            Some("rs") => (0, tree_sitter_rust::LANGUAGE.into()),
            Some("py") => (1, tree_sitter_python::LANGUAGE.into()),
            Some("ts") => (2, tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into()),
            Some("tsx") => (3, tree_sitter_typescript::LANGUAGE_TSX.into()),
            _ => return Default::default(),
        };
    let mut result = Digests::new();
    let mut bodies = Digests::new();
    if let Ok(index) = indexed((mode, blake3::hash(text.as_bytes())), || {
        declarations(lang, text, file, &[])
    }) {
        for node in index.iter().take(4096) {
            let name = &text[node.name.clone()];
            if name.len() <= 128 && name.chars().all(|c| c.is_alphanumeric() || c == '_') {
                bodies.entry(name.to_owned()).or_default().push(
                    blake3::hash(text[node.body.clone()].as_bytes())
                        .to_hex()
                        .to_string(),
                );
                result.entry(name.to_owned()).or_default().push(
                    blake3::hash(text[node.signature.clone()].trim().as_bytes())
                        .to_hex()
                        .to_string(),
                );
            }
        }
    }
    for values in result.values_mut() {
        values.sort();
    }
    (result, bodies)
}

fn excerpts(
    base: &Path,
    file: &str,
    wanted: &BTreeSet<String>,
    forbidden: &[String],
) -> Result<Vec<Value>> {
    let (mode, lang): (u8, tree_sitter::Language) =
        match Path::new(file).extension().and_then(|s| s.to_str()) {
            Some("rs") => (0, tree_sitter_rust::LANGUAGE.into()),
            Some("py") => (1, tree_sitter_python::LANGUAGE.into()),
            Some("ts") => (2, tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into()),
            Some("tsx") => (3, tree_sitter_typescript::LANGUAGE_TSX.into()),
            _ if forbidden.is_empty() => return Ok(Vec::new()),
            _ => anyhow::bail!("unsupported language for import check: {file}"),
        };
    let path = scoped(base, file)?;
    ensure!(path.metadata()?.len() <= 2_000_000, "source exceeds 2 MB");
    let text = std::fs::read_to_string(path)?;
    let build = || declarations(lang, &text, file, forbidden);
    let index = if forbidden.is_empty() {
        indexed((mode, blake3::hash(text.as_bytes())), build)?
    } else {
        build()?;
        return Ok(Vec::new());
    };
    let mut result = Vec::new();
    for decl in index.iter() {
        let symbol = &text[decl.name.clone()];
        if wanted.contains(symbol) {
            ensure!(
                decl.body.len() <= 64 * 1024,
                "symbol too large for inline context"
            );
            result.push(json!({"file":file,"symbol":symbol,"line":decl.line,"code":&text[decl.body.clone()]}));
        }
    }
    Ok(result)
}

fn declarations(
    lang: tree_sitter::Language,
    text: &str,
    file: &str,
    forbidden: &[String],
) -> Result<Vec<Declaration>> {
    let mut parser = tree_sitter::Parser::new();
    parser.set_language(&lang)?;
    let tree = parser
        .parse(text, None)
        .context("source cannot be parsed")?;
    ensure!(
        forbidden.is_empty() || !tree.root_node().has_error(),
        "cannot verify invalid syntax"
    );
    let mut stack = vec![tree.root_node()];
    let mut result = Vec::new();
    while let Some(node) = stack.pop() {
        if !forbidden.is_empty()
            && matches!(
                node.kind(),
                "use_declaration"
                    | "extern_crate_declaration"
                    | "import_statement"
                    | "import_from_statement"
                    | "export_statement"
            )
        {
            let raw = &text[node.byte_range()];
            for rule in forbidden {
                ensure!(
                    !raw.split(|c: char| !c.is_alphanumeric() && c != '_')
                        .any(|segment| segment == rule),
                    "forbidden import {rule} in {file}"
                );
            }
        }
        if forbidden.is_empty()
            && matches!(
                node.kind(),
                "function_item"
                    | "struct_item"
                    | "enum_item"
                    | "trait_item"
                    | "type_item"
                    | "const_item"
                    | "function_definition"
                    | "class_definition"
                    | "class_declaration"
                    | "function_declaration"
                    | "method_definition"
                    | "interface_declaration"
                    | "type_alias_declaration"
                    | "variable_declarator"
            )
        {
            if let Some(name) = node.child_by_field_name("name") {
                result.push(Declaration {
                    name: name.byte_range(),
                    body: node.byte_range(),
                    signature: node.start_byte()
                        ..node
                            .child_by_field_name("body")
                            .map_or(node.end_byte(), |n| n.start_byte()),
                    line: node.start_position().row + 1,
                });
            }
        }
        let mut cursor = node.walk();
        stack.extend(node.named_children(&mut cursor));
    }
    Ok(result)
}

// Stateless acknowledgments bind the retained context to a caller-provided session.
// Preserve the original digest for clients using only exact, sessionless reuse.
fn fingerprint(data: &Value, args: &Value) -> Result<String> {
    let bytes = if let Some(session) = args.get("session") {
        let plan = args["plan_id"].as_str().unwrap_or("default");
        // The envelope always carries the current workspace revision. Bind
        // reuse to the actual task state and returned evidence, not other work.
        let stable: std::collections::BTreeMap<_, _> = data
            .as_object()
            .context("invalid context")?
            .iter()
            .filter(|(k, _)| k.as_str() != "revision")
            .collect();
        serde_json::to_vec(&("salem/context/2", plan, session, stable))?
    } else {
        serde_json::to_vec(data)?
    };
    Ok(blake3::hash(&bytes).to_hex().to_string())
}

fn response(mut data: Value, args: &Value) -> Result<Value> {
    let key = fingerprint(&data, args)?;
    if args["known"] == key {
        return Ok(json!({"unchanged":true,"revision":data["revision"],"fingerprint":key}));
    }
    // Reconstruct the acknowledged base locally. Only symbol expansion at this
    // same contract can omit the mandatory fields of the contract.
    if args.get("session").is_some() && args["known"].is_string() {
        if let Some(excerpts) = data.as_object_mut().unwrap().remove("excerpts") {
            if args["known"] == fingerprint(&data, args)? {
                return Ok(json!({"id":data["id"],"revision":data["revision"],
                    "base":args["known"],"delta":{"excerpts":excerpts},"fingerprint":key}));
            }
            data["excerpts"] = excerpts;
        }
    }
    data["fingerprint"] = json!(key);
    Ok(data)
}

impl State {
    pub(crate) fn enforce(&self, base: &Path, args: &Value, op: &str) -> Result<()> {
        let id = if op == "complete" {
            self.active.as_deref()
        } else {
            args["id"].as_str()
        };
        if let Some(task) = id.and_then(|key| self.tasks.get(key)) {
            if !task.forbid_imports.is_empty() {
                ensure!(!task.files.is_empty(), "missing files for import policy");
                for file in &task.files {
                    excerpts(base, file, &BTreeSet::new(), &task.forbid_imports)?;
                }
            }
        }
        Ok(())
    }

    fn contract(&self, id: &str) -> Result<Value> {
        let task = self.tasks.get(id).context("unknown task")?;
        let mut data = self.context(id)?;
        data["revision"] = json!(self.revision);
        let mut defs = json!({"requirements":{},"decisions":{}});
        for name in &task.requirements {
            if let Some(def) = self.registry["requirements"].get(name) {
                defs["requirements"][name] = def.clone();
            }
        }
        data["registry"] = defs;
        let scoped = self.decision_lookup(&json!({"task":id}))?;
        data["registry"]["decisions"] = scoped["decisions"].clone();
        if scoped["warnings"]
            .as_array()
            .is_some_and(|warnings| !warnings.is_empty())
        {
            data["decision_warnings"] = scoped["warnings"].clone();
        }
        Ok(data)
    }

    pub(crate) fn compile(&self, base: &Path, args: &Value) -> Result<Value> {
        let id = args["id"].as_str().context("task ID required")?;
        if let Some(session) = args.get("session") {
            ensure!(
                session
                    .as_str()
                    .is_some_and(|s| !s.trim().is_empty() && s.chars().count() <= 128),
                "session must be a nonblank string of up to 128 characters"
            );
        }
        let mut data = self.contract(id)?;
        if let Some(request) = args.get("symbols") {
            let symbols: BTreeSet<String> = serde_json::from_value(request.clone())?;
            ensure!(
                !symbols.is_empty() && symbols.len() <= 32,
                "request 1..32 symbols"
            );
            let mut selected = Vec::new();
            for file in self.tasks[id].files.iter().collect::<BTreeSet<_>>() {
                selected.extend(excerpts(base, file, &symbols, &[])?);
            }
            for name in &symbols {
                ensure!(
                    selected.iter().any(|v| v["symbol"].as_str() == Some(name)),
                    "unresolved symbol {name}"
                );
            }
            data["excerpts"] = json!(selected);
        }
        if args.get("role").is_some() {
            data = self.packet(base, args, data)?;
            rotation::rotate(base, args, &mut data)?;
        } else {
            ensure!(
                args.get("reuse").is_none() && args.get("retained").is_none(),
                "reuse requires role"
            );
        }
        let mandatory_base = (args.get("session").is_some()
            && args["known"].is_string()
            && data.get("excerpts").is_some())
        .then(|| data.clone());
        let mut data = response(data, args)?;
        let bytes = args
            .get("budget_bytes")
            .map(|v| v.as_u64().unwrap_or_default());
        let token_limit = args
            .get("budget_tokens")
            .map(|v| v.as_u64().unwrap_or_default());
        if bytes.is_some() || token_limit.is_some() {
            let encoded = data.to_string();
            let over_bytes = bytes.is_some_and(|n| encoded.len() as u64 > n);
            let over_tokens = token_limit.is_some_and(|n| tokens(&encoded) as u64 > n);
            if over_bytes || over_tokens {
                let size = |s: &str| json!({"budget_bytes":s.len(),"budget_tokens":tokens(s)});
                let mut recovery = json!({"error":"context_overflow","id":id,"revision":self.revision,
                    "required":size(&encoded),"action":"increase_budget_or_split_task"});
                if args.get("role").is_some() {
                    recovery["mandatory"] = size(&encoded);
                    recovery["protected"] = json!([
                        "objective",
                        "acceptance",
                        "constraints",
                        "ancestors",
                        "registry",
                        "intent",
                        "last_check",
                        "requirements",
                        "decisions",
                        "prerequisites",
                        "dependencies",
                        "evidence"
                    ]);
                }
                if let Some(delta) = data.get_mut("delta") {
                    // A split of a valid delta uses the same retained base.
                    let excerpts = delta["excerpts"].take();
                    data = mandatory_base.context("missing delta base")?;
                    data["excerpts"] = excerpts;
                }
                if let Some(excerpts) = data.as_object_mut().unwrap().remove("excerpts") {
                    data.as_object_mut().unwrap().remove("fingerprint");
                    let mut groups = std::collections::BTreeMap::<String, Vec<&Value>>::new();
                    for row in excerpts.as_array().unwrap() {
                        groups
                            .entry(row["symbol"].as_str().unwrap().to_owned())
                            .or_default()
                            .push(row);
                    }
                    let mut requests = Vec::new();
                    let mut all_fit = true;
                    for (name, rows) in groups {
                        let mut part = data.clone();
                        part["excerpts"] = json!(rows);
                        let required = size(&response(part, args)?.to_string());
                        let fits = bytes
                            .is_none_or(|n| required["budget_bytes"].as_u64().unwrap() <= n)
                            && token_limit
                                .is_none_or(|n| required["budget_tokens"].as_u64().unwrap() <= n);
                        all_fit &= fits;
                        requests.push(json!({"symbols":[name],"required":required,"fits":fits}));
                    }
                    recovery["mandatory"] = size(&response(data, args)?.to_string());
                    recovery["parts"] = json!(requests);
                    if all_fit {
                        recovery["action"] = json!("request_symbols_separately");
                    }
                }
                anyhow::bail!("{recovery}");
            }
        }
        Ok(data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn declaration_cache_reuses_only_matching_content_and_language() -> Result<()> {
        INDEXES.with(|slot| slot.borrow_mut().clear());
        let hash = blake3::hash(b"fn a() {}");
        let first = indexed((0, hash), || Ok(vec![]))?;
        let same = indexed((0, hash), || panic!("unexpected parse"))?;
        assert!(Rc::ptr_eq(&first, &same));
        for key in [(1, hash), (0, blake3::hash(b"fn b() {}"))] {
            assert!(!Rc::ptr_eq(&first, &indexed(key, || Ok(vec![]))?));
        }
        for n in 0..70u8 {
            indexed((0, blake3::hash(&[n])), || Ok(vec![]))?;
        }
        INDEXES.with(|slot| assert_eq!(slot.borrow().len(), 64));
        assert!(indexed((0, hash), || anyhow::bail!("parse failed")).is_err());
        Ok(())
    }
}
