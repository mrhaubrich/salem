use super::*;
impl State {
    pub(super) fn pipeline(&self, id: &str, class: &Value, args: &Value) -> Value {
        let t = &self.tasks[id];
        let critical = class["class"] == "critical";
        let routine = class["class"] == "routine";
        let mut waves: Vec<Vec<&str>> = Vec::new();
        let mut reasons = BTreeMap::new();
        let mut add = |role, reason| {
            waves.push(vec![role]);
            reasons.insert(role, reason);
        };
        if class["signals"]["failed_checks"] != 0
            || args["failures"]
                .as_object()
                .is_some_and(|m| m.values().any(|v| v.as_u64().unwrap_or(0) > 0))
        {
            add("debugging", "failed check or role");
        }
        if self.pending_review(id) || self.contradiction(id) || args["runtime"]["replan"] == true {
            add("replanning", "changed scope or conflict");
        }
        if critical || class["interpretation_needed"] == true {
            add("research", "risk or context gap");
        }
        if !routine {
            add("planning", "coordinate implementation and acceptance");
        }
        if critical {
            add("architecture", "review high impact decisions");
        }
        if !routine {
            add("test_design", "derive checks from acceptance");
        }
        add("implementation", "deliver requested change");
        if !routine {
            add("test_implementation", "cover changed behavior");
        }
        if class["signals"]["domain"] == "api"
            || critical
            || t.routing.contains_key("documentation")
        {
            add("documentation", "public contract or explicit policy");
        }
        add("verification", "validate all required evidence");
        add("review", "independent acceptance");
        // Only split output ownership when explicitly confirmed by the host.
        let runtime = &args["runtime"];
        if runtime["delegation"] == true
            && runtime["disjoint_outputs"] == true
            && runtime["parallel"].as_u64().unwrap_or(1) >= 2
        {
            if let Some(i) = waves.iter().position(|w| w == &["test_implementation"]) {
                waves.remove(i);
                waves[i - 1].push("test_implementation");
            }
        }
        json!({"waves":waves,"reasons":reasons,"independent_review":true,"required_evidence":t.requirements,"check":t.check,"dispatch":false})
    }
}
