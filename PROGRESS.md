# Handoff

Public destination [mrhaubrich/salem](https://github.com/mrhaubrich/salem), Apache-2.0.
The first source snapshot reached main. Local and remote Git histories have different commit IDs.
Use GitHub main as the base for further collaboration.

## Evidence

- The SQLite ordering query passed 279 differential cases including the 28-task backlog.
- Linux CI run 3 passed compilation, Clippy, Rust unit tests and all Python suites. Its formatting diff was applied for the following run. No release is certified.
- Run the README test sequence. Keep Cargo.lock after the first successful resolution. Check the exact revision on GitHub Actions before claiming results.

## Remaining work by roadmap area

1. T1–5. Verify compilation, add duplicate-key rejection, journal schema upgrades, persisted incremental SQLite indexing and recovery from an incomplete initialization.
2. T6–10. Add milestones and phase gate policies, richer requirement coverage, replacement contracts, deterministic scheduling explanations, worker leases and cross-client conflict handling.
3. T11–13. Implement trusted independent checks, effect reconciliation and authorized scoped Git handoff. Manual verification is still required.
4. T14–18. Finish bounded token compilation, lifecycle hooks, protocol negotiation and real Codex profile tests. Use migrate to preview backlog.json before reconciling against evidence.
5. T19–25. Implement language-aware indexing, adaptive serialization and scheduling profiles, parallel isolation, incremental source adapters and client-specific tests.
6. T26–28. Collect end-to-end measurements, verify packaging, dependencies and public release gates.

Preserve existing alpha journals, avoid claiming benchmark figures for unmeasured paths, and never mark an imported checkbox verified automatically.
