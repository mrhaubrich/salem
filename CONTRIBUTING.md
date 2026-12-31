# Contributing to Salem

Start with PROGRESS.md and an issue or roadmap ID. State expected behavior and add a regression test first. Keep CLI and MCP behavior aligned. Prefer small commits with a documented upgrade path for changes to stored records. Exercise interrupted execution, conflicts, duplicate requests and an empty directory. Run the README checks in a disposable checkout. Include the OS, Rust version, command and sanitized result. Mark untested integrations explicitly.

### Telemetry changes
Run cargo test --locked and tests/telemetry.py with a debug build. Use
isolated home directories and mocks. Never send fixtures or CI events to
production. Review every schema change for cardinality, disclosure, missing
measurements, retained identifiers and dashboard compatibility. Follow
docs/telemetry-operations.md before shipping.
