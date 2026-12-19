# Handoff

Owner mrhaubrich and Apache-2.0 confirmed. Local Git only. No release or publication.
Tasks 1–5, 7, 9–11 and 15–17 have partial source or test coverage. No delivery task is certified complete.
Start with cargo generate-lockfile, cargo fmt and the README test sequence. Fix compilation issues first, commit lock and formatting. Verify directory locking, corruption, stale writers, acceptance recovery and MCP negotiation on Linux. Add native Rust tests, explicit schema migration and bounded input checks. Replace replay-time database reconstruction with a disposable incremental projection after correctness tests. Continue backlog by prerequisites. Keep the MVP journal readable during upgrades.
