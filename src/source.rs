use super::{check::scoped, State};
use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};
use std::{collections::BTreeSet, path::Path, sync::OnceLock};
use tiktoken_rs::CoreBPE;

pub fn tokens(text: &str) -> usize {
    static ENCODER: OnceLock<CoreBPE> = OnceLock::new();
    ENCODER
        .get_or_init(|| tiktoken_rs::o200k_base().expect("embedded o200k_base"))
        .encode_ordinary(text)
        .len()
}

fn excerpts(base: &Path, file: &str, wanted: &BTreeSet<String>) -> Result<Vec<Value>> {
    let lang: tree_sitter::Language = match Path::new(file).extension().and_then(|s| s.to_str()) {
        Some("rs") => tree_sitter_rust::LANGUAGE.into(),
        Some("py") => tree_sitter_python::LANGUAGE.into(),
        Some("ts") => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
        Some("tsx") => tree_sitter_typescript::LANGUAGE_TSX.into(),
        _ => return Ok(Vec::new()),
    };
    let path = scoped(base, file)?;
    ensure!(path.metadata()?.len() <= 2_000_000, "source exceeds 2 MB");
    let text = std::fs::read_to_string(path)?;
    let mut parser = tree_sitter::Parser::new();
    parser.set_language(&lang)?;
    let tree = parser
        .parse(&text, None)
        .context("source cannot be parsed")?;
    let mut stack = vec![tree.root_node()];
    let mut result = Vec::new();
    while let Some(node) = stack.pop() {
        if matches!(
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
        ) {
            if let Some(name) = node.child_by_field_name("name") {
                let symbol = &text[name.byte_range()];
                if wanted.contains(symbol) {
                    ensure!(
                        node.byte_range().len() <= 64 * 1024,
                        "symbol too large for inline context"
                    );
                    result.push(json!({"file":file,"symbol":symbol,"line":node.start_position().row+1,"code":&text[node.byte_range()]}));
                }
            }
        }
        let mut cursor = node.walk();
        stack.extend(node.named_children(&mut cursor));
    }
    Ok(result)
}

impl State {
    pub(crate) fn compile(&self, base: &Path, args: &Value) -> Result<Value> {
        let id = args["id"].as_str().context("task ID required")?;
        let task = self.tasks.get(id).context("unknown task")?;
        let mut data = self.context(id)?;
        data["revision"] = json!(self.revision);
        let mut defs = json!({"requirements":{},"decisions":{}});
        for (kind, names) in [
            ("requirements", &task.requirements),
            ("decisions", &task.decisions),
        ] {
            for name in names {
                if let Some(def) = self.registry[kind].get(name) {
                    defs[kind][name] = def.clone();
                }
            }
        }
        data["registry"] = defs;
        if let Some(request) = args.get("symbols") {
            let symbols: BTreeSet<String> = serde_json::from_value(request.clone())?;
            ensure!(
                !symbols.is_empty() && symbols.len() <= 32,
                "request 1..32 symbols"
            );
            let mut selected = Vec::new();
            for file in task.files.iter().collect::<BTreeSet<_>>() {
                selected.extend(excerpts(base, file, &symbols)?);
            }
            for name in &symbols {
                ensure!(
                    selected.iter().any(|v| v["symbol"].as_str() == Some(name)),
                    "unresolved symbol {name}"
                );
            }
            data["excerpts"] = json!(selected);
        }
        let key = blake3::hash(&serde_json::to_vec(&data)?)
            .to_hex()
            .to_string();
        if args["known"] == key {
            data = json!({"unchanged":true,"revision":self.revision});
        }
        data["fingerprint"] = json!(key);
        let encoded = data.to_string();
        if let Some(b) = args.get("budget_tokens") {
            ensure!(
                tokens(&encoded) as u64 <= b.as_u64().unwrap_or_default(),
                "mandatory context exceeds token budget"
            );
        }
        if let Some(b) = args.get("budget_bytes") {
            ensure!(
                encoded.len() as u64 <= b.as_u64().unwrap_or_default(),
                "mandatory context exceeds byte budget"
            );
        }
        Ok(data)
    }
}
