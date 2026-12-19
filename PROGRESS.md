# Salem engineering handoff

Canonical repository [mrhaubrich/salem](https://github.com/mrhaubrich/salem), Apache-2.0. Work from GitHub main. Local scratch commit IDs are different. The numbered roadmap describes production targets. Passing alpha tests do not mark an entire roadmap task complete.

## Implemented and covered by the Linux pipeline

- T1–5. Rust CLI, pinned dependencies, read-only discovery, event integrity, operation IDs, optimistic revisions, file locks, hash-checked disposable SQLite snapshots and journal replay.
- T6–10. Hierarchy, symbols, requirements and decision references, milestones, phase policies, critical-path effort estimates, ranked choices, worker labels, affected-task invalidation, full-contract replacement and effort totals.
- T11–13. Manual or workspace-bound checks, last-check evidence, input audit, explicit local Git checkpoint branches and clean-clone tests.
- T14–18. Bounded context, compact MCP replies, reversible skill installation, public backlog preview and self-import smoke checks.
- T20–27. Paginated status with compact JSON or tabular TOON, simulation, Markdown and backlog migration, guarded rollback, five client profile fixtures, byte measurements and Linux packaging.

## Remaining production gates

1. T3–5. Reject duplicate JSON keys, version journal upgrades, handle divergent histories, and measure incremental SQLite projections beyond the current snapshot cache. Do not skip corruption checks.
2. T6–10. Validate requirement and decision definitions against a registry. Preserve edits through explicit change sets. Add expiring worker leases, multi-agent isolation and starvation/load tests.
3. T11–13. Reconcile interrupted external side effects, diagnose repeated failures and bind evidence to full toolchain and environment inputs. Support remote-confirmed handoff and safe rebasing of multiple snapshots. Scope today covers existing files only.
4. T14–19. Add symbol-aware context selection, architecture enforcement, native lifecycle hooks, protocol negotiation, live client tests and a real self-hosted backlog reconciled with evidence.
5. T20–25. Benchmark real tokenizer costs, session deltas, parallel resource conflicts, source-specific adapters, version checks and three-way imports. A checkbox import is not a full migration of a planning framework.
6. T26–28. Benchmark cost per verified task across models, test OS portability, review third-party licenses and security, sign artifacts, test update and rollback across versions, then decide release readiness. No stable release yet.

Use the successful Check job for the exact commit as evidence. Keep Cargo.lock committed. Preserve prior journals and test new features in disposable profiles and Git repositories.
