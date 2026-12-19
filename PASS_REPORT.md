# Salem implementation report

## Scope and disposition

This local development pass builds on c922739. It covers revision impact, MCP planning, parallel forecasting, isolated worktree recovery and worker commit review. The package manifest remains at 0.1.0-alpha.3. The previously distributed Alpha 3 archive does not contain these changes. No release, tag, external push, live model run or remote deployment was performed.

## Changes in this pass

- **T8**. CLI and MCP preview accept a full replacement or partial edit at the current revision. They run the real revision logic against a clone and list additions, removals, changed effective contracts, indirect resets, evidence and progress at risk, registry changes and projected readiness. A preview reserves nothing. It cannot override an active task or pending effect.
- **T16**. MCP exposes preview and patch, shares task schemas across planning operations and advertises bounded scheduling options. Git operations stay CLI-only.
- **T21**. Optional simulation waves produce a schedule, model tiers, effort totals, conflicts, outstanding dependencies and stop conditions. The default, shortest-effort and critical-path profiles apply to batches, forecasts and isolated assignments. The normal next policy is unchanged.
- **T22**. Batches compare normalized file scopes, including directory overlaps, and exact named resources. They share one effort budget per wave. Unsafe paths, missing declarations and pending effects fail closed for selection. Stale checked evidence blocks scheduling previews. The coordinator preflights contracts and case-colliding directory names before isolation. On partial failure it attempts non-forced cleanup of earlier clean worktrees still at the original HEAD. It reports retained paths.
- **T22**. The read-only review-work CLI checks a returned commit against the current revision, base HEAD, task eligibility, contract fingerprint, ancestry, file modes and exact declared file set. It reports net changes. It cannot establish authorship or approve code.
- **T26–28**. Added regression coverage to CI, a separate forecast benchmark, operating instructions, an unreleased changelog entry and a standing implementation reporting requirement in AGENTS.md.

## Local verification

| Check | Result |
|---|---|
| Locked debug and release builds, formatting and Clippy with warnings denied | Passed |
| Rust unit tests | 4 passed, including 625 state combinations compared with SQL |
| Repository and SQL fixtures | Passed, including 279 SQLite cases |
| Acceptance, features, runtime, advanced and migration suites | Passed |
| New planning suite | Passed CLI/MCP parity, preview immutability, actual invalidation, conflicting scopes, resource budgets, pending effects, blocked/reported work, replay, worktree fault injection and worker diff rejection |
| Upgrade and backup restoration | Passed ordinary schema 2 checkpoint round trips with Alpha 2 and pre-pass Alpha 3 binaries |
| Package installation | Linux x86-64 checksum, metadata, version, skill install/remove, self-import and cold replay passed |
| Existing simulation regression | Byte-identical global and strict 60-task outputs and adaptive 1,000-task outputs against the pre-pass debug binary |
| Forecast stress fixture | 1,000 tasks across 25 dependency layers, 20 exclusive resources, 50 waves. All tasks scheduled exactly once after prerequisites. Median 81.16 ms for 10 measured release CLI calls after 2 warmups |

Run the commands in GUIDE.md for the new operations. The benchmark is synthetic and includes process startup and output. The new workload has no prior equivalent. No production throughput or model-cost claim follows from it.

## Compatibility and limits

- Existing plans that omit resources retain the old task serialization. A journal containing a new resources field can fail to load in older executables. Back up the entire workspace and executable first. The rollback test covers existing fields only.
- Forecasts assume success and retain current wait counts. They cannot predict unavailable tools, future failures, lease changes, model capacity or collisions in undeclared or aliased files. Resource exclusion is advisory within one selection. It is not a distributed lock.
- A worker review checks committed net changes only. It does not persist an assignment, compare uncommitted worker changes, inspect every intermediate commit, merge code or run its tests. Review all workers before the base or revision changes. Reverify combined changes independently.
- The package inventory still has 8 of 78 dependencies without top-level notices. Public distribution remains gated by license and security review, provenance and signing. macOS, Windows, live host processes and private production projects were not tested here.

## Remaining roadmap work

These are open implementation or verification areas, not estimates of completion. Existing functionality is summarized to distinguish missing work from missing evidence.

| ID | Current coverage | Remaining work or evidence |
|---|---|---|
| T1 | Locked Rust build and local regression harness | Verify clean platform CI on the exact revision |
| T2 | Root discovery, named plans and lazy initialization | Expand concurrent first-use tests across operating systems and filesystems |
| T3 | Schema 1/2 replay, strict JSON and event hashes | Test interrupted upgrades and establish an explicit compatibility policy for new contract fields |
| T4 | Local writer lock, idempotent operations and chain validation | Broaden crash injection and fork reconciliation beyond local locking |
| T5 | SQLite snapshots, prefix validation and streaming replay | Measure incremental indexing at monorepo scale. Full journal hashing remains |
| T6 | Hierarchy, dependency cycles and phase gates | Stress deeply nested and dense strict-phase graphs |
| T7 | Symbol links, requirements and decision registries | Expand blueprint and acceptance coverage and narrow registry-wide resets |
| T8 | Full and partial revision previews and invalidation | Add field-level explanations for changed contracts and causal paths for resets |
| T9 | Global, strict and adaptive ranking | Calibrate routing and starvation behavior on representative workloads |
| T10 | Single active worker, leases, recovery and progress | Durable multi-worker claims and ownership across machines |
| T11 | Trusted profiles and input/environment audit | Strengthen dependency closure, sandboxing and evidence portability |
| T12 | Intent and reconciliation records, failure escalation | Exercise crash windows around real integrations with explicit authorization |
| T13 | Scoped checkpoints and explicit remote confirmation | Resolve divergent histories and revalidate merged evidence |
| T14 | Bounded contracts and selected declaration excerpts | Broader language coverage and resumable selection when mandatory context exceeds budget |
| T15 | CLI lifecycle and new planning commands | Extend machine-readable error and option documentation |
| T16 | Shared stdio tools and planning schemas | Cancellation, typed error coverage and live client interoperability |
| T17 | Reversible skill and configuration fixtures | Verify installation and lifecycle events in real hosts |
| T18 | Self-import smoke test on 28 backlog tasks | Reconcile real completion claims with human-reviewed evidence |
| T19 | Cached declaration ranges and static import checks | Persistent incremental indexing, aliases and dynamic imports |
| T20 | Compact queue formats, budgets and fingerprints | Session-bound acknowledgments, richer deltas and client-specific token measurements |
| T21 | Bounded waves, three profiles and tier suggestions | Calibrate cost, duration and risk. Model actual resource availability and failures |
| T22 | Advisory batches, worktree isolation, cleanup and scope review | Durable assignment tracking, dispatch, cross-worker coordination and post-integration verification |
| T23 | Three-way migration, reviewed Markdown mapping and limited rollback | Reconcile imported claims against code and trusted checks. Broaden safe undo |
| T24 | Four versioned Salem fixture layouts | More upstream versions and reviewed generic mappings for unknown layouts |
| T25 | Five client configuration fixtures | End-to-end installed-host lifecycle matrix |
| T26 | SQL comparisons and local synthetic benchmarks | Production repository matrix and authorized live model quality, latency and cost measurements |
| T27 | Linux archive, checksums and backup tests | Platform upgrade failure matrix, reproducible builds and artifact attestations |
| T28 | Documentation, security policy and inventory | Owner and naming confirmation, license review, history and vulnerability screening, signed release evidence |

The highest-priority follow-up is durable assignment tracking with revision-bound ownership and independent checks after integration. Keep one coordinator until those guarantees exist.
