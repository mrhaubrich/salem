# Salem changelog

## 1.2.0

- Add an optional per-project local daemon with explicit user startup registration and shared core dispatch.
- Add a project budget ceiling via .salem/runtime.json. Preserve unconfigured project routing.
- See [daemon operations](docs/daemon.md) for runtime selection, security and compatibility limits.

## 1.1.0

- Restrict model advice by qualitative budget across CLI, MCP, preflight and bulk previews. Preserve unconfigured routing and independent review.
- Carry bounded implementation recipes across sessions with source, prerequisite and intent checks. Upgrade all advising clients before relying on budget enforcement.
- Back up matching sources and journal before upgrading. Stock 1.0 skills support guarded rollback.

## 1.0.0

- Establish the stable CLI, MCP and portable journal workflow. Add a cold-session recovery rehearsal and release artifact audit.
- Upgrade stock 0.20 skills with guarded rollback. Back up matching sources and journals before upgrading; preserve customized integrations.
- Provider routing uses the host catalog. The rehearsal uses a fixture and does not certify live model availability.

## 0.20.0

- Add reproducible local efficiency workloads and paired benchmark reporting via CLI and MCP. Missing measurements remain unknown.
- Upgrade stock 0.19 skills with guarded rollback. Benchmark observations remain caller-attested.

## 0.19.0

- Add optional evidence-based calibration to routing advice. Supply versioned model catalog entries, task domains and historical observations. Sparse or unmatched evidence keeps default routing.
- Add policy evaluation with versioned snapshots, pairwise evidence, explicit review, deterministic replay and revert. Evaluation never activates a policy automatically.
- Upgrade readers before sharing new data. Stock 0.18 skills transition to 0.19 and back on rollback. Preserve customized integrations and back up the journal and source before upgrading.

## 0.18.0

- Add shared, versioned intent profiles for software, delivery, content, data, interactive experiences and media. Compare exact values, measured ranges and independent reviews against pinned evidence. Missing observations remain pending.
- Upgrade all readers before proposing profile_v1 intentions. Stock 0.17 skills transition to 0.18 and back on rollback. Preserve customized integrations and back up the journal and source before upgrading.

## 0.17.0

- Add cached, policy-controlled update discovery and compatibility diagnostics. Checks work offline with bounded cached results and never install automatically.
- Add guarded installation and rollback for executable and stock skill upgrades. Stop writers and retain a matching project backup before upgrading. Customized integrations remain under user control.

## 0.16.0

- Added typed links, transitive invalidation and explicit symbol conflicts across reservations and offline handoffs.
- Added the portable batch profile and expired claim hints. Existing scheduling defaults remain unchanged. Upgrade all readers before using new task fields or dependency kinds.

## 0.15.0

- Reserve role budgets per checkout, reconcile actual usage and recover interrupted reservations.
- Classify failure reports and bound retries. Hosts retain control of dispatch, quota and authorization. Existing plans require no migration.

## 0.14.0

- Added separately authorized execution summaries via CLI and MCP. Existing consent stays basic.
- Added daily quality, coverage and efficiency reports with configurable retention. See [privacy and rollback](TELEMETRY.md).

## 0.13.0

- Pin approved screen, component and flow references by revision and content digest.
- Route nine design roles to available, authorized host tools or local manual work.
- Check captured behavior, environment, visual thresholds and drift against approved intent.
- Upgrade all readers before proposing design_v1. Older binaries cannot replay those proposals.
  Back up source, artifacts and journal together. Existing plans need no conversion.

## 0.12.0

- Request intent-aware context for each handoff role via CLI or full MCP.
- Recover current handoffs, flag stale records and request symbols within explicit budgets.
- Reuse source excerpts across compatible tasks and roles with session-scoped receipts.
- Existing calls and journal formats remain compatible. No new telemetry fields.

## 0.11.0

- Negotiate task-scoped Codebase Memory and RepoWise capabilities through the host.
- Add optional, default-off aggregate telemetry with offline inspection and revocation.
- No mandatory service, secondary index or journal schema upgrade.

## 0.10.0

- Classify tasks locally, select minimal role pipelines and preview bulk routing changes.
- Keep independent review and verification mandatory. No journal format change.

## 0.9.0

- Record proposals, decisions, scope, rationale and rejected alternatives.
- Pin approved baselines, inspect revision differences and retain historical evidence.
- Require per-property validation and check referenced artifacts before acceptance.
- Upgrade peers before writing intention events (schema 11).

## 0.8.0

- Add lazy preflight, role handoffs, recovery and portable artifact verification.
- Upgrade peers before using source-bound checkpoints and handoffs (schema 10).

## 0.7.0

- Plan cross-phase deliveries with optional versions, milestones, prerequisites and task-backed gates.
- Inspect freshness, compare scope, prepare changelogs and record checkpoints and manual receipts offline.
- Use roadmap, release-set and release-record through CLI or full MCP. Upgrade every reader before writing release events.

## 0.6.0

- Select a model and reasoning effort separately for eleven roles via CLI and both MCP profiles.
- Keep optional task routing portable across hosts. Support role-specific retries, independent reviews and deterministic verification.
- Existing tasks and single-task advice continue to work. Upgrade peers before sharing routing fields. See [role routing](GUIDE.md#role-routing-in-060).

## 0.5.0

- Separate portable implementation from platform evidence. Add typed dependencies, shared reads, shared resources and per-machine hardware locks.
- Preview bottlenecks and proposed changes with optimize. Exchange reviewed host evidence manually.
- Back up legacy events before appending schema 8. Upgrade all writers together. See [the guide](GUIDE.md#portable-scheduling-and-upgrades-in-050) for rollback.

## 0.4.0

- Map child projects to repository directories, view progress and external prerequisites, filter by phase, and reserve disjoint work across children. Share decisions or restrict a decision to a child.
- Preview and apply a mapping without replacing an existing plan. Combine separate exports into a reviewed new plan with pending tasks and namespaced IDs.
- Exchange offline completion reports against a common base with conflict detection, review and local verification. Source synchronization is separate.
- Back up source and journals first. Mapped plans use event schema 7. Upgrade all writers and see [MONOREPO.md](MONOREPO.md) for migration and rollback.

## 0.3.0

- Record structured decisions with rationale, scope and supersession. Validate and surface conflicts explicitly declared between applicable accepted decisions. Provide CLI and MCP decision lookup, compact task context scoped to applicable decisions, and decision suggestions through the Salem skill.
- Back up the complete `.salem` journal and keep the matching previous executable before upgrading. For rollback, stop all writers and restore the journal backup with that executable; preserve newer work separately for deliberate reconciliation.
- The updated CLI, MCP server and skill are needed for decision lookup and context behavior. Existing CLI commands remain available.

## 0.2.1

- Install the Salem skill and register MCP for detected Codex, Claude Code, Copilot CLI, VS Code and OpenCode profiles. Report results in the terminal and preserve existing entries. Set `SALEM_NO_AGENTS=1` or pass `-NoAgents` to skip agent setup.

## 0.2.0

- Add the atomic everyday workflow: start or resume work, record progress, finish tasks and inspect health in compact CLI and MCP replies. Retain legacy commands for existing clients and scripts.
- Reuse session context across unrelated revisions, support incremental context replies, and bound cached token counting.
- Detect declaration and body changes, trace affected consumers and focus review questions on impacted work.
- Add minimal task drafts with deterministic defaults and effective dependency handling.
- Suggest model tiers from host capabilities. Salem does not select or dispatch a model.
- Bound larger replay, scheduling, source scan and memory workloads.
- Journal events can use schema 6. Back up `.salem` and keep the matching previous executable before upgrading; older releases cannot read schema 6 events. See [upgrade and recovery](GUIDE.md#upgrade-and-recovery).

### Migration from 0.1.0-alpha.3

No journal conversion is required. Keep the whole journal and matching source files together. Once 0.2.0 writes a schema 6 event, an alpha 3 binary cannot safely use that journal. For rollback, stop writers and restore the pre-upgrade journal backup with the alpha 3 executable. Keep later work aside for deliberate reconciliation.

The workflow commands are additive; the legacy CLI and existing plans remain available. Update the binary on every writer before using schema 6 features. Review the operator guide for the current workflow and client compatibility details.

## 0.1.0-alpha.3

- Install on Linux x86-64, macOS Intel and Apple Silicon, or Windows x64. User-local installers check the package digest and version.
- Back up the journal before upgrading. Git-bound assignments and scoped registry edits write schema 5. Ordinary claims remain Git-independent.
- Reuse session-scoped context, preview worker capacity, map additional JSON layouts and verify combined worker results.
- Updated the bundled SQLite dependency and packaged license inventory.

- Reserve independent tasks with claim, renew ownership through checkpoints and explicitly reclaim expired reservations. Reservation events use schema 4. Keep a matching backup before upgrading.
- Cancel queued MCP requests and lock waits. Errors distinguish malformed JSON, invalid parameters and tool conflicts.
- Inspect exact, edited and ambiguous declaration locations without rewriting uncertain references.
- Include external toolchain and configuration inputs in trusted verification profiles.

- Run without Git. Removed handoff and sync. Use versioning and export-plan to choose a private, portable or shared workflow. Existing branches are untouched.
- Track referenced file changes and declaration headers, redirect unchanged moves, flag ambiguous contracts and invalidate affected progress. The updated skill handles user questions.
- Back up the project before upgrading. File analysis records require schema 3 support. Older builds must use a matching backup.

- Preview full revisions and patches through CLI and MCP. Apply reviewed patches through MCP.
- Forecast bounded parallel waves with effort limits, scheduling profiles and exclusive task resources. Older clients cannot load plans containing the new resources field.
- Recover clean worktrees after partial setup failures and inspect returned commits with review-work.

### Migration

- Review old and incoming checklist tasks side by side. Map moved or renamed lines to existing Salem IDs, name additions and explicitly acknowledge removals.
- Bind Markdown updates to the reviewed merge. Conflicts, stale input and incomplete mappings fail before publication. Repeating an unchanged update with a fresh preview leaves the revision unchanged.
- Identify the Salem adapter revision and task count in migration previews. Reject duplicate normalized source IDs.

### Runtime and installation

- Reuse declaration ranges across MCP requests, stream journal verification and compute eligibility directly from the graph. Simulation reuses its ranking.
- Check the installed version with `salem --version`. See GUIDE.md for upgrade and restoration steps.
