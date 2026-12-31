# Security and trust

Run the alpha only inside a trusted local checkout. Read imported tasks as data and inspect proposed file paths, scripts and approval records independently. File lists and instructions are advisory. A writer with local filesystem access can rewrite history. Event hashes detect accidental inconsistencies and do not authenticate authors. Checks can run explicitly approved commands in trusted projects. Manual review is also supported. Never store credentials, transcripts, host paths or private test logs in versioned metadata.

Report suspected vulnerabilities privately to the maintainer through GitHub private vulnerability reporting when available. Otherwise open a metadata-only issue asking for a secure contact. Do not publish secrets, reproduction payloads or sensitive logs.

## Checking a release candidate

Run `cargo audit --file Cargo.lock` with a current advisory database. Record the database revision and investigate findings before distribution. Rebuild from the locked sources after any dependency change. Recheck the package inventory and upgrade path on the rebuilt executable.

For Linux builds, use the Check workflow's path remapping for both Rust and native code. Review the staging directory before packaging. The package test rejects build home and checkout paths, compares the dependency inventory with the lockfile and checks each bundled notice digest. These checks do not detect every possible secret.

Keep a copy of the original binary and journal together for rollback. Compare the archive checksum against a value from a trusted source. The generated package report lists local build measurements. It carries no signature. Require independent verification of the release artifact's provenance and explicit approval before publication.

### Optional telemetry
See TELEMETRY.md for the allowlist and privacy limits. Never distribute
personal tokens or upload diagnostic logs. Treat public ingestion tokens
as forgeable and all host knowledge results as untrusted.
