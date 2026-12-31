use super::*;
const COMMANDS: &str = "execution knowledge plan start progress finish resume health revise recalculate intention intentions recovery artifacts handoff preflight roadmap release-set release-record draft advise status detect migrate import rollback queue batch isolate review-work hook intent reconcile patch simulate migration-status migration-preview migration-rollback optimize capabilities attest proof-export proof-import projects combine sync-export sync-preview sync-apply context decisions impact preview invalidate validate takeover next claim checkpoint complete check versioning export-plan changes refresh resolve git-changes merge-preview reimport audit verify block unblock";
const STAGES: &str = "research planning architecture implementation test_design test_implementation verification debugging review replanning documentation";

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Bucket {
    pub(super) created: u64,
    pub(super) uuid: String,
    event: String,
    dimensions: Value,
    sums: std::collections::BTreeMap<String, u64>,
    success: u32,
    failure: u32,
}

fn allowed(word: &Value, list: &str) -> bool {
    word.as_str()
        .is_some_and(|s| list.split_ascii_whitespace().any(|x| x == s))
}

impl Bucket {
    pub(super) fn execution(&self) -> bool {
        self.event == execution::EVENT
    }
    fn valid_dimensions(event: &str, d: &Value) -> bool {
        let Some(fields) = d.as_object() else {
            return false;
        };
        if !allowed(&d["command_category"], COMMANDS)
            || !allowed(&d["transport"], "cli mcp")
            || d["architecture"] != env::consts::ARCH
            || d["os_family"] != env::consts::OS
            || !d["salem_version"].as_str().is_some_and(|s| {
                s.split('.').count() == 3
                    && s.split('.').all(|p| {
                        p.len() <= 5
                            && p.bytes().all(|b| b.is_ascii_digit())
                            && p.parse::<u16>().is_ok()
                    })
            })
        {
            return false;
        }
        let op = d["command_category"].as_str().unwrap_or_default();
        let extra = match (event, op) {
            (execution::EVENT, "execution") => {
                if !fields.iter().all(|(k, v)| {
                    matches!(
                        k.as_str(),
                        "command_category"
                            | "transport"
                            | "salem_version"
                            | "os_family"
                            | "architecture"
                    ) || execution::dimension(k, v)
                }) {
                    return false;
                }
                fields.len() - 5
            }
            ("command_executed", _)
            | ("migration_completed", "import" | "migration-rollback")
            | ("task_completed", "verify")
            | ("task_replanned", "patch" | "revise")
            | ("intent_validation_completed", "intention") => 0,
            ("stage_completed", "handoff") if allowed(&d["stage"], STAGES) => {
                let mut n = 1;
                for k in [
                    "actual_model_tier",
                    "recommended_model_tier",
                    "actual_reasoning_effort",
                    "recommended_reasoning_effort",
                ] {
                    if let Some(v) = d.get(k) {
                        if !valid_dimension(k, v) {
                            return false;
                        }
                        n += 1;
                    }
                }
                n
            }
            ("review_completed", "handoff") if d["stage"] == "review" => 1,
            ("parallel_wave_started", "start")
                if matches!(d["parallel_task_count"].as_u64(), Some(1..=256)) =>
            {
                1
            }
            ("routing_recommended", "advise")
                if allowed(&d["stage"], STAGES)
                    && matches!(d["recommended_model_tier"].as_u64(), Some(0..=5))
                    && d["escalated"].is_boolean()
                    && allowed(&d["execution_strategy"], "inline delegate deterministic") =>
            {
                if d.get("recommended_reasoning_effort").is_none() {
                    4
                } else if allowed(
                    &d["recommended_reasoning_effort"],
                    "minimal low medium high xhigh",
                ) {
                    5
                } else {
                    return false;
                }
            }
            _ => return false,
        };
        fields.len() == 5 + extra
    }
    pub(super) fn valid(&self) -> bool {
        matches!(self.success.checked_add(self.failure), Some(1..=1_000_000))
            && (self.sums.is_empty()
                || self.event == "stage_completed"
                || self.event == execution::EVENT)
            && self.sums.iter().all(|(k, v)| {
                if self.event == execution::EVENT {
                    return execution::valid_sum(
                        k,
                        *v,
                        u64::from(self.success) + u64::from(self.failure),
                    );
                }
                cap(k)
                    .is_some_and(|c| *v <= c * (u64::from(self.success) + u64::from(self.failure)))
            })
            && valid_id(&self.uuid)
            && Self::valid_dimensions(&self.event, &self.dimensions)
    }
    pub(super) fn payload(&self, id: &str) -> Value {
        let mut p = self.dimensions.clone();
        p["telemetry_schema_version"] = json!(if self.event == execution::EVENT { 2 } else { 1 });
        p["execution_count"] = json!(self.success + self.failure);
        p["success_count"] = json!(self.success);
        p["failure_count"] = json!(self.failure);
        for (k, v) in &self.sums {
            p[k] = json!(v);
        }
        p["$process_person_profile"] = json!(false);
        p["$geoip_disable"] = json!(true);
        json!({"distinct_id":id,"uuid":self.uuid,"event":self.event,"properties":p})
    }
}

impl State {
    pub(super) fn enqueue_execution(
        &mut self,
        now: u64,
        dimensions: Value,
        sums: std::collections::BTreeMap<String, u64>,
        ok: bool,
    ) -> Result<()> {
        self.enqueue(now, execution::EVENT, dimensions, sums, ok)
    }
    fn enqueue(
        &mut self,
        now: u64,
        event: &str,
        dimensions: Value,
        sums: std::collections::BTreeMap<String, u64>,
        ok: bool,
    ) -> Result<()> {
        if let Some(b) = self.queue.iter_mut().skip(self.frozen).find(|b| {
            b.sums.keys().eq(sums.keys())
                && b.event == event
                && b.dimensions == dimensions
                && b.success + b.failure < 1_000_000
                && now.saturating_sub(b.created) < INTERVAL
        }) {
            for (k, v) in sums {
                *b.sums.entry(k).or_default() += v;
            }
            b.success += u32::from(ok);
            b.failure += u32::from(!ok);
        } else if self.queue.len() < LIMIT {
            self.queue.push(Bucket {
                sums,
                created: now,
                uuid: uuid()?,
                event: event.into(),
                dimensions,
                success: u32::from(ok),
                failure: u32::from(!ok),
            });
        } else if event == execution::EVENT {
            anyhow::bail!("telemetry queue full");
        }
        Ok(())
    }
    pub(super) fn collect(
        &mut self,
        now: u64,
        op: &str,
        args: &Value,
        result: Option<&Value>,
        transport: &str,
    ) -> Result<()> {
        if !COMMANDS.split_ascii_whitespace().any(|x| x == op)
            || !matches!(transport, "cli" | "mcp")
        {
            return Ok(());
        }
        let common = json!({"command_category":op,"transport":transport,"salem_version":env!("CARGO_PKG_VERSION"),"os_family":env::consts::OS,"architecture":env::consts::ARCH});
        let mut add = |event: &str, ok: bool, extra: Value| -> Result<()> {
            let mut dimensions = common.clone();
            let mut sums = std::collections::BTreeMap::new();
            if event == "stage_completed" && valid_measurements(&args["measurements"]) {
                for (k, v) in args["measurements"].as_object().unwrap() {
                    if cap(k).is_some() {
                        sums.insert(k.clone(), v.as_u64().unwrap());
                    } else {
                        dimensions[k] = v.clone();
                    }
                }
            }
            if let Some(fields) = extra.as_object() {
                for (key, value) in fields {
                    dimensions[key] = value.clone();
                }
            }
            if !Bucket::valid_dimensions(event, &dimensions) {
                return Ok(());
            }
            self.enqueue(now, event, dimensions, sums, ok)?;
            Ok(())
        };
        add("command_executed", result.is_some(), Value::Null)?;
        if matches!(op, "import" | "migration-rollback") {
            add("migration_completed", result.is_some(), Value::Null)?;
        }
        let Some(r) = result else { return Ok(()) };
        match op {
            "verify" => add("task_completed", true, Value::Null)?,
            "patch" | "revise" => add("task_replanned", true, Value::Null)?,
            "start" => {
                if let Some(rows) = r["assignments"].as_array() {
                    add(
                        "parallel_wave_started",
                        true,
                        json!({"parallel_task_count":rows.len()}),
                    )?
                }
            }
            "intention"
                if args["action"] == "validate"
                    && allowed(&args["outcome"], "passed failed deviation") =>
            {
                add(
                    "intent_validation_completed",
                    args["outcome"] == "passed",
                    Value::Null,
                )?
            }
            "handoff" if allowed(&args["role"], STAGES) => {
                let verdict = match args["role"].as_str() {
                    Some("review") => &args["output"]["verdict"],
                    Some("verification") => &args["output"]["checks"],
                    _ => &Value::Null,
                };
                if verdict == "pending" {
                    return Ok(());
                }
                let stage = json!({"stage":args["role"]});
                add("stage_completed", verdict != "failed", stage.clone())?;
                if args["role"] == "review"
                    && args["delegation"] == true
                    && allowed(verdict, "passed failed")
                {
                    add("review_completed", verdict == "passed", stage)?;
                }
            }
            "advise" => {
                let mut route = |role: &Value| -> Result<()> {
                    if !allowed(&role["role"], STAGES)
                        || !allowed(&role["outcome"], "recommend abstain run_checks")
                    {
                        return Ok(());
                    }
                    let mut fields = json!({"stage":role["role"],"recommended_model_tier":role["tier"].as_u64(),"execution_strategy":role["mode"].as_str(),"escalated":role["escalated"].as_bool()});
                    if let Some(e) = role["requested_reasoning"].as_str() {
                        fields["recommended_reasoning_effort"] = json!(e);
                    }
                    add("routing_recommended", role["outcome"] != "abstain", fields)
                };
                if let Some(roles) = r["roles"].as_object() {
                    for role in roles.values().take(11) {
                        route(role)?;
                    }
                } else {
                    route(r)?;
                }
            }
            _ => (),
        }
        Ok(())
    }
}

fn cap(k: &str) -> Option<u64> {
    match k {
        "input_tokens" | "output_tokens" | "cached_input_tokens" | "reasoning_tokens" => {
            Some(100_000_000)
        }
        "duration_ms" => Some(604_800_000),
        "retry_count" => Some(1000),
        _ => None,
    }
}
fn valid_dimension(k: &str, v: &Value) -> bool {
    match k {
        "actual_model_tier" | "recommended_model_tier" => matches!(v.as_u64(), Some(1..=5)),
        "actual_reasoning_effort" | "recommended_reasoning_effort" => {
            allowed(v, "minimal low medium high xhigh")
        }
        _ => false,
    }
}
pub(crate) fn valid_measurements(v: &Value) -> bool {
    let Some(m) = v.as_object() else { return false };
    !m.is_empty()
        && m.iter().all(|(k, x)| {
            valid_dimension(k, x) || cap(k).is_some_and(|max| x.as_u64().is_some_and(|n| n <= max))
        })
        && [
            ("cached_input_tokens", "input_tokens"),
            ("reasoning_tokens", "output_tokens"),
        ]
        .iter()
        .all(|(part, total)| {
            v[*part]
                .as_u64()
                .zip(v[*total].as_u64())
                .is_none_or(|(a, b)| a <= b)
        })
}
