use super::*;
impl State {
    pub(super) fn pinned(&self, id: &str) -> BTreeMap<String, Value> {
        self.applicable(id)
            .map(|(k, r)| (k.clone(), r["revision"].clone()))
            .collect()
    }
    pub(super) fn trace_change(
        &mut self,
        event: &mut Value,
        old: Option<&Value>,
        new: Option<&Value>,
    ) -> Result<()> {
        let mut impacted = BTreeSet::new();
        for r in old.into_iter().chain(new) {
            for id in self
                .tasks
                .keys()
                .filter(|id| self.applies(&r["content"], id))
            {
                impacted.extend(self.affected(id.clone())?);
            }
        }
        let mut archived = json!({});
        for id in &impacted {
            archived[id] = json!({"status":self.status[id],"checkpoint":self.points.remove(id),"handoffs":self.handoffs.remove(id),"proofs":self.proofs.remove(id),"check":self.evidence.remove(id),"progress":self.progress.remove(id)});
            self.report_keys.remove(id);
            if self.status[id] != "blocked" {
                self.status.insert(id.clone(), "pending".into());
            }
        }
        event["impact"] = archived;
        Ok(())
    }
}
