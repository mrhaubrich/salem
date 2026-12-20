# Developing Salem with Salem

Use the default plan in the project root. Build with `cargo build --locked`, then inspect `target/debug/salem status`. If there is no existing plan, seed it once with `target/debug/salem plan < development.json`. Never replace an existing journal with the seed. The seed is a portable starting point and contains no evidence or progress. A fresh workspace must confirm the setup independently.

Before work, inspect changes, audit and batch. A batch is a ranked preview of up to four compatible tasks by default, including any active task. A positive limit from 1 through 32 is supported. Use next with the current revision to claim or resume the active task. Inspect context before editing. Review missing or overlapping file scopes before starting work. A batch grants no worker ownership. Record checkpoints and completion with evidence. Leave manual verification to an independent reviewer.

Keep the journal local unless the user chooses to share matching source and events. The original backlog remains a historical requirements inventory. Use preview and patch for maintenance of the reconciled plan. Reimporting the original backlog into the reconciled plan can reintroduce obsolete work.

## Baseline reconciliation

The initial audit used commit 42c8abd and the current local regression suites. The entries below are evidence of coverage, not independent sign-off. The development plan names the remaining slices. Original prerequisites already exercised by the baseline are not reinstated as new tasks.

- T1–T2. Locked build, CLI acceptance and workspace fixtures cover basic setup. Further platform validation belongs to T27_release.
- T3–T5. Tamper rejection, duplicate operations, locking, cold recovery and snapshot checks pass. T3_upgrade and T5_scale cover interrupted upgrades and larger workspaces.
- T6–T8. Graph and revision fixtures cover cycles, inheritance, invalidation and previews. T7_registry and T8_impact refine reset scope and explanations.
- T9–T10. Ranking and single-worker contention are covered by SQL and concurrency tests. T9_aging and T10_claims address prolonged waits and multiple owners.
- T11–T12. Trusted checks, stale inputs and intent reconciliation have fixtures. T11_inputs and T12_recovery extend coverage.
- T13. User-controlled portability supersedes managed Git refs. The adaptive and advanced suites exercise Git-free execution, plan export and replay from a copied journal.
- T14–T16. Context compilation, CLI execution and MCP parity have fixtures. T14_context and T16_protocol cover overflow and cancellation. T15 remains covered by CLI regression tests.
- T17–T18. Skill round trips run in disposable profiles. T17_hosts requires installed clients. T18_setup covers this reconciliation and recovery test.
- T19–T22. Declaration lookup, context reuse, simulations, isolation and review are implemented. T19_symbols, T20_session, T21_forecast, T22_assign and T22_integrate track remaining work.
- T23–T24. Reviewed mappings and stable-ID migration have repeatable fixtures. T23_reconcile and T24_mapping cover duplicate detection and broader layouts.
- T25. Five reversible configuration fixtures pass. Real lifecycle validation is combined with T17_hosts.
- T26–T28. Synthetic benchmarks and Linux package tests exist. T26_eval, T27_release and T28_review retain production and publication gates.

## Development workflow for 0.2.0

Use the named plan `v020` with `--json` and `{"plan_id":"v020"}` on health,
resume and start. Seed from `development-v020.json` only when that named plan
is empty. Include the name in every subsequent request. Do not replace the
default plan. Use the [everyday workflow](GUIDE.md#everyday-workflow-in-the-development-build)
with independent review. Recheck shared files before resolving impact holds.
