//! Project membership is routing metadata. The task graph and evidence stay global.
use super::*;
use std::path::Path;

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Project {
    path: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    tasks: Vec<String>,
}

fn relative(s: &str) -> bool {
    !s.is_empty()
        && !s.contains(['\\', ':'])
        && !s.chars().any(char::is_control)
        && s.split('/')
            .all(|p| !matches!(p, "" | "." | ".." | ".git" | ".salem"))
}

impl State {
    pub(super) fn map_projects(&mut self, v: &Value, tasks: &[Task]) -> Result<()> {
        let Some(value) = v.get("projects") else {
            return Ok(());
        };
        self.projects = serde_json::from_value(value.clone())?;
        let mut paths = BTreeSet::new();
        let ids: BTreeSet<_> = tasks.iter().map(|t| &t.id).collect();

        for (name, p) in &self.projects {
            ensure!(
                !name.is_empty()
                    && name != "root"
                    && name
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b)),
                "invalid project name"
            );
            ensure!(
                relative(&p.path) && paths.insert(p.path.to_lowercase()),
                "unsafe or duplicate project path"
            );
            for id in &p.tasks {
                ensure!(
                    ids.contains(id)
                        && self
                            .project_owners
                            .insert(id.clone(), name.clone())
                            .is_none(),
                    "unknown or multiply assigned task {id}"
                );
            }
        }
        Ok(())
    }
    pub(crate) fn mapped(&self) -> bool {
        !self.projects.is_empty()
    }
    fn by_path(&self, path: &Path) -> &str {
        self.projects
            .iter()
            .filter(|(_, p)| path.starts_with(&p.path))
            .max_by_key(|(_, p)| p.path.len())
            .map_or("root", |(k, _)| k)
    }
    pub(super) fn owner(&self, id: &str) -> &str {
        if let Some(name) = self.project_owners.get(id) {
            return name;
        }
        let Some(task) = self.tasks.get(id) else {
            return "root";
        };
        let mut owners = task
            .files
            .iter()
            .map(|s| self.by_path(Path::new(&s.replace('\\', "/"))));
        let first = owners.next().unwrap_or("root");
        if owners.all(|p| p == first) {
            first
        } else {
            "root"
        }
    }
    pub(crate) fn selector(&self, base: &Path, cwd: &Path, args: &Value) -> Result<Option<String>> {
        if let Some(v) = args.get("project") {
            let name = v.as_str().context("project must be a string")?;
            if name == "*" {
                return Ok(None);
            }
            ensure!(
                self.mapped() && (name == "root" || self.projects.contains_key(name)),
                "unknown project {name}"
            );
            return Ok(Some(name.to_owned()));
        }
        let name = self.by_path(cwd.strip_prefix(base)?);
        Ok((name != "root").then(|| name.to_owned()))
    }
    pub(crate) fn scoped_next(&self, args: &Value) -> Result<String> {
        let matches = |id: &str| {
            args["project"]
                .as_str()
                .is_none_or(|p| p == "*" || p == self.owner(id))
                && args.get("phase").is_none_or(|p| p == &self.tasks[id].phase)
        };
        if let Some(id) = &self.active {
            ensure!(matches(id), "active task belongs to a different scope");
            return Ok(id.clone());
        }
        self.ready()?
            .into_iter()
            .find(|id| matches(id))
            .context("no eligible task in project or phase")
    }
    pub(super) fn project_view(&self, ready: &Value) -> Value {
        let mut out = json!({});
        for name in self.projects.keys().map(String::as_str).chain(["root"]) {
            out[name] = json!({"path":self.projects.get(name).map_or(".",|p|p.path.as_str()),"total":0,"verified":0,"ready":[],"running":[],"external_requires":{}});
        }
        for (id, t) in &self.tasks {
            let name = self.owner(id);
            let row = &mut out[name];
            row["total"] = json!(row["total"].as_u64().unwrap() + 1);
            if self.status[id] == "verified" {
                row["verified"] = json!(row["verified"].as_u64().unwrap() + 1)
            }
            if self.status[id] == "running" {
                row["running"].as_array_mut().unwrap().push(json!(id))
            }
            let deps: Vec<_> = t
                .requires
                .iter()
                .filter(|d| self.owner(d) != name)
                .collect();
            if !deps.is_empty() {
                row["external_requires"][id] = json!(deps)
            }
        }
        for id in ready.as_array().unwrap().iter().filter_map(Value::as_str) {
            out[self.owner(id)]["ready"]
                .as_array_mut()
                .unwrap()
                .push(json!(id));
        }
        out
    }
}
