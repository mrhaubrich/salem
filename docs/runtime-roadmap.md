# Model budgets and optional local runtime

Planning only, based on Salem v1.0.0 at b5f1d813. The tracked named plan
`roadmap` owns the task contracts, release membership and decisions. Do not
reimport the historical seeds. No proposed setting, command or service below
is available merely because it appears here.

## Consolidated audit

The baseline at revision 1477 had 45 verified tasks, no active owner, no stale
evidence and no next release. The default plan was empty. The legacy backlog
and ROADMAP.md are historical. Full MCP status, audit, changes, recovery,
export-plan, roadmap, decisions, preflight and batch informed this plan.

| Existing boundary | Reuse and gap |
| --- | --- |
| src/main.rs, src/mcp.rs, src/store.rs | CLI and stdio MCP share run/run_controlled for workspace operations. Some handlers dispatch directly. Classify each before moving anything. src/client.rs edits host configuration. Keep that separate from runtime selection. |
| src/model.rs, src/workflow.rs, src/claims.rs, src/recovery.rs | Reuse validation, transitions, revisions, worker leases, durable checkpoints and pending effects (SRM006–008, 028–029, 039–040). Never create a second reservation authority. |
| src/cache.rs, src/store.rs, src/migration.rs | The portable journal owns task history. Snapshots use short-lived SQLite opens, read-only on load, with a 32 MiB serialization bound. Coordinator locking uses the directory on Unix and coordinator.lock on Windows. Preserve shared reads, exclusive mutations, synced event publication and migration backups. |
| src/guard.rs, src/updates.rs, src/telemetry.rs | Checkout guard.sqlite uses immediate transactions and a busy timeout. Per-user update discovery reserves lookups transactionally. Telemetry has a consent-controlled short-lived uploader. These have distinct lifetimes and privacy boundaries. Never discard them as disposable snapshots. |
| src/routing.rs, src/pipeline.rs, src/packets.rs, src/handoffs.rs | Extend SRM007, 014–020, 026–027, 035–038. Existing economy, balanced, quality and performance rank choices. Guard limits usage. Neither alone expresses a qualitative spending ceiling plus recipe readiness. Reuse preflight, calibration, failure classification, packet rotation and paired benchmark reporting. |
| scripts/install.sh, scripts/install.ps1, src/install.rs, tests/package.py | SRM030–031 already handle discovery, guarded upgrades, stock skill transitions and rollback. Add service-aware draining and recovery. Retain user customizations. No second updater or telemetry queue. |

## v1.1.0 · Make complex tasks executable on a smaller budget

BUD1 records the requested rule. BUD2 proposes an optional local `budget`
setting, distinct from ranking preferences and existing numerical safety limits.
No currency, credits or token counts are required to choose a profile.
Unset preserves legacy behavior. Recommend **guided** when opting in.

| Profile | Planning and design | Execution, tests and review |
| --- | --- | --- |
| strict | Deterministic tools and the lowest-cost tier only. Split or pause if insufficient. | Same ceiling, including independent review. Defer when no qualified independent reviewer exists. |
| guided | Start cheap. Allow explicitly authorized specialist preparation for unresolved design, and independent specialist review for high risk. | Scripts first, then lowest-cost capable execution from a validated recipe. Pause for approval or replan if insufficient. |
| flexible | Select the cheapest capable model for each role within the user's authorized bands. | Broader choices require explicit authorization. Explain changes and record the reason before switching. |

A lower budget restricts eligible choices. It never removes required checks.
Intersect all applicable ceilings and permissions. Filter unavailable models,
missing capabilities, unsafe context sizes and unsupported efforts before
ranking. Lightweight means the stack's lowest cost tier (Luna here). If
unavailable, report the gap. Do not relabel a more expensive model. Treat
unknown cost ordering as unresolved. Keep host catalogs local. Recompute
after drift, retries or model removal. Historical calibration cannot widen
permissions. Approval is scoped to role and operation. No silent escalation.
Expose effective profile, reason, blockers and safe alternatives in preflight.
Share the same behavior across CLI, MCP and skill without compulsory new fields.

### Planning output contract

Always prepare complex work before delegation, even without a budget setting.
Resolve design once. Store a compact implementation packet with pinned intent,
decision IDs, inputs, file and symbol boundaries, interfaces, concrete algorithms,
small illustrative code when useful, negative cases, expected results, checks,
rollback and stop conditions. Save rationale, never private reasoning traces.
Reuse common context by reference. Reject stale or incomplete recipes. Treat
examples as data. Require authorization for script execution. Preserve original
risk for review while assessing residual implementation difficulty separately.

For SRM050, a concrete recipe for the fallback branch is below.

1. Select embedded before discovery when disabled or explicitly embedded.
2. If required, reject an absent or incompatible daemon. In auto, permit local
   fallback only before delivery, with fallback enabled, confirmed compatible
   storage, no ambiguous writer and a fresh coordinator check. Fail closed for
   suspicious endpoints and authorization failures.
3. After send, bind operation ID to workspace, plan, caller and exact request.
   If the reply is lost, inspect committed history, status and pending effects.
   Return a known result or an explicit unknown outcome. Never silently replay
   an ambiguous mutation. Identical safe retries reuse the original ID.
4. Test by dropping the reply after claim commit. Expect one revision advance,
   one lease, no second dispatch and the original owner after cold replay.
   Changing payload under the same ID must fail.

## v1.2.0 · Optional local daemon

LOC1 and LOC3 preserve local operation and storage invariants. LOC2 and LOC4
are proposed choices pending review. Retain the single Rust binary. Use a small
dispatch boundary between adapters and existing core. Pass a validated workspace,
plan, operation, cancellation, deadline and restricted authority explicitly.
Never switch a shared process working directory or reuse one caller's trust
profile, environment or grants for another. Keep host-sensitive checks, script
authorization, provider/model calls and privileged configuration with the host.
A restricted client must stay embedded or fail closed if isolation cannot be
preserved. No automatic model invocation, including on restart or failure.

Embedded is complete offline and leaves no daemon. Defaults are daemon disabled,
autostart off, safe fallback allowed only in auto. An explicit embedded choice
never probes IPC. An explicit daemon choice requires a compatible authorized
instance. Auto never installs or starts anything. A manual start grants no
login permission. Keep existing MCP tools, compact responses, cancellation and
error contracts. Surface daemon diagnostics only when relevant.

Prefer Unix domain sockets and Windows local named pipes over loopback HTTP.
No public listener, firewall change or mandatory TLS infrastructure. Verify
both peers, enforce per-user endpoint permissions and reject remote access.
Validate path ancestry, caller grants, temporary file ownership and process
identity before cleanup. A PID alone is insufficient. Bound frame lengths,
decode depth, timeouts, in-flight calls and cancellation. Negotiate protocol,
capabilities and storage compatibility separately from binary version. Benchmark
serialization before optimizing. Keep business rules independent of transport.
Server and Cloud may reuse contracts later. Exclude remote APIs, deployments,
accounts, billing, tenancy, authentication services, remote execution, sync,
cloud storage, new database engines and dashboards.

### Lifecycle and services

| Proposed daemon command | Required behavior |
| --- | --- |
| start / foreground | Single owner under concurrent starts. Manual only, including headless sessions. |
| stop / restart | Stop accepting work, drain or safely checkpoint, preserve leases, release resources and verify health after restart. |
| enable / disable | Explicit, reversible user startup registration only. Never infer permission from installation, start or upgrade. |
| status / logs / doctor | Bounded redacted report of PID, version, uptime, health, compatibility, clients, operations, storage, jobs, resource use, failures and cached update information. |

Prefer systemd user units where supported, launchd user agents and a Windows
per-user logon task after evaluating Windows Services. Detect capabilities,
provide a manual fallback and avoid required root, administrator or Docker.
Protect service definitions against unauthorized edits. Uninstall removes only
owned runtime endpoints and registrations, preserving projects and integrations.

Keep SQLite connections scoped and bounded. Separate user, workspace and plan
state. Preserve application locks for mixed-mode peers. Revalidate cached
revisions under lock. Never hold a transaction across IPC, subprocess or network
waits. Quiesce all writers before migration, back up matching source and journal,
then validate replay before activation. Recovery must preserve committed history
even if all rebuildable caches are missing. Never reset a guard or lease on crash.

Each approved job declares ID, enabled state, trigger or interval, dependencies,
resource budget, timeout, retry/backoff, failure disposition, concurrency limits
and side effects. Use lazy timers/events, bounded workers and queues, configurable
memory and intervals, log rotation and graceful cancellation. Prefer on-demand
work when idle. Consider update notices, expiration hints and existing consented
queue maintenance first. Defer unrelated monitoring, script registries, retention,
cleanup and indexing. Do not duplicate caches or silently clear reservations.
Network work follows existing opt-ins. External telemetry stays off by default.

Respect update policy, share cached results, notify without an agent, stage only
authorized verified files and wait for a safe activation point. Check CLI, MCP,
skill and daemon compatibility, restart safely, health-check and roll back on
failure. Never interrupt active work. Keep existing on-demand paths usable.

### Evidence required before readiness

| Injected failure | Expected result |
| --- | --- |
| Missing daemon, start failure, incompatible client or daemon | Explicit mode-specific result, no implicit install, no unsafe fallback. |
| Concurrent starts, stale PID or endpoint, wrong user, malicious path | One legitimate owner, no unauthorized connection, deletion or registration. |
| Client or daemon crash, timeout, cancelled request, unknown write result | Bounded response, reconcile before retry, no duplicated effect or orphaned reservation. |
| Locked database, interrupted migration, OS shutdown | Bounded contention, coherent journal replay, recoverable backups and valid leases. |
| Interrupted update, shutdown with active task | Drain or defer activation, safe restart or rollback with prior permissions intact. |
| Failed service, sustained load, unavailable network | Bounded work, isolation, backoff, no busy loop, offline clients remain usable. |

Test each mode, transitions, old projects, concurrent clients, CLI/MCP parity,
install/uninstall and rollback on native Linux, macOS and Windows. Compare equal
workloads with the same source, tasks, concurrency and acceptance. Record build,
host class, warmup, repetitions, idle CPU and memory, peak memory, startup and
shutdown time, IPC latency percentiles, throughput, disk activity, cache hits,
maintenance overhead and failures. Include client and daemon costs. Set resource
thresholds after measurements. Unknown stays unknown. Require a separate reviewer
or human and native evidence. Never treat a benchmark or CI alone as sign-off.

## Execution map

Use full MCP preflight before each claim. The default batch remains four.
Initial 1.0 advice without a live catalog is abstract. These tiers are capability
recommendations, not spend authorization or confirmed host models.

| SRM suffixes | Planning | Implementation | Independent review |
| --- | --- | --- | --- |
| 041, 044, 052 | 3 high | 2 medium | 3 high |
| 042, 043, 045, 047–049, 051, 054–055 | 4 xhigh | 3 high | 4 xhigh |
| 046, 050, 053 | 5 xhigh | 4 xhigh | 5 xhigh |

Use deterministic verification throughout. Documentation requests tier 1 low.
Reassess execution from the prepared packet and actual catalog before assignment.
Never force a low tier through an unresolved capability requirement.

- 040 unlocks 041 and 042 in parallel. Both feed 043, then 044.
- 044 unlocks 045, 046 and 047. 045 feeds 051 and 052. 047 feeds 048 and 049.
- 045, 046, 048 and 049 feed 050. 050 and 051 feed 053.
- 050, 051 and 052 feed 054. 053 and 054 feed 055.

Check scopes before every batch. In particular, 053 reads daemon code that
054 edits. Serialize these until their interfaces are frozen and scopes can be
narrowed. Tasks adding isolated modules must exercise them in standalone tests
before wiring through shared binary entry points. Keep proof targets separate
from execution hosts. No claims, deployment or publication are part of planning.
