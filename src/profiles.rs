//! Profile contracts share the intention lifecycle and compare observations
//! against pinned artifacts from the approved revision.
use super::design::{pin, references, resolve};
use super::*;
use serde_json::{Map, Number};
use std::path::Path;

const DOMAINS: &[(&str, &[&str])] = &[
    ("product_strategy", &["audience", "scope", "success_metric"]),
    (
        "preferences",
        &["preferred_behavior", "acceptable_variation"],
    ),
    ("workflows", &["steps", "handoff", "completion_time"]),
    ("architecture", &["boundaries", "dependencies", "invariant"]),
    ("api", &["schema", "error_contract", "compatibility"]),
    ("database", &["schema", "integrity", "migration"]),
    ("domain_rules", &["invariants", "validation", "exceptions"]),
    (
        "business_behavior",
        &["decision_rules", "outcomes", "policy"],
    ),
    (
        "security",
        &["threat_assumptions", "access_policy", "review"],
    ),
    ("privacy", &["data_collection", "retention", "consent"]),
    ("performance", &["latency", "throughput", "startup_time"]),
    ("resource_cost", &["memory", "compute", "budget"]),
    (
        "reliability",
        &["availability", "error_rate", "recovery_time"],
    ),
    ("scale", &["capacity", "throughput", "load"]),
    (
        "concurrency",
        &["isolation", "ordering", "simultaneous_work"],
    ),
    ("networking", &["protocol", "retry_policy", "timeout"]),
    ("infrastructure", &["topology", "configuration", "capacity"]),
    ("deployment", &["rollout", "rollback", "health"]),
    (
        "compatibility",
        &["supported_versions", "fixtures", "behavior"],
    ),
    (
        "migration",
        &["schema_mapping", "data_preservation", "rollback"],
    ),
    ("testing", &["coverage", "fixtures", "expected_results"]),
    ("observability", &["monitoring", "alerts", "signals"]),
    ("releases", &["scope", "version", "acceptance"]),
    ("documentation", &["scope", "terminology", "examples"]),
    ("localization", &["locales", "terminology", "layout"]),
    ("branding", &["terminology", "visual_identity", "voice"]),
    ("datasets", &["schema", "provenance", "quality"]),
    ("hypotheses", &["claim", "test_conditions", "decision_rule"]),
    ("evaluation", &["metrics", "threshold", "scoring"]),
    ("ml", &["dataset", "model_behavior", "quality"]),
    ("gameplay", &["mechanics", "interaction", "balance"]),
    ("progression", &["unlocks", "pace", "milestones"]),
    ("responsiveness", &["latency", "feedback", "timing"]),
    ("levels", &["layout", "difficulty", "objectives"]),
    ("narrative", &["continuity", "dialogue", "tone"]),
    ("agent_behavior", &["boundaries", "decisions", "review"]),
    ("rendering", &["visual_diff", "frame_time", "fidelity"]),
    ("physics", &["movement", "collision", "simulation_step"]),
    ("3d", &["geometry", "scale", "materials"]),
    ("audio", &["timing", "loudness", "mix_review"]),
    ("animation", &["timing", "transitions", "motion_review"]),
];

pub(crate) fn catalog() -> Value {
    let domains: Map<_, _> = DOMAINS
        .iter()
        .map(|(name, checks)| ((*name).to_owned(), json!(checks)))
        .collect();
    json!({"method": "profile_v1", "domains": domains})
}

fn fields<'a>(value: &'a Value, allowed: &[&str], label: &str) -> Result<&'a Map<String, Value>> {
    let object = value
        .as_object()
        .with_context(|| format!("expected {label} object"))?;
    for name in object.keys() {
        ensure!(
            allowed.contains(&name.as_str()),
            "unknown {label} field {name}"
        );
    }
    Ok(object)
}

fn artifact_pin(value: &Value) -> Result<()> {
    fields(value, &["id", "revision", "blake3"], "artifact pin")?;
    pin(value)
}

fn finite_number<'a>(value: &'a Value, label: &str) -> Result<&'a Number> {
    value
        .as_number()
        .filter(|n| n.as_f64().is_some_and(f64::is_finite))
        .with_context(|| format!("expected finite number for {label}"))
}

fn validate_check(check: &Value) -> Result<()> {
    match check["kind"].as_str() {
        Some("exact") => {
            let object = fields(check, &["kind", "expected"], "exact check")?;
            ensure!(object.contains_key("expected"), "missing exact expectation");
        }
        Some("range") => {
            fields(
                check,
                &["kind", "target", "tolerance", "unit"],
                "range check",
            )?;
            finite_number(&check["target"], "target")?;
            let tolerance = finite_number(&check["tolerance"], "tolerance")?;
            ensure!(tolerance.as_f64().unwrap() >= 0.0, "negative tolerance");
            nonempty(check, "unit")?;
        }
        Some("review") => {
            fields(check, &["kind", "criterion"], "review check")?;
            nonempty(check, "criterion")?;
        }
        _ => bail!("unknown profile check kind"),
    }
    Ok(())
}

pub(crate) fn validate(c: &Value) -> Result<()> {
    ensure!(c["method"] == "profile_v1", "expected profile_v1 contract");
    if let Some(scope) = c.get("scope") {
        fields(scope, &["kind", "id", "tasks"], "profile scope")?;
    }
    let profile = &c["profile"];
    fields(profile, &["domain", "checks"], "profile")?;
    let domain = nonempty(profile, "domain")?;
    ensure!(
        DOMAINS.iter().any(|(d, _)| *d == domain),
        "unknown profile domain"
    );
    let checks = profile["checks"]
        .as_object()
        .context("expected profile checks")?;
    ensure!(!checks.is_empty(), "profile checks required");
    for (name, check) in checks {
        ensure!(!name.trim().is_empty(), "empty profile check name");
        validate_check(check).with_context(|| format!("invalid profile check {name}"))?;
    }

    let artifacts = c["artifacts"]
        .as_array()
        .context("expected profile artifacts")?;
    ensure!(!artifacts.is_empty(), "pinned profile artifacts required");
    for artifact in artifacts {
        artifact_pin(artifact)?;
    }
    Ok(())
}

fn integer(number: &Number) -> Option<i128> {
    number
        .as_i64()
        .map(i128::from)
        .or_else(|| number.as_u64().map(i128::from))
}

// Express each JSON number as a signed integer times a power of two. This
// retains every bit of integer inputs even when a range also uses fractions.
fn binary(number: &Number) -> (i32, i128) {
    if let Some(integer) = integer(number) {
        return (0, integer);
    }
    let bits = number.as_f64().unwrap().to_bits();
    let fraction = bits & ((1 << 52) - 1);
    let exponent = ((bits >> 52) & 0x7ff) as i32;
    let (power, significand) = if exponent == 0 {
        (-1074, fraction)
    } else {
        (exponent - 1075, (1 << 52) | fraction)
    };
    let sign = if bits >> 63 == 0 { 1 } else { -1 };
    (power, sign * i128::from(significand))
}

// Test a - b > limit. Only the sign of the sum matters. Keep discarded bits
// as a flag when shifting to the next power so ties stay exact.
fn exceeds(a: &Number, b: &Number, limit: &Number) -> bool {
    let (a_power, a_bits) = binary(a);
    let (b_power, b_bits) = binary(b);
    let (limit_power, limit_bits) = binary(limit);
    let mut terms = [
        (a_power, a_bits),
        (b_power, -b_bits),
        (limit_power, -limit_bits),
    ];
    terms.sort_unstable_by_key(|&(power, _)| power);
    let (mut power, mut sum) = terms[0];
    let mut remainder = false;
    for &(next_power, bits) in &terms[1..] {
        // The three significands fit in 66 bits. A 127-bit shift already
        // reduces the integer quotient to 0 or -1.
        let shift = (next_power - power).min(127);
        let quotient = sum >> shift;
        remainder |= (quotient << shift) != sum;
        sum = quotient + bits;
        power = next_power;
    }
    sum > 0 || (sum == 0 && remainder)
}

fn distance(a: &Number, b: &Number) -> Value {
    if let (Some(a), Some(b)) = (integer(a), integer(b)) {
        return u64::try_from(a.abs_diff(b)).map_or_else(
            |_| json!(a.abs_diff(b).to_string()),
            |distance| json!(distance),
        );
    }
    let parts = |number: &Number| {
        let rounded = number.as_f64().unwrap();
        let correction = integer(number).map_or(0.0, |exact| (exact - rounded as i128) as f64);
        (rounded, correction)
    };
    let (a_rounded, a_correction) = parts(a);
    let (b_rounded, b_correction) = parts(b);
    json!(((a_rounded - b_rounded) + (a_correction - b_correction)).abs())
}

fn compare_check(check: &Value, actual: &Value) -> Result<(bool, Option<Value>)> {
    match check["kind"].as_str() {
        Some("exact") => {
            let expected = &check["expected"];
            let passed = actual == expected;
            Ok((
                passed,
                (!passed).then(|| json!({"expected": expected, "observed": actual})),
            ))
        }
        Some("range") => {
            fields(actual, &["value", "unit"], "range observation")?;
            let unit = nonempty(actual, "unit")?;
            let measured = finite_number(&actual["value"], "observed value")?;
            let target = finite_number(&check["target"], "target")?;
            let tolerance = finite_number(&check["tolerance"], "tolerance")?;
            let same_unit = check["unit"] == unit;
            let passed = same_unit
                && !exceeds(measured, target, tolerance)
                && !exceeds(target, measured, tolerance);
            let drift = (!passed || measured != target).then(|| {
                json!({
                    "target": target,
                    "tolerance": tolerance,
                    "observed": measured,
                    "expected_unit": check["unit"],
                    "observed_unit": unit,
                    "distance": same_unit.then(|| distance(measured, target)),
                })
            });
            Ok((passed, drift))
        }
        Some("review") => {
            fields(actual, &["approved", "rationale"], "review observation")?;
            let approved = actual["approved"]
                .as_bool()
                .context("expected review decision")?;
            let rationale = nonempty(actual, "rationale")?;
            Ok((approved, (!approved).then(|| {
                json!({"criterion": check["criterion"], "approved": approved, "rationale": rationale})
            })))
        }
        _ => bail!("unknown profile check kind"),
    }
}

pub(crate) fn compare(base: &Path, r: &Value, o: &Value) -> Result<Value> {
    let contract = &r["content"];
    validate(contract)?;
    fields(
        o,
        &["target", "producer", "evidence", "observed"],
        "profile observation",
    )?;
    ensure!(
        o["target"].as_u64().is_some_and(|n| n > 0) && o["target"] == r["revision"],
        "stale profile observation"
    );
    let producer = nonempty(o, "producer")?;
    let evidence = &o["evidence"];
    artifact_pin(evidence)?;
    let checks = contract["profile"]["checks"].as_object().unwrap();
    let observed = o["observed"]
        .as_object()
        .context("expected profile observations")?;
    for name in observed.keys() {
        ensure!(
            checks.contains_key(name),
            "unknown profile observation {name}"
        );
    }

    let mut pending = Vec::new();
    let mut failures = Vec::new();
    let mut drift = Map::new();
    for (name, check) in checks {
        let Some(actual) = observed.get(name) else {
            pending.push(name);
            continue;
        };
        let (passed, details) = compare_check(check, actual)
            .with_context(|| format!("invalid profile observation {name}"))?;
        if !passed {
            failures.push(name);
        }
        if let Some(details) = details {
            drift.insert(name.clone(), details);
        }
    }

    let evidence = resolve(base, &r["plan_id"], evidence);
    let references = references(base, r);
    let verified = evidence["availability"] == "available"
        && references
            .iter()
            .all(|reference| reference["availability"] == "available");
    Ok(json!({
        "passed": verified && pending.is_empty() && failures.is_empty(),
        "target": r["revision"],
        "domain": contract["profile"]["domain"],
        "producer": producer,
        "evidence": evidence,
        "references": references,
        "pending": pending,
        "failures": failures,
        "drift": drift,
    }))
}
