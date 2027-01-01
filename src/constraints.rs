//! Scope selects recipients. A narrower preference cannot relax an invariant.
use super::*;
pub(super) fn required(c: &Value) -> bool {
    matches!(
        c["strength"].as_str(),
        Some("immutable" | "locked" | "required")
    )
}
impl State {
    pub(super) fn applies(&self, c: &Value, id: &str) -> bool {
        let s = &c["scope"];
        match s["kind"].as_str() {
            Some("project") => true,
            Some("release") => self.release_contains(s["id"].as_str().unwrap_or_default(), id),
            Some("task") => s["id"] == id,
            _ => s["tasks"]
                .as_array()
                .is_some_and(|ts| ts.iter().any(|t| t == id)),
        }
    }
    pub(super) fn validate_intention(&self, c: &Value) -> Result<()> {
        for field in [
            "objective",
            "rationale",
            "owner",
            "authority",
            "property",
            "value",
        ] {
            nonempty(c, field)?;
        }
        ensure!(
            matches!(
                c["strength"].as_str(),
                Some(
                    "immutable"
                        | "locked"
                        | "required"
                        | "preferred"
                        | "flexible"
                        | "informational"
                        | "experimental"
                        | "deprecated"
                        | "unspecified"
                )
            ),
            "unknown strength"
        );
        ensure!(
            matches!(
                c["scope"]["kind"].as_str(),
                Some(
                    "project" | "release" | "module" | "feature" | "screen" | "component" | "task"
                )
            ),
            "invalid scope"
        );
        if c["scope"]["kind"] != "project" {
            nonempty(&c["scope"], "id")?;
        }
        if !matches!(
            c["scope"]["kind"].as_str(),
            Some("project" | "release" | "task")
        ) {
            let ids = c["scope"]["tasks"]
                .as_array()
                .context("explicit task membership required")?;
            ensure!(
                !ids.is_empty()
                    && ids
                        .iter()
                        .all(|k| k.as_str().is_some_and(|s| self.tasks.contains_key(s))),
                "unknown member"
            );
        }
        ensure!(
            self.tasks.keys().any(|id| self.applies(c, id)),
            "empty scope"
        );
        if let Some(refs) = c.get("artifacts") {
            for r in refs.as_array().context("expected artifact references")? {
                nonempty(r, "id")?;
                ensure!(
                    r["revision"].as_u64().is_some_and(|n| n > 0),
                    "pin artifact revision"
                );
            }
        }
        if c["method"] == "profile_v1" {
            super::intentions::profiles::validate(c)?;
        }
        if c["method"] == "design_v1" {
            super::intentions::design::validate(c)?;
        }
        if let Some(method) = c.get("method") {
            ensure!(super::fidelity::method(method), "invalid validation method");
        }
        Ok(())
    }
    pub(super) fn applicable<'a>(
        &'a self,
        id: &'a str,
    ) -> impl Iterator<Item = (&'a String, &'a Value)> {
        self.intentions
            .approved
            .iter()
            .filter(move |(_, r)| self.applies(&r["content"], id))
    }
    pub(crate) fn contradiction(&self, id: &str) -> bool {
        if self
            .intentions
            .conflicts
            .values()
            .any(|r| self.applies(&r["content"], id))
        {
            return true;
        }
        let mut values = BTreeMap::new();
        for (k, r) in self.applicable(id) {
            let c = &r["content"];
            if required(c)
                && !self.excepted(k, r, id)
                && values
                    .insert(c["property"].as_str().unwrap(), &c["value"])
                    .is_some_and(|v| v != &c["value"])
            {
                return true;
            }
        }
        false
    }
}
