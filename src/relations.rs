//! Scheduling gates and impact propagation are deliberately different graphs.
use super::*;

impl Task {
    pub(super) fn relation_conflict(&self, other: &Task) -> Option<Value> {
        let linked = |a: &Task, b: &Task| {
            a.dependencies
                .iter()
                .any(|e| e.kind == "conflicting" && e.id == b.id)
        };
        if linked(self, other) || linked(other, self) {
            return Some(json!({"reason":"explicit_conflict","with":other.id}));
        }
        let writes = |a: &Task, b: &Task| {
            a.write_symbols
                .iter()
                .find(|s| b.write_symbols.contains(s) || b.read_symbols.contains(s))
                .cloned()
        };
        writes(self, other)
            .or_else(|| writes(other, self))
            .map(|s| json!({"reason":"symbol_conflict","symbol":s,"with":other.id}))
    }
}
impl State {
    pub(super) fn propagate(&self, ids: &mut BTreeSet<String>) {
        if ids.is_empty() {
            return;
        }
        let mut outgoing: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for t in self.tasks.values() {
            for source in t.requires.iter().chain(
                t.dependencies
                    .iter()
                    .filter(|e| e.kind == "invalidating")
                    .map(|e| &e.id),
            ) {
                outgoing.entry(source).or_default().push(&t.id);
            }
        }
        let mut pending: Vec<_> = ids.iter().cloned().collect();
        while let Some(source) = pending.pop() {
            if let Some(targets) = outgoing.get(source.as_str()) {
                for &target in targets {
                    if ids.insert(target.to_owned()) {
                        pending.push(target.to_owned())
                    }
                }
            }
        }
    }
    pub(super) fn impact_report(&self, id: String) -> Result<Value> {
        let affected = self.affected(id.clone())?;
        let task = &self.tasks[&id];
        let mut links = Vec::new();
        let mut conflicts = Vec::new();
        for other in self.tasks.values() {
            for e in &other.dependencies {
                if other.id == id || e.id == id {
                    links.push(json!({"task":other.id,"dependency":e}));
                }
            }
            if other.id == id {
                continue;
            }
            let unknown = |t: &Task| {
                t.files.is_empty() || t.files.iter().any(|p| planning::scope(p).is_none())
            };
            if unknown(task) || unknown(other) {
                conflicts.push(json!({"with":other.id,"reason":"unknown_scope"}));
                continue;
            }
            if let Some(c) = task.relation_conflict(other) {
                conflicts.push(c);
            }
            if let Some(path) = task.file_conflict(other) {
                conflicts.push(json!({"with":other.id,"reason":"path_conflict","scope":path}));
            }
            if let Some(resource) = task.conflict(other, true) {
                conflicts.push(
                    json!({"with":other.id,"reason":"resource_conflict","resource":resource}),
                );
            }
        }
        Ok(json!({"affected":affected,"links":links,"same_host_conflicts":conflicts}))
    }
    pub(super) fn portable_rank(&self, rows: &mut [Value]) {
        let mut pressure = BTreeMap::<&str, u64>::new();
        for row in rows.iter() {
            for key in self.tasks[row["id"].as_str().unwrap()].exclusive() {
                *pressure.entry(key).or_default() += 1;
            }
        }
        rows.sort_by_cached_key(|r| {
            let t = &self.tasks[r["id"].as_str().unwrap()];
            let age = r["wait"].as_u64().unwrap()
                + self.parallel_age.get(&t.id).copied().unwrap_or_default();
            let contention = t.exclusive().map(|k| pressure[k.as_str()] - 1).sum::<u64>();
            let priority = 25 * u64::from(t.importance)
                + r["path_effort"].as_u64().unwrap().min(40)
                + 2 * r["unlocks"].as_u64().unwrap().min(20)
                + age.min(40);
            std::cmp::Reverse((
                if age >= 40 { age } else { 0 },
                priority.saturating_sub(contention.min(20)),
            ))
        });
    }
}
