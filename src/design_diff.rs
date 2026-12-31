//! Observations are host attestations. Compare to the approved revision every
//! time, including when intermediate captures were within tolerance.
use super::*;
pub(super) fn compare(base: &Path, r: &Value, o: &Value) -> Result<Value> {
    let c = &r["content"];
    let d = &c["design"];
    let baseline = c["artifacts"]
        .as_array()
        .context("missing references")?
        .iter()
        .find(|a| a["kind"] == "baseline")
        .context("missing baseline")?;
    ensure!(
        o["target"] == r["revision"] && o["baseline"] == baseline["blake3"],
        "stale design observation"
    );
    pin(&o["capture"])?;
    let capture = resolve(base, &r["plan_id"], &o["capture"]);
    ensure!(
        o["capture"]["id"] != baseline["id"] || o["capture"]["revision"] != baseline["revision"],
        "separate capture required"
    );
    nonempty(o, "tool")?;
    nonempty(o, "producer")?;
    let actual = o["observed"].as_object().context("expected observations")?;
    let mut failures = Vec::new();
    let mut drift = json!({});
    if capture["availability"] != "available" {
        failures.push("capture");
    }
    if o["environment"] != d["environment"] {
        failures.push("environment");
    }
    for (name, expected) in d["locked"].as_object().context("missing locked rules")? {
        let measured = actual.get(name);
        if measured == Some(expected) {
            continue;
        }
        if let (Some(a), Some(b)) = (expected.as_f64(), measured.and_then(Value::as_f64)) {
            let distance = (a - b).abs();
            let limit = d["tolerance"][name].as_f64().unwrap_or(0.);
            drift[name] = json!({"distance":distance,"limit":limit});
            if distance.is_finite() && distance > 0. && distance <= limit {
                continue;
            }
        }
        failures.push(name);
    }
    if let Some(max) = d["max_visual_diff"].as_f64() {
        let fraction = o["visual_diff"]
            .as_f64()
            .context("visual difference required")?;
        ensure!((0.0..=1.0).contains(&fraction), "invalid visual difference");
        if fraction > max {
            failures.push("visual_diff");
        }
    }
    let uncertain = o["uncertain"] != false;
    Ok(
        json!({"passed":failures.is_empty()&&!uncertain,"failures":failures,"drift":drift,
     "capture":capture,"needs_human_review":uncertain,"target":r["revision"]}),
    )
}
