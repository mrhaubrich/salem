use super::{nonempty, source, State, Task};
use anyhow::{ensure, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Component, Path},
};

#[derive(Clone, Default, Serialize, Deserialize)]
struct Stamp {
    digest: String,
    identity: String,
    symbols: source::Digests,
    #[serde(default)]
    bodies: source::Digests,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub(super) struct Tracking {
    files: BTreeMap<String, Stamp>,
    pub(super) review: BTreeMap<String, Vec<Value>>,
}

fn safe(file: &str) -> bool {
    let p = Path::new(file);
    !file.is_empty()
        && !file.contains('\\')
        && p.components().all(|c| matches!(c, Component::Normal(_)))
        && !file
            .split('/')
            .any(|s| matches!(s, ".git" | ".hg" | ".svn" | ".salem" | "." | ""))
}

fn stamp(base: &Path, file: &str) -> Stamp {
    let mut result = Stamp::default();
    let Ok(path) = super::check::scoped(base, file) else {
        return result;
    };
    let Ok(metadata) = path.metadata() else {
        return result;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if metadata.nlink() == 1 {
            result.identity =
                blake3::hash(format!("{}:{}", metadata.dev(), metadata.ino()).as_bytes())
                    .to_hex()
                    .to_string();
        }
    }
    if metadata.len() <= 2_000_000 {
        if let Ok(bytes) = fs::read(path) {
            result.digest = blake3::hash(&bytes).to_hex().to_string();
            if let Ok(text) = std::str::from_utf8(&bytes) {
                (result.symbols, result.bodies) = source::signatures(file, text);
            }
        }
    } else if let Ok(mut f) = fs::File::open(path) {
        let mut h = blake3::Hasher::new();
        if h.update_reader(&mut f).is_ok() {
            result.digest = h.finalize().to_hex().to_string();
        }
    }
    result
}

fn word(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | '/')
}
fn boundary(tail: &str) -> bool {
    !tail.starts_with(word) || (tail.starts_with('.') && !tail[1..].starts_with(word))
}
fn mentions(text: &str, name: &str) -> bool {
    text.match_indices(name)
        .any(|(i, _)| !text[..i].ends_with(word) && boundary(&text[i + name.len()..]))
}
// Plain lowercase words are ambiguous in instructions. Require code notation
// for these, while keeping standalone snake_case and mixed-case identifiers.
fn mentions_symbol(text: &str, name: &str) -> bool {
    text.match_indices(name).any(|(i, _)| {
        let before = &text[..i];
        let after = &text[i + name.len()..];
        let ident = |c: char| c.is_alphanumeric() || c == '_';
        let qualified = before
            .strip_suffix('.')
            .or_else(|| before.strip_suffix("::"))
            .is_some_and(|prefix| prefix.ends_with(ident));
        let chained = qualified
            && after
                .strip_prefix('.')
                .is_some_and(|tail| tail.starts_with(ident));
        (qualified || !before.ends_with(word))
            && (boundary(after) || chained)
            && (qualified
                || (before.ends_with('`') && after.starts_with('`'))
                || after.trim_start().starts_with('(')
                || before.split_whitespace().next_back() == Some("import")
                || !name.chars().all(char::is_lowercase))
    })
}
fn prose(t: &Task) -> impl Iterator<Item = &String> {
    [&t.objective, &t.acceptance]
        .into_iter()
        .chain(&t.steps)
        .chain(&t.constraints)
}
fn references(t: &Task, path: &str) -> bool {
    t.files.iter().any(|p| p == path) || prose(t).any(|text| mentions(text, path))
}

fn moved(base: &Path, from: &str, old: &Stamp) -> Option<String> {
    if old.identity.is_empty() || base.join(from).symlink_metadata().is_ok() {
        return None;
    }
    let mut stack = vec![base.to_owned()];
    let mut count = 0;
    while let Some(dir) = stack.pop() {
        let Ok(entries) = dir.read_dir() else {
            continue;
        };
        for entry in entries.flatten() {
            count += 1;
            if count > 20000 {
                return None;
            }
            let path = entry.path();
            let kind = entry.file_type().ok()?;
            if entry.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            if kind.is_dir() {
                if !matches!(
                    entry.file_name().to_str(),
                    Some("target" | "node_modules" | "vendor" | "build" | "dist")
                ) {
                    stack.push(path);
                }
                continue;
            }
            if !kind.is_file() || path.extension() != Path::new(from).extension() {
                continue;
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                let meta = entry.metadata().ok()?;
                let identity = blake3::hash(format!("{}:{}", meta.dev(), meta.ino()).as_bytes())
                    .to_hex()
                    .to_string();
                if meta.nlink() != 1 || identity != old.identity {
                    continue;
                }
            }
            let name = path.strip_prefix(base).ok()?.to_str()?;
            if safe(name) && stamp(base, name).digest == old.digest {
                return Some(name.to_owned());
            }
        }
    }
    None
}

// Search once per scan, only after a tracked declaration disappears.
// An incomplete search never establishes a unique match.
#[derive(Default)]
struct Locations {
    hits: BTreeMap<String, Vec<(String, String)>>,
    incomplete: bool,
}

impl Locations {
    fn search(base: &Path) -> Self {
        let mut out = Self::default();
        let mut stack = vec![base.to_path_buf()];
        let mut remaining = 64_000_000u64;
        let mut entries = 0;
        while let Some(dir) = stack.pop() {
            let Ok(items) = dir.read_dir() else {
                out.incomplete = true;
                continue;
            };
            for item in items {
                entries += 1;
                if entries > 20000 {
                    out.incomplete = true;
                    return out;
                }
                let Ok(item) = item else {
                    out.incomplete = true;
                    continue;
                };
                let path = item.path();
                if item.file_name().to_string_lossy().starts_with('.') {
                    continue;
                }
                let Ok(kind) = item.file_type() else {
                    out.incomplete = true;
                    continue;
                };
                if kind.is_dir() {
                    if !matches!(
                        item.file_name().to_str(),
                        Some("target" | "node_modules" | "vendor" | "build" | "dist")
                    ) {
                        stack.push(path);
                    }
                    continue;
                }
                if !kind.is_file()
                    || !matches!(
                        path.extension().and_then(|s| s.to_str()),
                        Some("rs" | "py" | "ts" | "tsx")
                    )
                {
                    continue;
                }
                let Some(file) = path.strip_prefix(base).ok().and_then(Path::to_str) else {
                    out.incomplete = true;
                    continue;
                };
                let size = item.metadata().map_or(u64::MAX, |m| m.len());
                if !safe(file) || size > 2_000_000 || size > remaining {
                    out.incomplete = true;
                    continue;
                }
                remaining -= size;
                let current = stamp(base, file);
                if current.digest.is_empty()
                    || current.bodies.values().map(Vec::len).sum::<usize>() >= 4096
                {
                    out.incomplete = true;
                }
                for (name, hashes) in current.bodies {
                    let hits = out.hits.entry(name).or_default();
                    for hash in hashes {
                        hits.push((file.to_owned(), hash));
                    }
                }
            }
        }
        out
    }

    fn describe(&self, path: &str, name: &str, old: &Stamp) -> Value {
        let mut matches: Vec<_> = self
            .hits
            .get(name)
            .into_iter()
            .flatten()
            .filter(|(file, _)| Path::new(file).extension() == Path::new(path).extension())
            .collect();
        matches.sort();
        let original = old.bodies.get(name);
        let kind = if self.incomplete {
            "incomplete"
        } else if matches.len() > 1 || original.is_some_and(|v| v.len() > 1) {
            "ambiguous"
        } else if matches.is_empty() {
            "missing"
        } else if original.is_none() {
            "unknown"
        } else if original.is_some_and(|v| v.first() == Some(&matches[0].1)) {
            "exact"
        } else {
            "edited"
        };
        json!({"symbol":name,"match":kind,"candidates":matches.iter().take(16).map(|(file,_)|file).collect::<Vec<_>>(),"count":matches.len()})
    }
}

fn retarget(t: &mut Task, from: &str, to: &str) {
    for path in &mut t.files {
        if path == from {
            *path = to.to_owned();
        }
    }
    for text in [&mut t.objective, &mut t.acceptance]
        .into_iter()
        .chain(&mut t.steps)
        .chain(&mut t.constraints)
    {
        let spans: Vec<_> = text
            .match_indices(from)
            .filter_map(|(i, _)| {
                (!text[..i].ends_with(word) && boundary(&text[i + from.len()..])).then_some(i)
            })
            .collect();
        for i in spans.into_iter().rev() {
            text.replace_range(i..i + from.len(), to);
        }
    }
}

impl State {
    pub(crate) fn export_plan(&self) -> Value {
        json!({"revision":0,"policy":self.policy,"tasks":self.original,"registry":self.registry})
    }
    pub(super) fn resolve(&mut self, args: &Value) -> Result<()> {
        let id = nonempty(args, "id")?;
        nonempty(args, "evidence")?;
        ensure!(
            self.tracking.review.remove(&id).is_some(),
            "task has no pending decision"
        );
        Ok(())
    }
    fn tracked(&self) -> BTreeSet<String> {
        let mut names = BTreeSet::new();
        for t in self.tasks.values() {
            names.extend(t.files.iter().filter(|f| safe(f)).cloned());
            for text in prose(t) {
                for token in text.split(|c| !word(c)) {
                    let token = token.trim_end_matches('.');
                    if token.len() <= 512
                        && safe(token)
                        && Path::new(token).extension().is_some()
                        && (token.contains('/')
                            || token.ends_with(".rs")
                            || token.ends_with(".py")
                            || token.ends_with(".ts")
                            || token.ends_with(".tsx"))
                    {
                        names.insert(token.to_owned());
                    }
                }
            }
        }
        names
    }
    pub(crate) fn must_defer(&self) -> bool {
        self.active.is_none() && !self.tracking.review.is_empty() && self.eligible().is_empty()
    }
    pub(crate) fn linked(&self, id: &str) -> Result<Value> {
        let mut ids = self.affected(id.to_owned())?;
        ids.remove(id);
        Ok(json!(ids))
    }
    pub(crate) fn active_id(&self) -> Option<String> {
        self.active.clone()
    }
    pub(crate) fn pending_review(&self, id: &str) -> bool {
        self.tracking.review.contains_key(id)
    }
    pub(crate) fn observe(
        &self,
        base: &Path,
        scan: bool,
        completed: Option<&str>,
    ) -> Result<Value> {
        let names = self.tracked();
        let mut stamps = BTreeMap::new();
        let mut changes = Vec::new();
        let mut decisions = BTreeMap::<String, Vec<Value>>::new();
        let mut moves = Vec::new();
        let mut impacted = BTreeSet::new();
        let mut locations = None;
        for path in &names {
            // Leave other workers' unfinished inputs at their last stable baseline.
            if self.claims.keys().any(|key| {
                self.tasks[key]
                    .files
                    .iter()
                    .any(|p| Path::new(path).starts_with(p))
            }) {
                continue;
            }
            let previous = self.tracking.files.get(path);
            if !scan && previous.is_some() {
                continue;
            }
            let now = stamp(base, path);
            if let Some(old) = previous {
                if old.digest == now.digest {
                    if old.identity != now.identity || old.bodies != now.bodies {
                        stamps.insert(path.clone(), now);
                    }
                    continue;
                }
                let kind = if now.digest.is_empty() {
                    "deleted"
                } else if old.digest.is_empty() {
                    "created"
                } else {
                    "modified"
                };
                let destination = if kind == "deleted" {
                    moved(base, path, old)
                } else {
                    None
                };
                let broken: Vec<_> = old
                    .symbols
                    .iter()
                    .filter(|(k, v)| now.symbols.get(*k) != Some(*v))
                    .map(|(k, _)| k)
                    .collect();
                let relocations: Vec<_> = broken
                    .iter()
                    .filter(|k| !now.symbols.contains_key(**k))
                    .map(|k| {
                        locations
                            .get_or_insert_with(|| Locations::search(base))
                            .describe(path, k, old)
                    })
                    .collect();
                let mut direct = BTreeSet::new();
                for (id, t) in &self.tasks {
                    if Some(id.as_str()) == completed {
                        continue;
                    }
                    let file = references(t, path);
                    let symbol = broken.iter().any(|name| {
                        t.uses.contains(name) || prose(t).any(|s| mentions_symbol(s, name))
                    });
                    if !file && !symbol {
                        continue;
                    }
                    direct.insert(id);
                    if let Some(to) = &destination {
                        if file
                            && !symbol
                            && self.status[id] == "pending"
                            && !self.progress.contains_key(id)
                            && !references(t, to)
                            && !self.pending_review(id)
                        {
                            moves.push(json!({"id":id,"from":path,"to":to}));
                            stamps.insert(to.clone(), stamp(base, to));
                            continue;
                        }
                    }
                    let prompt=match kind{
                        "deleted"=>"This file disappeared. Which replacement should this task use, or should its scope change?",
                        "created"=>"A referenced file now exists. Is this work still needed, or should its acceptance be reviewed?",
                        _=>"A referenced implementation or declaration changed. Which instructions or checks need updating?"
                    };
                    decisions.entry(id.clone()).or_default().push(json!({"file":path,"kind":kind,"destination":destination,"symbols":broken,"relocations":relocations,"question":prompt}));
                }
                impacted.extend(direct.iter().map(|id| (*id).clone()));
                changes.push(json!({"file":path,"kind":kind,"destination":destination,"symbols":broken,"relocations":relocations,"direct":direct}));
            }
            stamps.insert(path.clone(), now);
        }
        if !impacted.is_empty() {
            for id in self.order()? {
                if self.tasks[&id]
                    .requires
                    .iter()
                    .any(|dep| impacted.contains(dep))
                {
                    impacted.insert(id);
                }
            }
        }
        Ok(
            json!({"stamps":stamps,"changes":changes,"affected":impacted,"moves":moves,"decisions":decisions}),
        )
    }
    pub(crate) fn adapt(&mut self, delta: &Value) -> Result<()> {
        let updates: BTreeMap<String, Stamp> = serde_json::from_value(delta["stamps"].clone())?;
        self.tracking.files.extend(updates);
        for action in delta["moves"]
            .as_array()
            .ok_or_else(|| anyhow::anyhow!("invalid adaptation"))?
        {
            let id = nonempty(action, "id")?;
            let from = nonempty(action, "from")?;
            let to = nonempty(action, "to")?;
            ensure!(safe(&to), "unsafe destination");
            for task in self
                .tasks
                .values_mut()
                .chain(&mut self.original)
                .filter(|t| t.id == id)
            {
                retarget(task, &from, &to);
            }
        }
        let decisions: BTreeMap<String, Vec<Value>> =
            serde_json::from_value(delta["decisions"].clone())?;
        let mut invalid = BTreeSet::new();
        for (id, questions) in decisions {
            self.tracking
                .review
                .entry(id.clone())
                .or_default()
                .extend(questions);
            invalid.insert(id);
        }
        if !invalid.is_empty() {
            for id in self.order()? {
                if self.tasks[&id].requires.iter().any(|k| invalid.contains(k)) {
                    invalid.insert(id.clone());
                }
                if invalid.contains(&id) {
                    self.claims.remove(&id);
                    if self.status[&id] != "blocked" {
                        self.status.insert(id.clone(), "pending".into());
                    }
                    self.progress.remove(&id);
                    self.evidence.remove(&id);
                    self.failures.remove(&id);
                }
            }
        }
        let names = self.tracked();
        self.tracking.files.retain(|key, _| names.contains(key));
        Ok(())
    }
}
