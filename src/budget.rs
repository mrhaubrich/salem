//! Local ceilings restrict advice. They never authorize model dispatch or spending.
use anyhow::{bail, ensure, Result};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Deserialize, serde::Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Budget {
    Strict,
    Guided,
    Flexible,
}

impl Budget {
    pub fn resolve(args: &Value) -> Result<Option<Self>> {
        let mut limits = Vec::new();
        match std::env::var("SALEM_MODEL_BUDGET") {
            Ok(name) => limits.push(serde_json::from_value(json!(name))?),
            Err(std::env::VarError::NotPresent) => (),
            Err(_) => bail!("invalid SALEM_MODEL_BUDGET"),
        }
        if let Some(value) = args.get("budget") {
            limits.push(serde_json::from_value(value.clone())?);
        }
        if let Some(value) = args["runtime"].get("budget_limits") {
            let scopes: BTreeMap<String, Self> = serde_json::from_value(value.clone())?;
            for (scope, limit) in scopes {
                ensure!(
                    matches!(scope.as_str(), "host" | "project" | "session" | "task"),
                    "unknown budget scope"
                );
                limits.push(limit);
            }
        }
        // A project may set a durable ceiling without changing other projects.
        if let Ok(cwd) = std::env::current_dir() {
            if let Some(root) = cwd.ancestors().find(|p| p.join(".salem").is_dir()) {
                let path = root.join(".salem/runtime.json");
                match std::fs::symlink_metadata(&path) {
                    Ok(meta) => {
                        ensure!(meta.is_file(), "unsafe runtime configuration");
                        let data = std::fs::read(&path)?;
                        ensure!(data.len() <= 4096, "runtime configuration too large");
                        let config = crate::strict::parse(&data)?;
                        if let Some(value) = config.get("budget") {
                            limits.push(serde_json::from_value(value.clone())?);
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
                    Err(e) => return Err(e.into()),
                }
            }
        }
        Ok(limits.into_iter().min())
    }

    pub fn allows_specialist(self, role: &str, high: bool) -> bool {
        match self {
            Self::Strict => false,
            Self::Guided => {
                matches!(
                    role,
                    "research" | "architecture" | "planning" | "replanning" | "test_design"
                ) || (role == "review" && high)
            }
            Self::Flexible => true,
        }
    }
}

// Capability tier is not a price. A filtered catalog cannot promote its cheapest
// remaining entry to the host's bottom band.
pub fn band(catalog: &Value, model: &Value) -> Option<u64> {
    match model["cost_band"].as_str()? {
        "lowest" => {
            let openai = [&catalog["provider"], &model["provider"]].iter().any(|s| {
                s.as_str().is_some_and(|v| {
                    v.eq_ignore_ascii_case("openai") || v.eq_ignore_ascii_case("codex")
                })
            });
            let id = model["id"].as_str()?.to_ascii_lowercase();
            let family = model["tier_name"].as_str().unwrap_or(&id);
            let known_higher = |x: &str| {
                x.split(['-', '_', '.', ' ']).any(|p| {
                    ["terra", "sol", "astra"]
                        .iter()
                        .any(|name| p.eq_ignore_ascii_case(name))
                })
            };
            if known_higher(&id)
                || known_higher(family)
                || (openai && !family.eq_ignore_ascii_case("luna") && !id.ends_with("-luna"))
            {
                None
            } else {
                Some(0)
            }
        }
        "higher" => Some(1),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ceilings() {
        assert!(Budget::Strict < Budget::Guided && Budget::Guided < Budget::Flexible);
        assert!(!Budget::Strict.allows_specialist("review", true));
        assert!(!Budget::Guided.allows_specialist("implementation", true));
        assert!(Budget::Guided.allows_specialist("review", true));
        assert!(!Budget::Guided.allows_specialist("review", false));
        assert_eq!(band(&Value::Null, &json!({"tier":1})), None);
    }
}
