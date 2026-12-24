//! Reservations share one coordinator lock and revision sequence. Replay uses
//! the recorded decision time, never the machine's current clock.
use super::{nonempty, State};
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Claim {
    pub(super) worker: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) machine: Option<String>,
    pub(super) until: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    assignment: Option<Assignment>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Assignment {
    base: String,
    revision: usize,
}

fn deadline(v: &Value, now: u64) -> Result<u64> {
    let ttl = v["lease_seconds"]
        .as_u64()
        .context("lease_seconds required")?;
    ensure!((1..=86400).contains(&ttl), "lease_seconds outside 1..86400");
    now.checked_add(ttl).context("lease overflow")
}

impl State {
    pub(crate) fn has_claims(&self) -> bool {
        !self.claims.is_empty()
    }
    pub(crate) fn target(&self, v: &Value) -> Option<String> {
        if self.has_claims() {
            v["id"].as_str().map(str::to_owned)
        } else {
            self.active.clone()
        }
    }

    pub(super) fn reserve(&mut self, op: &str, v: &Value, now: u64) -> Result<()> {
        ensure!(
            self.active.is_none(),
            "finish or block the active task first"
        );
        let id = nonempty(v, "id")?;
        let worker = nonempty(v, "worker")?;
        let until = deadline(v, now)?;
        if op == "claim" {
            ensure!(
                self.eligible().iter().any(|(key, _)| key == &id),
                "task not eligible"
            );
            ensure!(
                self.can_reserve(&id)?,
                "missing, unsafe or conflicting scope"
            );
            self.status.insert(id.clone(), "running".into());
        } else {
            let previous = self.claims.get(&id).context("no such reservation")?;
            ensure!(now >= previous.until, "lease is still valid");
            nonempty(v, "note")?;
            if let Some(host) = &self.grant_machine {
                for (key, other) in &self.claims {
                    if key != &id && other.machine.as_ref().is_none_or(|m| m == host) {
                        ensure!(
                            self.tasks[&id].conflict(&self.tasks[key], true).is_none(),
                            "resource conflict on takeover host"
                        );
                    }
                }
            }
        }
        // The grant revision is stable across checkpoints and unrelated events.
        // Even a transfer to the same worker starts a new generation.
        let assignment = self.assignment_base(&id).map(|base| Assignment {
            base: base.to_owned(),
            revision: self.revision + 1,
        });
        self.claims.insert(
            id,
            Claim {
                worker,
                machine: self.grant_machine.clone(),
                until,
                assignment,
            },
        );
        Ok(())
    }

    // Only a schema 5 grant opts into Git. Older clients ignored extra keys.
    pub(crate) fn bind_assignment(&mut self, v: &Value) -> Result<()> {
        let id = nonempty(v, "id")?;
        let claim = self
            .claims
            .get_mut(&id)
            .context("missing assignment grant")?;
        claim.assignment = Some(Assignment {
            base: nonempty(v, "base")?,
            revision: self.revision,
        });
        Ok(())
    }

    pub(crate) fn assignment_base(&self, id: &str) -> Option<&str> {
        Some(&self.claims.get(id)?.assignment.as_ref()?.base)
    }

    pub(super) fn owned_step(&mut self, op: &str, v: &Value, now: u64) -> Result<String> {
        let id = nonempty(v, "id")?;
        let claim = self.claims.get_mut(&id).context("no such reservation")?;
        ensure!(
            claim.worker == nonempty(v, "worker")?,
            "reservation belongs to another worker"
        );
        ensure!(now < claim.until, "lease expired; reconcile and take over");
        if op == "complete" {
            if let Some(binding) = &claim.assignment {
                ensure!(
                    v["assignment_revision"] == binding.revision,
                    "assignment changed"
                );
                nonempty(v, "commit")?;
            }
        }
        if op == "checkpoint" {
            if v.get("lease_seconds").is_some() {
                claim.until = deadline(v, now)?;
            }
        } else {
            self.claims.remove(&id);
        }
        Ok(id)
    }
}
