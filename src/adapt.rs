use super::{nonempty, source, State, Task};
use anyhow::{ensure, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Component, Path},
    sync::OnceLock,
};

#[derive(Clone, Default, Serialize, Deserialize)]
struct Stamp {
    digest: String,
    identity: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    parser: String,
    symbols: source::Digests,
    #[serde(default)]
    bodies: source::Digests,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub(super) struct Tracking {
    files: BTreeMap<String, Stamp>,
    // Hash unassigned sibling names. Never journal their contents.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    inventory: Option<BTreeSet<String>>,
    pub(super) review: BTreeMap<String, Vec<Value>>,
}

pub(super) fn safe(file: &str) -> bool {
    let p = Path::new(file);
    !file.is_empty()
        && !file.contains('\\')
        && p.components().all(|c| matches!(c, Component::Normal(_)))
        && !file
            .split('/')
            .any(|s| matches!(s, ".git" | ".hg" | ".svn" | ".salem" | "." | ""))
}

// The journal already retains the declaration digests for the last stable
// contents of each tracked path. Old stamps without this key are cold misses.
fn parser_key() -> &'static str {
    static VERSION: OnceLock<String> = OnceLock::new();
    VERSION.get_or_init(|| {
        let mut hash = blake3::Hasher::new();
        hash.update(include_bytes!("source.rs"));
        hash.update(include_bytes!("../Cargo.lock"));
        hash.finalize().to_hex().to_string()
    })
}

fn read_stamp<'a>(base: &Path, file: &str, previous: Option<&'a Stamp>) -> Cow<'a, Stamp> {
    let mut result = Stamp::default();
    let Ok(path) = super::check::scoped(base, file) else {
        return Cow::Owned(result);
    };
    let Ok(metadata) = path.metadata() else {
        return Cow::Owned(result);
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
        if let Ok(bytes) = fs::read(&path) {
            result.digest = blake3::hash(&bytes).to_hex().to_string();
            // A timestamp, file length or inode alone cannot prove content equality.
            if matches!(
                path.extension().and_then(|s| s.to_str()),
                Some("rs" | "py" | "ts" | "tsx")
            ) {
                if let Some(old) = previous.filter(|old| {
                    old.digest == result.digest
                        && old.identity == result.identity
                        && old.parser == parser_key()
                }) {
                    return Cow::Borrowed(old);
                }
                result.parser = parser_key().to_owned();
                if let Ok(text) = std::str::from_utf8(&bytes) {
                    (result.symbols, result.bodies) = source::signatures(file, text);
                }
            }
        }
    } else if let Ok(mut f) = fs::File::open(path) {
        let mut h = blake3::Hasher::new();
        if h.update_reader(&mut f).is_ok() {
            result.digest = h.finalize().to_hex().to_string();
        }
    }
    Cow::Owned(result)
}

// Read each tracked file or matched move destination once per observation.
// Untracked files in the relocation walk are streamed, not retained here.
struct Scan<'a> {
    base: &'a Path,
    previous: &'a BTreeMap<String, Stamp>,
    tracked: &'a BTreeSet<String>,
    seen: BTreeMap<String, Cow<'a, Stamp>>,
}

impl Scan<'_> {
    fn stamp(&mut self, file: &str) -> &Stamp {
        self.seen
            .entry(file.to_owned())
            .or_insert_with(|| read_stamp(self.base, file, self.previous.get(file)))
    }
}

// Keep discovery local to tracked source directories and bounded. Incomplete
// scans do not replace a prior baseline or generate speculative additions.
fn siblings(base: &Path, names: &BTreeSet<String>) -> Option<BTreeMap<String, String>> {
    let dirs: BTreeSet<_> = names
        .iter()
        .filter_map(|name| {
            let p = Path::new(name);
            matches!(p.extension()?.to_str()?, "rs" | "py" | "ts" | "tsx")
                .then(|| p.parent())
                .flatten()
        })
        .collect();
    if dirs.is_empty() || dirs.len() > 128 {
        return None;
    }
    let mut result = BTreeMap::new();
    let mut remaining = 4096usize;
    for dir in dirs {
        let full = base.join(dir);
        if !crate::canonical(&full).unwrap_or(false) {
            return None;
        }
        for item in fs::read_dir(full).ok()? {
            remaining = remaining.checked_sub(1)?;
            let item = item.ok()?;
            let file = dir.join(item.file_name());
            if !matches!(
                file.extension().and_then(|e| e.to_str()),
                Some("rs" | "py" | "ts" | "tsx")
            ) || !item.file_type().ok()?.is_file()
            {
                continue;
            }
            let path = file.to_str()?.replace('\\', "/");
            if !safe(&path) || path.split('/').any(|c| c.starts_with('.')) {
                continue;
            }
            result.insert(blake3::hash(path.as_bytes()).to_hex().to_string(), path);
        }
    }
    Some(result)
}

fn small_text(base: &Path, path: &str) -> Option<String> {
    let path = super::check::scoped(base, path).ok()?;
    if path.metadata().ok()?.len() > 2_000_000 {
        return None;
    }
    fs::read_to_string(path).ok()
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

fn moved(scan: &mut Scan<'_>, from: &str, old: &Stamp) -> Option<String> {
    let base = scan.base;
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
            if safe(name) && scan.stamp(name).digest == old.digest {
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
    fn search(scan: &mut Scan<'_>) -> Self {
        let base = scan.base;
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
                let temporary;
                let current = if scan.tracked.contains(file) || scan.seen.contains_key(file) {
                    scan.stamp(file)
                } else {
                    temporary = read_stamp(base, file, None);
                    &temporary
                };
                if current.digest.is_empty()
                    || current.bodies.values().map(Vec::len).sum::<usize>() >= 4096
                {
                    out.incomplete = true;
                }
                for (name, hashes) in &current.bodies {
                    let hits = out.hits.entry(name.clone()).or_default();
                    for hash in hashes {
                        hits.push((file.to_owned(), hash.clone()));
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
    for file in &mut t.read_files {
        if file == from {
            *file = to.to_owned();
        }
    }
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
        let mut plan = json!({"revision":0,"policy":self.policy,"tasks":self.original,"registry":self.registry});
        if self.mapped() {
            plan["projects"] = json!(self.projects);
        }
        self.export_releases(&mut plan);
        plan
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
        let mut files = Scan {
            base,
            previous: &self.tracking.files,
            tracked: &names,
            seen: BTreeMap::new(),
        };
        let mut updates = BTreeSet::new();
        let mut changes = Vec::new();
        let mut decisions = BTreeMap::<String, Vec<Value>>::new();
        let mut moves = Vec::new();
        let mut impacted = BTreeSet::new();
        let mut invalidated = BTreeSet::new();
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
            let now = files.stamp(path);
            if let Some(old) = previous {
                if old.digest == now.digest {
                    if old.identity != now.identity
                        || old.parser != now.parser
                        || old.bodies != now.bodies
                    {
                        updates.insert(path.clone());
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
                let broken: Vec<_> = old
                    .symbols
                    .iter()
                    .filter(|(k, v)| now.symbols.get(*k) != Some(*v))
                    .map(|(k, _)| k)
                    .collect();
                // Keep signature breaks separate from implementation edits.
                // Never infer changed behavior from a missing legacy digest.
                let edited: Vec<_> = old
                    .bodies
                    .iter()
                    .filter(|(name, hashes)| {
                        old.symbols.get(*name) == now.symbols.get(*name)
                            && now.bodies.get(*name).is_some_and(|new| new != *hashes)
                    })
                    .map(|(name, _)| name)
                    .collect();
                let missing: Vec<_> = broken
                    .iter()
                    .filter(|k| !now.symbols.contains_key(**k))
                    .collect();
                let class = match kind {
                    "created" => "created",
                    "deleted" => "deleted",
                    _ if !missing.is_empty() => "declaration_removed",
                    _ if !broken.is_empty() => "signature_changed",
                    _ if !edited.is_empty() => "body_changed",
                    _ if path.ends_with(".md") || path.ends_with(".rst") => "documentation",
                    _ => "content_changed",
                };
                let destination = if kind == "deleted" {
                    moved(&mut files, path, old)
                } else {
                    None
                };
                let relocations: Vec<_> = missing
                    .into_iter()
                    .map(|k| {
                        locations
                            .get_or_insert_with(|| Locations::search(&mut files))
                            .describe(path, k, old)
                    })
                    .collect();
                let definite_loss = class == "deleted"
                    && destination.is_none()
                    && relocations.iter().all(|r| r["match"] == "missing");
                let doc = if class == "documentation" {
                    small_text(base, path)
                } else {
                    None
                };
                // Only consider dynamic dispatch when the registry and edited
                // provider participate in the same integration contract.
                let mut dynamic = BTreeSet::new();
                if class == "declaration_removed" && path.ends_with(".py") {
                    for group in self
                        .tasks
                        .values()
                        .filter(|g| g.requires.iter().any(|k| references(&self.tasks[k], path)))
                    {
                        for id in &group.requires {
                            if self.tasks[id].files.iter().any(|file| {
                                file.ends_with(".py")
                                    && small_text(base, file).is_some_and(|s| {
                                        s.contains("globals()[") || s.contains("getattr(")
                                    })
                            }) {
                                dynamic.insert(id.as_str());
                                dynamic.insert(group.id.as_str());
                            }
                        }
                    }
                }
                let mut direct = BTreeSet::new();
                for (id, t) in &self.tasks {
                    if Some(id.as_str()) == completed {
                        continue;
                    }
                    let file = references(t, path);
                    let symbol = broken.iter().chain(&edited).any(|name| {
                        t.uses.contains(name) || prose(t).any(|s| mentions_symbol(s, name))
                    });
                    let documented = doc
                        .as_ref()
                        .is_some_and(|text| t.uses.iter().any(|name| mentions(text, name)));
                    let dispatch = dynamic.contains(id.as_str());
                    if !file && !symbol && !documented && !dispatch {
                        continue;
                    }
                    direct.insert(id);
                    if definite_loss {
                        invalidated.insert(id.clone());
                    }
                    if let Some(to) = &destination {
                        if file
                            && !symbol
                            && ((self.status[id] == "pending" && !self.progress.contains_key(id))
                                || (self.status[id] == "verified"
                                    && t.check.is_none()
                                    && t.files.iter().any(|f| f == path)))
                            && !references(t, to)
                            && !self.pending_review(id)
                        {
                            moves.push(json!({"id":id,"from":path,"to":to}));
                            updates.insert(to.clone());
                            continue;
                        }
                    }
                    let labels = broken
                        .iter()
                        .chain(&edited)
                        .take(5)
                        .map(|s| s.as_str())
                        .collect::<Vec<_>>()
                        .join(", ");
                    let prompt=match class {
                        _ if dispatch=>format!("Can dynamic dispatch in {id} still reach {labels} after the change in {path}?"),
                        "deleted" if relocations.iter().any(|r|r["match"]=="ambiguous")=>format!("Which candidate, if any, replaces {path} for {id}?"),
                        "deleted" if destination.is_some()=>format!("Should {id} follow {path} to {}?",destination.as_deref().unwrap()),
                        "deleted"=>format!("Which replacement should {id} use for deleted file {path}?"),
                        "created"=>format!("Does the new file {path} already satisfy {id}?"),
                        "signature_changed"=>format!("Is {id} compatible with the changed signature of {labels} in {path}?"),
                        "declaration_removed"=>format!("What replaces {labels} from {path} for {id}?"),
                        "body_changed"=>format!("Does the new behavior of {labels} in {path} affect the expected result for {id}?"),
                        "documentation"=>format!("Does {path} change the requirements for {id}?"),
                        _=>format!("Which checks for {id} need to be repeated after the edit to {path}?")
                    };
                    decisions.entry(id.clone()).or_default().push(json!({"file":path,"kind":kind,"classification":class,"body_changes":edited,"destination":destination,"symbols":broken,"relocations":relocations,"question":prompt}));
                }
                impacted.extend(direct.iter().map(|id| (*id).clone()));
                changes.push(json!({"file":path,"kind":kind,"classification":class,"body_changes":edited,"destination":destination,"symbols":broken,"relocations":relocations,"direct":direct}));
            }
            updates.insert(path.clone());
        }
        if !impacted.is_empty() {
            for id in self.order()? {
                if self.tasks[&id]
                    .requires
                    .iter()
                    .any(|dep| impacted.contains(dep))
                {
                    impacted.insert(id.clone());
                }
                if self.tasks[&id]
                    .requires
                    .iter()
                    .any(|dep| invalidated.contains(dep))
                {
                    invalidated.insert(id);
                }
            }
        }
        let mut extra = json!({});
        if let Some(inventory) = siblings(base, &names) {
            let keys: BTreeSet<_> = inventory.keys().cloned().collect();
            if scan {
                if let Some(old) = &self.tracking.inventory {
                    let mut fresh = Vec::new();
                    for (key, path) in &inventory {
                        if old.contains(key)
                            || names.contains(path)
                            || changes.iter().any(|v| v["destination"] == *path)
                        {
                            continue;
                        }
                        fresh.push(json!({"file":path,"question":format!("Which task, if any, should own {path}?")}));
                    }
                    if !fresh.is_empty() {
                        extra["unassigned"] = json!(fresh);
                    }
                }
            }
            if self.tracking.inventory.as_ref() != Some(&keys) {
                extra["inventory"] = json!(keys);
                if updates.is_empty() {
                    if let Some(path) = files.seen.keys().find(|p| names.contains(*p)) {
                        updates.insert(path.clone());
                    }
                }
            }
        }
        let stamps: BTreeMap<_, _> = updates
            .iter()
            .map(|path| (path, files.seen[path].as_ref()))
            .collect();
        let mut result = json!({"stamps":stamps,"changes":changes,"affected":impacted,"moves":moves,"decisions":decisions});
        if !decisions.is_empty() {
            result["invalidate"] = json!(invalidated);
        }
        result
            .as_object_mut()
            .unwrap()
            .append(extra.as_object_mut().unwrap());
        Ok(result)
    }
    pub(crate) fn adapt(&mut self, delta: &Value) -> Result<()> {
        let updates: BTreeMap<String, Stamp> = serde_json::from_value(delta["stamps"].clone())?;
        self.tracking.files.extend(updates);
        if let Some(inventory) = delta.get("inventory") {
            self.tracking.inventory = Some(serde_json::from_value(inventory.clone())?);
        }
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
        // A missing classification is a legacy event: retain its original
        // semantics on replay. New events separate review from proven loss.
        let discard: Option<BTreeSet<String>> = delta
            .get("invalidate")
            .cloned()
            .map(serde_json::from_value)
            .transpose()?;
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
                    if discard.as_ref().is_none_or(|ids| ids.contains(&id)) {
                        self.progress.remove(&id);
                        self.evidence.remove(&id);
                        self.handoffs.remove(&id);
                        self.points.remove(&id);
                        self.failures.remove(&id);
                    }
                }
            }
        }
        let names = self.tracked();
        self.tracking.files.retain(|key, _| names.contains(key));
        Ok(())
    }
}

#[cfg(test)]
mod scan_tests {
    use super::*;

    #[test]
    fn reused_stamp_matches_clean_parse() {
        let base = Path::new(env!("CARGO_MANIFEST_DIR"));
        let file = "src/main.rs";
        let first = read_stamp(base, file, None).into_owned();
        assert!(!first.symbols.is_empty());
        let reused = read_stamp(base, file, Some(&first));
        assert!(matches!(reused, Cow::Borrowed(_)));
        let clean = read_stamp(base, file, None);
        assert_eq!(json!(reused), json!(clean));
        let mut stale = first.clone();
        stale.parser.clear();
        stale.symbols.clear();
        let rebuilt = read_stamp(base, file, Some(&stale));
        assert!(matches!(rebuilt, Cow::Owned(_)));
        assert_eq!(json!(rebuilt), json!(clean));
    }
}
