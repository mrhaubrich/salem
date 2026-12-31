//! Cache contents stay with the caller. Only omit source already held by the
//! current session after independently resolving it against this task's files.
use super::*;

pub(super) fn rotate(base: &Path, args: &Value, packet: &mut Value) -> Result<()> {
    let Some(scope) = args.get("reuse") else {
        ensure!(args.get("retained").is_none(), "reuse scope required");
        return Ok(());
    };
    ensure!(args["session"].is_string(), "reuse requires session");
    ensure!(
        scope.as_object().is_some_and(|m| m.len() == 3)
            && ["access", "provider", "index"].iter().all(|k| scope[*k]
                .as_str()
                .is_some_and(|s| !s.trim().is_empty() && s.len() <= 128)),
        "invalid reuse scope"
    );
    let retained: BTreeSet<String> =
        serde_json::from_value(args.get("retained").cloned().unwrap_or(json!([])))?;
    ensure!(
        retained.len() <= 64
            && retained
                .iter()
                .all(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())),
        "invalid retained receipts"
    );
    let namespace = blake3::hash(&serde_json::to_vec(&(
        "salem/symbol/1",
        base.canonicalize()?.as_os_str().as_encoded_bytes(),
        &args["plan_id"],
        &args["session"],
        &packet["project"],
        scope,
    ))?)
    .to_hex()
    .to_string();
    packet["namespace"] = json!(namespace);
    if let Some(rows) = packet["excerpts"].as_array_mut() {
        for row in rows {
            let key = blake3::hash(&serde_json::to_vec(&(
                &namespace,
                &row["file"],
                &row["symbol"],
                &row["code"],
            ))?)
            .to_hex()
            .to_string();
            if retained.contains(&key) {
                row.as_object_mut().unwrap().remove("code");
            }
            row["receipt"] = json!(key);
        }
    }
    Ok(())
}
