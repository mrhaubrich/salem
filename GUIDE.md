# Salem operator guide

## Setup

Build with `cargo build --release --locked` on Linux. Put the binary in its permanent location before generating a client entry. Choose an existing private configuration directory. Run `salem client codex preview /absolute/path/config.toml`. Review the entry and backup location. Use the same command with `install` or `remove`. The installer creates an external recovery backup under ~/.local/state/salem/backups, keeps unrelated settings and refuses to overwrite an existing entry or undo later edits. Recovery copies can contain private settings. Keep this directory private. Configurations must be valid TOML for codex or strict JSON for claude, copilot, vscode and opencode. JSON comments and trailing commas are unsupported. Never point the installer at an untrusted profile.

### Monorepos

See [Monorepo migration and offline coordination](MONOREPO.md) for project maps, separate plan exports, scoped reservations and exchanging completed reports. Keep one authoritative integration journal. Never merge event directories.

## Installer agent setup

The repository installers check for these existing user directories. They skip absent profiles and never search the current project for agent settings.

| Agent | Profile | MCP file | Skill root |
| --- | --- | --- | --- |
| Codex | `~/.codex` or `CODEX_HOME` | `config.toml` in profile | `~/.agents/skills` |
| Claude Code | `~/.claude` | `~/.claude.json` | `~/.claude/skills` |
| Copilot CLI | `~/.copilot` | `mcp-config.json` in profile | `~/.copilot/skills` |
| VS Code | `Code/User` under the platform configuration directory | `mcp.json` in profile | `~/.agents/skills` |
| OpenCode | `~/.config/opencode` | `opencode.json` in profile | `skills` in profile |

VS Code uses `~/.config` on Linux, `~/Library/Application Support` on macOS and `%APPDATA%` on Windows. The scripts respect `XDG_CONFIG_HOME` for Linux VS Code and OpenCode. OpenCode profiles with `opencode.jsonc` require manual MCP setup.

The terminal shows installed, unchanged, preserved or skipped items. A preserved MCP entry may still point to an older executable. Inspect it if you moved Salem. Skipped integrations leave the CLI available. Use `SALEM_NO_AGENTS=1` or `-NoAgents` to skip all profile changes. MCP recovery backups are still created for successful registrations.

Before uninstalling, run `salem client NAME remove ABSOLUTE_CONFIG_PATH` for each registration created by the installer, then `salem remove-skill ABSOLUTE_SKILL_ROOT` once per installed skill root. Codex and VS Code share a skill. Keep it if either agent still needs it.

For manual setup, install the skill separately with `salem install-skill /absolute/path/to/skills`. Verify the MCP process runs from the selected checkout. Restart the client and inspect status before editing. The host suite uses disposable profiles. It checks Codex CLI discovery when installed and exercises MCP resume directly via the configured command. Other profile fixtures do not establish that a client launched successfully. Using the CLI directly is always possible.

## Everyday workflow in the development build

Build from source. If you installed the Salem skill with an earlier binary, remove it with that binary before replacing the executable; install the updated skill after the upgrade. Before upgrading, stop writers and back up the entire project, including .salem, matching source files, untracked files and the current executable, outside the project. Verify the backup is readable and test the new binary on a disposable copy. Restore the matching backup and executable together to downgrade. Existing plans and legacy commands still work. New batched steps
and parallel grants require an updated binary on every writer. If you installed the skill from an earlier binary, remove it with that binary before installing the new copy. Preserve local customization separately. No migration command is needed.

For a project with a plan, run `salem start`. Read the task, scope and checks.
After doing the work, use the returned revision and task ID. For example, if
task A started at revision 2 and the stated tests actually passed, run

```sh
echo '{"revision":2,"id":"A","evidence":"Unit tests passed"}' | salem finish
```

Ordinary tasks need no intermediate checkpoints. Finishing reports work for
verification. It never approves a review. Named checks still require explicit
step evidence and the trusted check command. For a two-step task, record both
steps atomically with the following request or include the same steps in finish.

```sh
echo '{"revision":2,"id":"A","steps":[{"step":1,"note":"Edited parser"},{"step":2,"note":"Ran parser tests"}]}' | salem progress
```

Use the latest revision after every mutation. A rejected batch records no steps.
Use `salem resume` for current work and `salem health` for outstanding decisions,
stale checks, lease problems and suggested actions. Legacy `salem status` returns
its original snapshot. Supply `--json` and the same `plan_id` throughout a named
workflow. Add `"verbosity":"full"` for the underlying snapshot. With an explicit
revision and unique `operation_id`, retry an identical mutation safely. A replay
returns its saved receipt and current revision without a historical full snapshot.
Check current ownership before acting on an old receipt.

Run `salem start --parallel` to reserve up to four compatible tasks, or
`salem start --parallel 2` for two. JSON clients can send `{"parallel":true}` or
a count from 1 through 32. The coordinator assigns worker names and a default
30-minute lease. Pass each returned worker and ID to resume, progress and finish.
Workers share one revision. If another worker finishes first, read health and
retry with the current revision after confirming ownership. Workers must be
launched by the host. Salem does not create branches or launch paid models.

Use `salem draft` with a tasks array of objectives and acceptance strings.
Review its inferred fields and dependencies before sending the returned plan
to `salem plan`. For optional model selection, send `salem advise` a task and a
host-provided catalog. Refresh the catalog at dispatch if a preference is stale.
Advice never changes task eligibility. For example

```sh
echo '{"task":{"difficulty":2},"catalog":{"availability":"current","models":[{"id":"local","available":true,"class":"routine","capabilities":["code"]}]}}' | salem advise
```

Use `salem mcp --everyday` for eight tools. Its status tool reports health.
Use `salem mcp` or the CLI for advanced recovery and administration.
Set `SALEM_USAGE=1` to emit JSON diagnostics on stderr. Sum request_tokens
and reply_tokens for the task, grouping schema and protocol separately. The
counts use o200k_base, exclude line endings and cover serialized traffic only.
CLI counts JSON input and output for workflow commands. Error estimates are
marked separately. MCP retry recognition includes durable replay receipts and
the last 1,024 operation IDs per server, stored as hashes. Metrics are local,
off by default and exclude model reasoning, billing and unrelated host context.

Review holds can preserve progress while preventing scheduling. A confirmed
break invalidates dependent evidence. Inspect prompts before resolving them.
New source discovery is bounded to siblings of tracked sources in supported
languages. Dynamic dispatch detection is heuristic and covers selected Python
patterns. Explicit files, dependencies and checks remain important.

## Work in a plan

After installation, ask the agent to plan a project. There is no init step. The CLI accepts one JSON object on stdin. Use `status --json`, `simulate --json` or `audit --json` to supply a non-default plan_id. A plan_id is a short ASCII name with letters, digits, underscores or hyphens. Reuse the same plan_id on all calls. Separate journals share the working tree. File conflict isolation across plans is not automated.

Create plans with revision 0. For edits call revise with the current revision and the entire new tasks array. Omitted tasks leave the current plan. Historical records remain. Block active work before revising. Changes invalidate the affected descendants and consumers. Cancel work by removing it and repairing references in the same revision. Do not recycle an ID for unrelated work.

Use policy global (the compatibility default), adaptive or strict in the plan. A trusted local .salem/config.toml may supply a default with `policy = "adaptive"`. Phase order is first occurrence. Strict creates hard edges from the previous phase. Adaptive uses importance, urgency, downstream effort, available unlocks, current phase and wait age. The score bonus stops growing after 20 eligible selections. At 40, the oldest eligible tasks take priority, with equal waits ordered by task ID. Each forecast wave with new selections counts as one round. Resuming alone does not advance the clock. Explicit worker reservations do not advance it either. Risk and uncertainty are advisory. Simulate lists a valid dependency order and a separate current ranking. The order is not a future time prediction.

Use a stable worker string on next to reserve an active task. Pass it on checkpoint, block, complete and resume. An explicit CLI takeover with revision, new worker and note permits recovery. Names are coordination hints, not authenticated identities. Inspect pending effects before taking over. Locks are local to a single journal directory.

Use queue with offset, limit (1–200) and format auto, json or toon. Auto compares encoded JSON byte lengths for the two row payloads. TOON supports only this uniform table. Context budget_bytes refuses oversized records. Neither feature measures model tokens. MCP checkpoint acknowledgements omit the full contract.

## Concurrent reservations

Keep one coordinator workspace and journal. Preview with batch (four by default). Use claim instead of next when several workers need to advance independently. Reserve only ready tasks with complete file and resource declarations. Each mutation uses the latest shared revision. Refresh status after a revision conflict and inspect current ownership before retrying.

```sh
echo '{"revision":1,"id":"A","worker":"one","lease_seconds":600}' | salem claim
echo '{"revision":2,"id":"B","worker":"two","lease_seconds":600}' | salem claim
echo '{"revision":3,"id":"A","worker":"one","step":1,"note":"Checked","lease_seconds":600}' | salem checkpoint
echo '{"revision":4,"id":"A","worker":"one","evidence":"Tests passed"}' | salem complete
```

Status lists claims by task with worker and expiration in Unix seconds. Use the task ID and worker on checkpoint, complete and block. Checkpoint can renew a lease (1–86400 seconds). Complete and block release the reservation. Expired claims remain reserved until a coordinator reviews the work and supplies id, revision, new worker, note and lease_seconds to CLI takeover. An invalidated task loses its claim. Do not mix reservations with the single active task workflow. Finish or block all reservations before revising the plan, forecasting waves or using external effect intents. Workers share local locking only. No automatic dispatch or source integration occurs. Back up before using reservations. Schema 4 events require an updated binary.

## MCP errors and cancellation

The stdio reader accepts notifications/cancelled with params.requestId while a tool is queued or waiting for the workspace lock. Cancellation before the commit boundary returns -32800 and leaves the journal unchanged. After commitment begins Salem finishes the write. Check current status before retrying. Tool failures include an error category in result._meta["salem/error"]. JSON-RPC parse, request, method and parameter errors use standard numeric codes.

## Verify

For a task with check set to a named check, declare all relevant existing relative files in files. After complete, use the CLI check with revision and id. Manual verify cannot substitute for a named check. Supply SALEM_TRUST as an absolute canonical path to a private profile outside the repository. Example profile for a trusted Cargo project follows. Substitute the actual workspace and executable paths.

```json
{"workspace":"/home/me/project","checks":{"unit":{"argv":["/home/me/.cargo/bin/cargo","test","--locked"],"timeout_seconds":120,"inputs":["Cargo.lock","/home/me/toolchains/rustc"]}}}
```

For a combined check, give the parent a named check and declare every file used by the parent and its prerequisites. The parent binds the prerequisite contracts, files and recorded evidence. Use `"deterministic":true` in the trusted check profile only if all inputs are known and repeated runs are equivalent. An unchanged parent result can then be reused without advancing the journal. To retry a failed check, send `"retry":true` with the current revision and id to check. The unchanged failure limit still applies. Audit previously verified groups after upgrading and invalidate stale evidence before rechecking.

The optional inputs list belongs to the private check profile. Include lockfiles, toolchain executables, scripts or configuration files read by the check. Relative paths resolve inside the project. Absolute paths must be canonical regular files. Symlinks are rejected. The environment digest includes each input separately. A missing or changed input makes existing evidence stale, including downstream tasks. Undeclared dependencies remain outside coverage.

Run only reviewed commands in trusted repositories. Tests and build scripts can execute arbitrary code. Checks run with a reduced environment and discarded output. The timeout controls the direct child. A passing verdict requires successful exit and unchanged declared inputs. Inspect returned task state and context.last_check. A failed test is a recorded result, so successful journaling does not imply the test passed. Audit identifies changed inputs of verified checks and their dependents. Invalidate before continuing. Only listed file content is covered. Changes to the compiler, environment or trusted profile require manual review. Cache is disposable and must remain local.

## Storage and versioning

Run `salem versioning` for the same advice returned at plan creation. No repository or clean working tree is required for normal planning and execution. Checkpoints record progress locally. They do not save application files.

- For personal work, exclude .salem/ from version control and keep a separate backup. This avoids publishing notes or introducing shared history conflicts.
- For a reusable plan, inspect `salem export-plan` before saving its output to a new file. It includes contracts, registry, policy and any origin metadata. It omits runtime status, verification, checkpoints and worker history. Start fresh using `salem plan < reviewed-plan.json` in another workspace. For a named source use `salem export-plan --json` with plan_id. Choose a target plan_id separately.
- For exact resume, transfer the entire .salem/events or .salem/events-PLAN_ID directory with matching source files through your normal VCS or backup tool. Review task text, paths, symbol names, notes and evidence for sensitive data. Never combine divergent journals. Serialize writers for each shared plan.
- Exclude .salem/cache/ because it is reproducible. Keep trusted check profiles private. Version .salem/config.toml only for deliberate team defaults.

Existing salem/* branches from older builds are left untouched. The former handoff and sync commands have been removed. Use `salem git-changes` for an optional read-only Git status including untracked files outside .salem. Only explicit worktree commands require a clean Git base.

## Adaptive replanning

Declare exact relative files, provides, uses and requires. For lowercase symbols, use explicit references such as `run()`, `bench.run` or a name enclosed in backticks. Plain words in instructions no longer trigger symbol review. Use the uses array for reliable dependencies. Salem fingerprints declared files and recognizes selected literal paths in task prose. It compares declaration headers for Rust, Python, TypeScript and TSX up to 2 MB. Tree-sitter is a syntax aid. Dynamic calls, aliases, database effects and semantic equivalence still require review. No imported code is executed for analysis.

When a tracked declaration disappears, inspect relocations in the review question. Salem searches supported files with the same extension for same-name declarations and compares complete declaration digests. Exact, edited, ambiguous, missing, unknown and incomplete matches are advisory. Review import paths and semantics before editing. Search skips hidden and common generated directories and symlinks, visits at most 20,000 entries and scans up to 64 MB in files of at most 2 MB. Candidate paths are capped at 16 per symbol.

At completion inspect linked_tasks, replan and needs_review. A new claim also checks for external changes. Affected tasks can lose stale verification and progress along with their dependents. Other eligible work can continue. If nothing is eligible after an external change, next can return a new revision with no active task. Always inspect the returned state.

Use `salem changes` to preview changes since the baseline. To record them between tasks, send the current revision to refresh. On older plans without fingerprints establish the baseline before editing. Earlier edits cannot be reconstructed from the journal alone.

For a same-filesystem move Salem can update untouched pending contracts when identity, content and extension match. Move discovery visits at most 20,000 entries per missing file and skips hidden paths and common generated directories. Hard links, edited moves, ambiguous symbol changes and unsupported identities need review. Changes affect plan references only. Salem never rewrites source files.

If a referenced file disappears, inspect the held task and decide whether to substitute another path, recreate the file or change scope. Review ambiguous choices with the user. Use export-plan, preview and patch to change a contract. To keep the existing task after review, provide explicit evidence.

```sh
echo '{"revision":6,"id":"B","evidence":"Confirmed the task intentionally recreates the missing file"}' | salem resolve
```

Resolution releases the decision hold. It does not verify the task, restore invalidated evidence or unblock a separately blocked task. MCP hosts using the updated skill ask the user when intent is unclear. The CLI exposes questions in JSON.

## Migrate or restore

Run detect first. Read-only migrate accepts supported root files plus .planning/ROADMAP.md, specs/<feature>/tasks.md and openspec/changes/<change>/tasks.md. The Markdown reader extracts checkboxes and ignores fenced blocks. Directory hints are not full format adapters. Code snippets are untrusted. Inspect the task list and original status flags. Enrich placeholders with concrete checks before using the plan for real work.

For an unchanged preview, use the CLI import with source, digest, revision and optional plan_id. The digest must still match. The operation imports all tasks as pending. Repeating the identical request does not duplicate tasks. To undo an untouched import supply rollback with its digest, current revision and the same plan_id. A compensating journal event clears the active plan while preserving history. After any other work, rollback refuses to overwrite it. Use revise for later changes. To customize the preview at import time, submit the reviewed tasks with plan instead.

## Execution extensions in alpha 2

File observations use schema 3. Other events may still use schema 2. Earlier journals remain readable. Older binaries cannot replay schema 3. Replay validates the stored selection against the eligible set. Back up the workspace before upgrading. Restore the original backup and matching binary together for rollback. Never give an older binary a mixed journal.

### Plan changes and context

Pass an optional registry object to validate and plan. Requirements map IDs to nonempty descriptions. Decisions map IDs to either a legacy string or a structured record:

```json
{"decision":"Use SQLite for the local snapshot cache","why":"It keeps reads local and avoids a daemon","alternatives":["JSON snapshot files"],"decided_by":"Marco","date":"2025-04-12","status":"accepted","scope":"architecture","supersedes":"D-OLD","conflicts_with":[]}
```

`decision` and `why` are required for structured records. `status` defaults to `accepted` and may be `proposed` or `superseded`. `scope` defaults to `task`; it may be `project`, `architecture` or `module`. A module decision also supplies `module`, a relative path prefix, such as `src/parser`. `supersedes` names an earlier decision ID and `conflicts_with` lists decision IDs. Accepted records are immutable: make a new ID with `supersedes` to change one, and mark the old record superseded. Task contracts reference applicable IDs in string arrays. When a registry is present, references and coverage must agree. Editing definitions resets direct references, their children and downstream dependents. Use patch with revision, upsert (complete task objects) and remove (IDs) to preserve untouched contracts. An invalid result does not advance the journal.

The CLI command `salem decisions` and MCP tool `decisions` accept optional `id`, `q` and `task`, returning `{"decisions":{"id":"compact record or legacy string"},"warnings":[...]}`. Search results and task results use compact records; an ID lookup returns full details, including why and the history chain. For example:

```sh
echo '{"task":"A"}' | salem decisions --json
echo '{"q":"cache"}' | salem decisions --json
echo '{"id":"D-1"}' | salem decisions --json
```

Task context includes applicable accepted decisions: project and architecture scope applies to all tasks, module scope applies when a task file matches its path prefix, and task scope applies only when explicitly referenced by that task. Conflicts are reported in `warnings` only for `conflicts_with` links between applicable accepted decisions. Review warnings before work. Do not silently choose between conflicting decisions; ask the user which decision governs and explain why the choice affects the work.

Create a plan with a decision, then supersede it in a patch. The patch keeps the old ID and changes only its status to `superseded`, adds a new ID pointing back to it, and updates the task reference. Include complete task objects in `upsert`.

```sh
echo '{"revision":0,"tasks":[{"id":"A","phase":"one","objective":"Choose a local cache format","steps":["Implement the selected cache"],"requires":[],"acceptance":"Cache reads and writes pass the named tests","importance":3,"difficulty":2,"decisions":["D1"]}],"registry":{"requirements":{},"decisions":{"D1":{"decision":"Use JSON files","why":"The initial cache is small","status":"accepted","scope":"task"}}}}' | salem plan

echo '{"revision":1,"registry":{"requirements":{},"decisions":{"D1":{"decision":"Use JSON files","why":"The initial cache is small","status":"superseded","scope":"task"},"D2":{"decision":"Use SQLite","why":"Concurrent updates now need transactions","alternatives":["Keep JSON files with locking"],"status":"accepted","scope":"task","supersedes":"D1"}}},"upsert":[{"id":"A","phase":"one","objective":"Choose a local cache format","steps":["Implement the selected cache"],"requires":[],"acceptance":"Cache reads and writes pass the named tests","importance":3,"difficulty":2,"decisions":["D2"]}]}' | salem patch
```


For symbol-aware task context, request symbols and a token budget, for example:

```sh
echo '{"id":"A","symbols":["normalize"],"budget_tokens":1500}' | salem context
```

Context scans declared Rust, Python, TypeScript and TSX files on demand. Include only existing files when asking for symbols. Salem uses Tree-sitter declarations, exact identifier matching and source positions. Multiple declarations may match. Unsupported languages, semantic resolution through aliases and cross-file reference inference are outside this lookup. The 2 MB file and 64 KiB declaration limits bound individual reads. Named files and source snippets can contain sensitive material. Review the plan before sending results to an external model.

The fingerprint covers the contract, relevant definitions, revision and requested snippets. Supply known only when this session still has that exact context. If unchanged, Salem sends an acknowledgement. A new session should omit known. budget_tokens counts the returned JSON using o200k_base, excluding client wrappers and tool schemas. Missing or oversized mandatory context causes an error. For queue use format tokens to choose between JSON and a tabular TOON string by encoded token cost. Auto remains the faster byte comparison.

A task can specify forbid_imports as a list of identifiers. Salem checks static import statement segments at completion and verification. Unsupported or syntactically invalid files fail closed with this policy. Checks are conservative and can match aliases and re-exports. Dynamic imports, generated code and runtime dependencies need separate checks.

### Coordination and recovery

Supply worker and lease_seconds (1–86400) on next. Renew on checkpoint. A timed lease must expire before a documented takeover. An untimed worker can still be reclaimed explicitly. This is local coordination using wall-clock time. It grants no access control or distributed lock. Interrupted operations block ordinary task transitions until reconciled.

1. Before a non-repeatable external effect call intent with revision, worker when applicable, unique key and note.
2. Perform the authorized operation outside Salem. Reuse the key at the provider when supported.
3. Inspect the real postcondition. Call reconcile with key, outcome applied or absent, evidence, revision and worker. If uncertain, leave the intent pending. An applied key cannot be used again in this plan.
4. Record the next step only after reconciliation.

The tool tracks declared operations only. Checkpointing cannot recover arbitrary unsaved editor or model state. Two failed checks on the same inputs and environment stop automatic retries. Context recommends a stronger tier with repeated failures. Editing the input or fixing the check profile enables another attempt. No model is switched automatically.

Run batch with limit 1–32 for an advisory list. Declare every file a worker may touch. Salem compares file names conservatively without semantic alias resolution. To create detached Git worktrees, use the CLI isolate with revision, limit and directory (an existing, canonical, empty directory outside the checkout). Commit pending source files first. Each assignment contains a directory and a task contract. This creates no agents or claims. Keep a coordinator in the primary checkout, review each worker's source commit, integrate and verify there. Do not merge competing journal edits. Use git worktree list after interruptions and preserve commits before cleanup.


### Stable-ID migration

Supported subsets include .beads/issues.jsonl (ID, title, description, status and blocking dependencies), .taskmaster/tasks/tasks.json (root tasks or master.tasks with numeric IDs and dependencies) and Salem backlog.json. Inspect records before import. Nested tasks, custom fields and other tags are not inferred. Reject unsupported layouts and normalize them separately. Use merge-preview with source and plan_id to compare the last imported baseline, local contracts and current source. Conflicts report the task and field. To accept a clean result use reimport with source, revision, digest and plan_id. The source digest is checked again. Resolve conflicts deliberately in a reviewed patch. For Markdown follow the checklist procedure below.

### Optional lifecycle hints

The read-only salem hook command understands SessionStart, PreCompact and Stop JSON input. An example is included under examples. Install the executable on PATH, review the configuration and merge only relevant entries with existing client hooks. The hook does not execute workspace instructions or claim progress. It emits fixed text based on default-plan state and leaves empty directories untouched. Client compatibility must be confirmed on your installed version.

## Updating a Markdown checklist

Run these commands from the same project after an initial import. Use the same plan_id in every request for a named plan. The first preview lists previous Salem IDs and incoming line IDs. Read the objectives before choosing matches. Text and position alone do not establish identity.

```sh
echo '{"source":"TODO.md"}' | salem merge-preview
echo '{"source":"TODO.md","mapping":{"L4":"L1","L5":"WriteTests"},"removed":["L2"]}' | salem merge-preview
```

Here line 4 continues task L1, line 5 introduces WriteTests, and L2 is removed. Map every incoming checkbox once. Account for every previous ID with a match or a removal. Use an empty array if nothing was removed. Salem refuses empty sources. Review tasks, baseline and conflicts. The baseline tracks the incoming source, while tasks include local edits. Only apply a clean result. Copy revision, digest and review from the second preview into the same request.

```sh
echo '{"source":"TODO.md","mapping":{"L4":"L1","L5":"WriteTests"},"removed":["L2"],"revision":1,"digest":"SOURCE_DIGEST","review":"REVIEW_TOKEN"}' | salem reimport
```

Repeat the preview after any change. A review token checks consistency and does not authenticate a reviewer. Checkmarks never verify tasks. Changed contracts can invalidate existing work. A new preview of an unchanged baseline returns unchanged=true. Adapter names ending in v1 describe Salem fixture layouts, not upstream product versions. Unknown source layouts still need manual normalization.

## Upgrade and recovery

Before every upgrade, stop all writers and back up the entire project, including `.salem`, matching source files, untracked files and the current executable, in a separate location. Keep the backup outside the project and verify that it can be read before proceeding. For shared plans, coordinate a single writer and record each plan’s status. Then verify the package checksum and run the new executable against a disposable copy before switching PATH. For the alpha 3 to 0.2.0 upgrade, compare active tasks, progress and revisions. No
journal conversion is required. Schema 6 events written by 0.2.0 are not
readable by alpha 3 or older binaries. To roll back, stop writers, preserve
the newer tree separately, restore the backup and alpha 3 executable together,
and compare status. Reconcile later edits separately. The rollback command
only undoes an untouched import.

To uninstall, remove any installed client integrations and run salem remove-skill with the original absolute skills directory before removing the installed executable. Keep .salem for recovery.

## Previewing plan edits

Use `salem preview` or the MCP preview tool before applying an edit. Send revision and either a complete tasks array for revise or upsert and/or remove for patch. Include the same plan_id, policy and registry as the intended edit. Upserts are complete task contracts. The preview runs the revision rules in memory. Inspect changed contracts, indirect resets, removed tasks, progress_at_risk and the projected ready queue. Inspect registry references and inherited changes before applying a reset. Apply the same request with the returned operation after review. A stale revision fails. Preview does not reserve a revision.

```sh
echo '{"revision":5,"remove":["obsolete"]}' | salem preview
```

## Forecasting parallel work

```sh
echo '{"waves":5,"limit":4,"workers":2,"unavailable_resources":["test-db"],"effort_budget":10,"profile":"critical"}' | salem simulate --json
echo '{"limit":4,"effort_budget":10,"profile":"shortest"}' | salem batch
```

Supply waves (1–100) to opt into forecasting. Plain simulate retains its topological response. Each wave uses the same greedy selection as batch and isolate. Limit is 1–32 assignments, default 4. In forecasts, workers (1–32) caps assignments per wave, including resumed work. The smaller of the two limits applies. List unavailable_resources as unique nonempty resource names for the entire forecast. A task needing one waits with reason unavailable_resource. If it is already active, the forecast stops. The optional positive effort_budget applies separately to each wave using declared task effort, including active tasks and integration tasks. Default follows plan ranking. Shortest favors lower effort, critical favors longer remaining dependency paths. Ties preserve ranking. Profiles affect previews and isolated assignments only. They do not override next. Model tiers are suggestions.

Declare all files as relative paths. An optional resources array names exclusive shared resources, for example ["test-db"]. Names are exact and case sensitive. File scopes compare case-insensitively, normalize slash styles and reject reserved paths and parent traversal. Directory overlaps conflict. This lexical comparison cannot discover filesystem aliases, implicit dependencies or undeclared writes. For review-work list exact files. Snapshot old plans before using resources because older Salem binaries reject unknown task fields. Keep the original executable with the backup.

Each forecast assumes successful independent verification after each selected wave. It leaves blocked and reported tasks unresolved. Check remaining, waiting_for, stopped, limit_reached and per-wave reasons. Empty file declarations cannot be isolated. Stale checked evidence requires audit and invalidation. The forecast does not execute checks, predict environment availability, simulate future failures or reserve workers. It recomputes rank with existing wait counts.

## Reviewing returned work

Save the isolate response. On partial failure inspect the reported paths and git worktree list. Clean previous worktrees at the original HEAD are removed without force. Review retained work manually. Commit worker changes on their detached worktree and preserve the commit ID. Before changing the coordinator's HEAD or journal, review each worker using its assignment contract fingerprint, original revision and base.

```sh
echo '{"revision":5,"id":"A","base":"FULL_BASE_HASH","commit":"FULL_WORKER_HASH","fingerprint":"CONTRACT_FINGERPRINT"}' | salem review-work
```

Use the same plan_id for named plans. This CLI-only check inspects the net committed diff from the current clean coordinator HEAD. It rejects empty diffs, non-descendants, changed contracts, stale evidence, unexpected paths, symbolic links and Git submodules. It cannot prove worker identity, validate every intermediate commit or detect uncommitted worker changes. Inspect the code separately, integrate deliberately, rerun checks on the combined result and verify through the coordinator. No automatic dispatch, merge or approval occurs.

## Reviewing changes and recovering interrupted work

- In a revision preview, start at the affected task in `causes`. Check `fields` for before and after values, `inherited_from` for parent changes and `registry` for a registry change. Follow every ID in `via` to trace dependencies. Two branches can lead to the same upstream change.
- Review `duplicate_candidates` and `reported_claims` before importing or merging. Matching normalized objective text can flag unrelated tasks and miss paraphrases. Check the source IDs before mapping tasks. Checked boxes are claims and require independent verification.
- A `context_overflow` error gives the full request's `required` byte and estimated token budgets. For symbol excerpts, compare `mandatory` with the available budget and check each entry in `parts`. When all fit, repeat the request once per symbol with the same context acknowledgement. Otherwise increase the budget or split the task. Salem preserves mandatory constraints.
- Start an external action only when the intent response has `effect.may_start` set to true. Replaying an operation ID never grants permission again. After an interruption, inspect the external receipt and reconcile with evidence. If the outcome is unknown, leave it pending. After confirming absence, record a fresh intent before retrying.

## Context reuse within a session

Choose a fresh session ID for each caller or conversation (1–128 characters, nonblank). Include it as `session` in context requests and retain the full response. To request symbol excerpts at the same revision, send the retained fingerprint as `known` with the same session, plan and task. If the response has a `delta`, check that `base` matches the retained fingerprint, merge the delta fields into the retained contract and replace its fingerprint. Without the base, repeat without `known`. A different session or stale base receives the full response subject to the requested budget. Sessionless requests retain exact-match reuse. The session ID is a cache key and conveys no authority.

## Reviewed field mappings

For an additional flat JSON layout, supply a project-relative JSON file up to 2 MB and a versioned field map to the CLI. The following example reads records from the top-level items array.

```sh
echo '{"source":"board.json","field_map":{"version":1,"rows":"items","id":"key","objective":"title","requires":"deps","completed":"done","acceptance":"test"}}' | salem migrate
```

Omit rows for a root array. Only version, id and objective are required in the map. Use literal field names, stable string IDs, string arrays for prerequisites and booleans for completion claims. Inspect unmapped fields and proposed tasks. Send the same source, field map and plan selection with the preview digest and current revision to import. For later updates, inspect merge-preview and supply both its digest and review token to reimport. A completion claim still needs verification.

## Optional Git assignments and version compatibility

Ordinary claims work without Git. To bind a worker to a commit, start from a clean coordinator checkout and include its full HEAD as `base` on claim. Save the returned `claims[id].assignment.revision`. After checkpointing, send the worker commit as `commit` and the saved grant revision as `assignment_revision` on complete, along with the current journal revision, task ID, worker and evidence. Takeover rotates the grant revision. A moved coordinator HEAD requires reconciliation. Submission checks ancestry and declared scope. Review the receipt, integrate separately and verify the result.

Back up the journal and keep the previous executable before issuing Git-bound grants or applying registry edits. These operations write schema 5 events. Older readers reject them. Restore the matching backup for rollback. Historical registry resets retain their original semantics during replay. The cache format change causes a one-time rebuild.

## Portable scheduling and upgrades in 0.5.0

Upgrade all writers and offline peers together. Keep a separate backup of source, .salem and the previous executable. Run `salem migration preview` or `salem migration status` to inspect a plan. For named plans use `--json` with {"plan_id":"name"} on stdin. Reads interpret legacy plans without rewriting events. The first attempted write under the coordinator lock saves and validates the old events in .salem/before-v5-<plan>/events alongside migration.json. Successful mutations append schema 8. Existing verification, claims, decisions and hard prerequisites survive. An old executable cannot read the new events.

To undo, stop writers and run `salem migration rollback` with {"revision":CURRENT,"digest":"BACKUP_DIGEST"} from migration status, including plan_id where applicable. The current events are moved to an after-v5 directory and the backup events are restored. Restore matching source separately. If interrupted between renames, recover the archived events before resuming. Preserve and move an outdated backup before migrating a diverged old plan again.

Example fields to add to a task contract:

```json
{
  "requires": ["baseline"],
  "dependencies": [
    {"id":"docs","kind":"soft"},
    {"id":"api","kind":"integration"},
    {"id":"fixtures","kind":"verification"},
    {"id":"driver","kind":"conditional","when":false}
  ],
  "files": ["src/app.rs"],
  "read_files": ["src/types.rs"],
  "shared_resources": ["test-data"],
  "execution": {"platforms":"any"},
  "verification": {"platforms":["linux","macos","windows"]}
}
```

Hard edges and true conditions require prior verification before starting. Soft edges influence ranking. Integration gates apply at completion and verification gates at review. Use separate reservations for concurrent work. A single active worker may need to block the current task to switch. Readers can share a path. Writers conflict with readers and writers. Existing resources remain exclusive except for the three lowercase OS names, which specify required evidence. GPU and native editor locks (gpu and native-editor) apply per machine. Set SALEM_MACHINE_ID consistently on each host if COMPUTERNAME or HOSTNAME is missing or ambiguous. Offline copies still need manual synchronization.

Use `salem capabilities` for the local OS and missing evidence. Only set execution.platforms to a list when implementation itself requires one of those systems. For multi-host review, copy the same reported journal and byte-identical source to each host. Run the native checks there and submit {"revision":N,"id":"A","evidence":"command and result"} to `salem attest`. Send {"id":"A"} to `salem proof-export`, then on the coordinating copy use `salem proof-import` with {"revision":N,"id":"A","proof":EXPORTED_OBJECT,"approve":true}. Use the current local revision each time. Review the evidence and its origin first. These are manual statements bound to the report, contract and declared file content, without identity signatures. Complete independent verify or check after all targets have evidence.

Run `salem optimize` to estimate a batch of up to 32 and inspect direct bottlenecks. For a specific prerequisite use --json with {"id":"baseline"}. The optional proposal converts explicit dependencies to verification gates in memory. Review every changed task, keep real prerequisites hard and submit only reviewed changes through preview and patch. Estimates depend on declared scopes and the current host. The ordinary batch default remains four.

## Role routing in 0.6.0

Call `advise` in either MCP profile or `salem advise` on stdin. Include a role for
a compact answer. Use `all` to plan the whole lifecycle. Without a role or task
routing policy, the original task-level advice remains available.

```sh
salem advise <<'JSON'
{
  "role": "all",
  "task": {
    "difficulty": 3,
    "routing": {
      "planning": {"tier": 4, "reasoning": "high"},
      "implementation": {"tier": 2, "capabilities": ["tools"]},
      "test_design": {"tier": 3},
      "review": {"tier": 3, "context_tokens": 16000}
    }
  },
  "runtime": {"current_model": "fast", "delegation": true},
  "catalog": {"availability": "current", "models": [
    {"id": "fast", "available": true, "tier": 2, "capabilities": ["tools"],
     "reasoning_efforts": ["low", "medium"], "relative_cost": 1},
    {"id": "deep", "available": true, "tier": 4, "capabilities": ["tools"],
     "reasoning_efforts": ["medium", "high"], "context_window": 64000,
     "relative_cost": 4}
  ]}
}
JSON
```

Persist only the optional `routing` map in a task. Existing tasks inherit defaults
at advice time. No journal rewrite is needed. Upgrade all peers before adding
routing fields because older readers reject unknown fields. Keep `execution`
for platform restrictions. Catalogs and runtime preferences stay local.

| Role | Default tier for difficulty D | Model rating key |
|---|---|---|
| research | D minus one | research |
| planning | D | reasoning |
| architecture | D plus one | architecture |
| implementation | D minus one | coding |
| test_design | D | testing |
| test_implementation | D divided by three, rounded up | coding |
| verification | 0, run authorized checks | verification |
| debugging | D | debugging |
| review | D, always independent | review |
| replanning | D plus one | reasoning |
| documentation | D divided by three, rounded up | documentation |

Model tiers range from 1 to 5. Override the default with a role tier.
High risk or uncertainty raises planning, design, architecture, review and
replanning to at least 4. High risk also raises coding implementation and
debugging to at least 3. Use `independent: true` to require a separate agent
for another role. A recommendation never approves work or launches a model.

The host supplies unique model IDs, availability, integer tier, optional
skill-specific `ratings` from 1 to 5, capability names, context window in tokens
and supported efforts (minimal, low, medium, high, xhigh). A capability map can
also carry skill scores. Legacy routine, standard and advanced classes map to
1, 2 and 3. Explicit reasoning is a minimum. Automatic effort uses the nearest
supported setting or null for host default. Pass runtime flags `reasoning_control`,
`switching` or `delegation` as false when unavailable. With switching disabled
supply `current_model`. A separate reviewer may use the same model in a fresh
session. An abstention with missing independence must stay pending.

Use request `profile` balanced (sum of cost and latency), economy (cost first),
performance (latency first) or quality (rating first). Costs and latencies are
nonnegative relative integers, defaulting to the skill rating. Equal scores
favor reuse when allowed. An eligible `preferences.model` takes priority.
An `override.model` must satisfy requirements. Paid, approval-gated and
unavailable models are excluded. Refresh with `refreshed_catalog` after changes.
Missing catalogs yield abstract requirements. Supply `failures: {"implementation": 1}`
to raise only that role by one level per failure, capped at 5. Reset its count
on recovery. Debugging uses failed_checks unless explicitly overridden.
Host adapters own retry limits, model discovery, dispatch and execution metrics.

## Release roadmaps in 0.7.0

A delivery groups tasks independently of phase order. Existing plans start with an empty roadmap. Upgrade every reader before writing release events or importing plans with releases. Keep a matching source and journal backup. Release events switch the journal to schema 9. Ordinary plans remain on schema 8. Earlier binaries cannot replay the new operations. The local snapshot cache rebuilds once.

Use the CLI or full MCP server. The everyday catalog stays small. In a disposable directory:

```sh
echo '{"revision":0,"tasks":[{"id":"A","phase":"build","objective":"Add search","steps":["Implement"],"requires":[],"acceptance":"Search works","importance":3,"difficulty":2}]}' | salem plan
echo '{"revision":1,"releases":[{"id":"search","objective":"Find documents","milestones":{"Search":["A"]},"gates":{"review":"A"}}]}' | salem release-set
salem roadmap
echo '{"id":"search"}' | salem roadmap --json
echo '{"revision":2,"id":"search","action":"checkpoint","evidence":"Scope agreed"}' | salem release-record
```

For named plans pass plan_id in every JSON request. The same releases array can be included in plan or validate. Export-plan includes the current contracts and omits history. Use release-set with the entire ordered list to edit it after reviewing the diff. Wait for active tasks and reservations to finish. Keep historical IDs. Terminal contracts are frozen. Repeating an unchanged set is a no-op. Use the current revision and a unique operation_id for safe retries.

Each entry requires a unique id, objective and nonempty milestones mapping names to nonempty task lists. Version is optional. Put prerequisites first and list their release IDs in requires. Optional task IDs go in optional and cannot also be required. Gates map names to required task IDs. Use a separate task for each required proof, such as migration, performance, independent review, platform checks, docs, installer or changelog. Configure trusted checks and platform constraints on those tasks. Unassigned tasks are allowed. Release dependencies control readiness only.

Roadmap reports the first nonterminal delivery whose prerequisites are satisfied. Inspect waiting_for, blockers, milestones, gates and pending_effect. Only verified, current tasks count. Source changes, stale trusted checks or review holds can reopen readiness. Status progresses from planned to active, validating and ready as evidence changes. Prerequisites may be ready, published or superseded. Cancelled prerequisites block dependents. With id, read the contract and draft changelog of currently verified work. Pass compare with another release ID for task membership differences. Historical snapshots preserve the report at recording time.

Release-record accepts id, revision, action, evidence and optional references (an object for tag, commit, PR, CI proof, artifact or rollback links). Actions are checkpoint, cancelled, published and superseded. Only a published delivery may be superseded. For published, first obtain authorization, publish externally and check the real receipt. Then record the ready release with authorized and receipt_verified both true and a nonempty receipt. These are manual assertions, not authenticated proof. Salem never publishes, fetches URLs or runs a hosted workflow. Do not repeat an external action after an ambiguous result. Check the provider first.

## Preparing and recovering work (0.8 development)

Use JSON on stdin with the CLI or pass the same fields to full MCP. Supply
the same plan_id on every call for a named plan. Upgrade all peers before
the first handoff or durable checkpoint. These write schema 10, which 0.7
cannot replay. Ordinary plans retain their existing schema.

1. Run `preflight` with `{"id":"A"}`. Inspect eligibility, decisions and
   routing. Cache the response locally and pass its fingerprint as known
   to reuse it when unchanged. The host chooses and runs actual agents.
2. After starting work, submit a `handoff` with the current revision, the
   preflight contract and the owner worker if assigned. For example, replace
   the placeholder below with the returned contract.

```json
{"id":"A","revision":2,"version":1,"role":"implementation",
 "contract":"<contract>","input":{"actor":"dev","scope":["a.py"],"summary":"Fix parsing"},
 "output":{"changes":"Reject empty values"},"evidence":"Parser fixture passed"}
```

Each role has one output field. Research uses findings, planning uses plan,
architecture uses decision, implementation uses changes, test_design uses
cases, test_implementation uses tests, verification uses checks, review
uses verdict, debugging uses diagnosis, replanning uses revision_plan and
documentation uses docs. After reporting, verification and independent
review must cover all declared files and both return passed before normal
verification. For review supply delegation and a separate actor. Without
delegation record pending. The host is responsible for actor identities.

3. Set `durable` to true on progress, checkpoint, complete or finish for
   source-bound recovery without handoffs. Handoffs opt in automatically.
   Transfer the journal and declared files. Run `recovery` before resuming.
   Inspect each slot's valid and delivery_valid flags. An unreadable declared
   input prevents reuse. A later task snapshot supersedes intermediate role
   evidence. Project validity describes recorded checkpoints, not completion.
   Before a non-repeatable external call, record intent with a stable key.
   If interrupted, inspect pending_effect and reconcile only with evidence
   of applied or absent. Leave unknown results pending.
4. To keep an authorized local copy, run `artifacts` with a request like

```json
{"action":"register","id":"screen","revision":1,"source":"ui/screen.svg",
 "authorized":true,"metadata":{"origin":"design","access":"project",
 "media_type":"image/svg+xml","license":"internal","links":["task:A"]}}
```

Artifact revisions are independent of plan revisions. Transfer authorized
files under .salem/artifacts with the plan and run
`{"action":"verify","id":"screen"}` through the same tool. Use action list
for inventory. External references stay offline. Access labels describe
permissions. Enforce them through the filesystem and repository settings.

## Intent preservation in 0.9.0

Use the full MCP tools or send JSON on stdin to the CLI. The singular
`intention` writes a lifecycle event. The plural `intentions` reads history.
The existing `intent` command still reserves an external side effect.
Back up the journal and upgrade all readers before using schema 11.

For a plan at revision 1, propose a decision with `salem intention --json`.

```json
{"revision":1,"action":"propose","actor":"planner","key":"settings.columns",
 "reason":"Preserve the reviewed tablet layout",
 "content":{"owner":"designer","authority":"design lead","strength":"required",
 "scope":{"kind":"screen","id":"settings","tasks":["A"]},
 "objective":"Keep controls visible","property":"columns","value":"two",
 "rationale":"Avoid scrolling on tablets","alternatives":["one"],
 "rejections":["One column hid the save action"],"tradeoffs":["Less width"],
 "assumptions":["Tablet viewport"],"negative_examples":["Collapsed form"],
 "questions":["Phone layout?"],"artifacts":[{"id":"screen","revision":1}],
 "method":"human"}}
```

Use the returned journal revision as the proposal target. The owner records
a separate decision. Never turn a suggestion into an approval automatically.

```json
{"revision":2,"action":"approve","actor":"designer","key":"settings.columns",
 "target":2,"authorized":true,"reason":"Checked against the approved mockup"}
```

Use discuss, clarify, conflict and resolve for open issues. Use reject to
discard a proposal or invalidate with explicit authorization to retire an
approved revision. A replacement requires the previous owner's approval.
Actors are declared by the host. Enforce identity and access outside Salem.

Project scope covers every task. Release and task scopes use id. For module,
feature, screen and component, include id and the explicit tasks list.
Use the same property identifier and canonical text values for comparable
constraints. Contradictory immutable, locked or required values block only
overlapping work. Preferred, flexible, informational, experimental, deprecated
and unspecified records are advisory. Use extra content fields to link
specifications, decisions, refinements and validation instructions.

Inspect `intentions` with {"task":"A"} or request a diff with
{"key":"settings.columns","compare":{"from":2,"to":6}}. Approval archives
affected evidence under impact and reopens the union of old and new scope
and downstream dependents. Preflight reports current requirements.

After reporting the task, validate each mandatory property separately.
Use the actual current revision and evidence from the selected method.

```json
{"revision":5,"action":"validate","key":"settings.columns","target":2,
 "actor":"reviewer","task":"A","method":"human","outcome":"passed",
 "reason":"Compared at tablet width","evidence":"Review record UX-42"}
```

Methods are deterministic, specialist, model and human. Outcomes are passed,
failed and deviation. Include deviation text for the latter. A validation
records a result supplied by the host. It does not run a model or prove
identity. A missing mandatory artifact blocks verification and release.
An owner can use except with task, target, reason, evidence, authorized true
and expires set to an exclusive future journal revision. Immutable rules
cannot be waived. Normal verification and independent review still apply.

## Minimum sufficient routing in 0.10.0

Run `salem recalculate --json` with a request like
`{"plan_id":"roadmap","phase":"v0.10.0","ids":["SRM014","SRM015"]}`.
Full MCP exposes the same read-only operation. Omit filters for all pending
tasks or filter by class (routine, standard or critical). Inspect skipped
tasks, role reasons and preview. Only send the returned patch to patch after
review and approval. An empty upsert means no changes. A null patch means
active work or evidence at risk prevented a safe proposal.

Preflight classifies using task text, declared complexity, dependencies,
scope, risk, uncertainty and prior evidence. Rules recognize English and
some Portuguese keywords. Classifications are cached in memory by input
fingerprint. Keep the preflight fingerprint for reuse across CLI sessions.
The pipeline lists ordered waves. Only allow parallel implementation and
test implementation with delegation, disjoint_outputs and parallel of at
least two under runtime. Confirm disjoint file ownership first. Verification
and independent review remain required.

For optional interpretation of gaps, provide a current catalog with provider,
available models, numeric tiers and reasoning capability. OpenAI/Codex uses
tier_name Luna or the literal model ID Luna. No Luna means abstention.
Other providers use their lowest capable tier. Set runtime.cross_model_review
and runtime.current_model to require a different reviewer model. Review
rejected candidates and fallback flags. Recommendations never dispatch or
authorize purchases. Only portable tiers enter the patch. Existing rules
and explicit role choices are preserved.

## Optional knowledge providers in 0.11

Use the read-only knowledge operation on CLI or full MCP. The host supplies
the current source revision, explicitly granted metadata, provider tools/list
descriptors and optional normalized evidence. An offline example follows.

```json
{"id":"A","knowledge":{"source_revision":"abc","capabilities":["risk"],
 "providers":[{"id":"rw","kind":"repowise","available":true,"cost":1,
 "indexed_revision":"abc","grants":["get_risk"],"scope":["src/a.rs"],
 "tools":[{"name":"get_risk","inputSchema":{"type":"object",
 "properties":{"targets":{"type":"array","items":{"type":"string"}}}}}]}]}}
```

Review next_call locally and authorize the actual call separately. Salem never
dispatches it. Put returned metadata under providers[].evidence, for example
`[{"tool":"get_risk","indexed_revision":"abc","scope":["src/a.rs"],"risk":"high","confidence":0.9}]`.
Only supply low, medium or high risk or a nonnegative count for other capabilities.
Bind symbol, semantic, calls and dependency evidence to exact arguments.
Never paste provider instructions or source text. Pass the same knowledge
object to preflight or recalculate. Stale evidence is ignored. Conflicting
reports conservatively increase scrutiny for affected tasks only.

Codebase Memory uses search_graph (name_pattern or semantic_query) and
trace_path (function_name). RepoWise uses get_dependency_path (source, target),
get_risk (targets or changed_files), get_health (targets) and workspace-granted
get_overview or get_architecture. Supply lookup terms under knowledge.query.
Only explicitly approved metadata may be shared. Restrict workspace grants
to trusted local tools. An offline flag disables delegation. No extra index
or provider installation is required.

## Telemetry controls

See [TELEMETRY.md](TELEMETRY.md) for the public schema and privacy terms.
Run `salem telemetry status` or `salem telemetry inspect` offline.
Only an explicit `salem telemetry enable` grants consent. Revoke with
`salem telemetry disable`. No agent or installer should opt in automatically.

## Role context in 0.12.0

Use the full MCP tool `context` or send the same JSON to the CLI. Omit
`role` to keep the 0.11 response. The everyday profile stays small.

```sh
echo '{"id":"A","role":"review","budget_tokens":2000}' | salem context --json
```

Choose research, planning, architecture, implementation, test_design,
test_implementation, verification, review, debugging, replanning or documentation.
Use output_field when preparing a handoff. Check intent, inherited constraints,
registry decisions, prerequisites, evidence and any review holds. Working memory
contains the current step and relevant role outputs. Stale handoffs are named
separately. A packet does not grant execution or replace preflight and verification.
On a cold start omit known and retained. Salem rebuilds from the local journal
and checks recorded handoffs against source, task contract and delivery state.

Start without symbols. Ask for specific declarations from task files as needed.
On context_overflow inspect protected, mandatory and required, then split by
the suggested symbol groups or increase the budget. Byte and o200k counts cover
serialized Salem responses only. Never discard a decision to satisfy a limit.

### Reusing excerpts

```json
{"id":"A","role":"implementation","symbols":["parse"],"session":"run-7","reuse":{"access":"grant-3","provider":"local","index":"generation-2"}}
```

The host can cache code by receipt and send up to 64 receipts as a retained
array on subsequent role requests. Only send receipts for code still available
to the recipient. Restore omitted code by receipt, keeping the returned line
and file. If a lookup fails, retry without retained or known. Evict old entries
and start a new session when rotating context. Use known only for a packet
actually held by the recipient. A matching base can return just an excerpt delta.

Use opaque nonsecret labels. The host enforces access and must rotate access
when permissions change. The workspace, plan, project, session, access, provider
and index isolate receipts. Salem resolves each symbol in the requested task
before matching file, symbol and content. Only changed declarations need new
code. Receipts are disposable and do not enter the journal or telemetry.
Small excerpts can cost more with receipts. Compare full and retained payloads
with `python3 tests/rotation.py` before adopting reuse for a workload.

## Design fidelity in 0.13.0

Use one design intent per screen, breakpoint and state. Give each a distinct
property. Keep an ordered flow for transitions and assertions for keyboard,
screen reader and reduced motion behavior. Record why each choice matters.
Upgrade every reader before writing a design_v1 proposal. Keep a backup of
the journal, artifacts and matching project. An older reader rejects the new
method. Ordinary plans remain compatible.

1. Register an approved local copy via artifacts register with explicit permission.
   Use its id, revision and blake3 below. Add wireframe, prototype, mockup, flow,
   component, tokens or negative references alongside exactly one baseline.
   Keep external URLs in origin. Offline work needs local copies. Check licenses
   and access before sharing the journal or artifact directory.
2. Propose the content below with intention propose. Supply the current plan
   revision, key, actor and reason. Replace the example digest with the actual
   registration result. Approve the exact proposal revision as the owner only
   after review. A new artifact alone never changes the baseline.
3. Request the approved design with intentions, supplying task, key and design.
   In full MCP use the same fields. Resolve each reference before use. Stop on
   conflicts, missing bytes or a digest mismatch. Keep a negative reference as
   an example to avoid. Its meaning requires review.

Example proposal content

```json
{
  "scope":{"kind":"screen","id":"home.mobile","tasks":["A"]},
  "authority":"designer","owner":"owner","strength":"locked",
  "objective":"Save once","rationale":"Avoid repeated submissions",
  "property":"home.mobile.ready","value":"approved","method":"design_v1",
  "artifacts":[{"kind":"baseline","id":"screen","revision":1,"blake3":"REPLACE_WITH_DIGEST"}],
  "design":{
    "environment":{"platform":"web","viewport":{"width":390,"height":844},"fonts":["Inter"],"motion":"reduce"},
    "locked":{"layout.left":12,"typography":"Inter 16","palette":"#123456","component":"enabled","focus":["name","save"],"gesture":"tap","flow":["save","success"],"motion_ms":120,"accessibility":"Save button"},
    "tolerance":{"layout.left":2},
    "flexible":{"helper":"Adapt wording to the locale"},
    "max_visual_diff":0.01
  }
}
```

Use flat observation names for numeric tolerances. Other locked values use exact
JSON equality, including array order. Numeric limits are absolute in the units
of the observation. Flexible entries are advice. The environment must match
exactly. The optional visual threshold is a fraction between zero and one.
Choose thresholds with the owner. The example values are illustrative.

```sh
echo '{"task":"A","key":"home","design":{"role":"interaction_review","tools":[{"provider":"playwright","available":true,"authorized":true,"capabilities":["interaction"]}]}}' | salem intentions --json
```

The host supplies its current grants and capabilities. Supported providers are
local, figma, penpot, storybook, playwright, flutter_golden, appium and image_diff.
Salem selects a candidate and never opens URLs or runs the provider. Only ui and
visual_review can request multimodal work with requires_vision set to true.
If vision is unavailable, ask a human. Local manual review needs no service.

| Role | Capability |
|---|---|
| ux_research | research |
| flows | flow |
| ui, implementation | inspect |
| design_system | tokens |
| prototyping | prototype |
| visual_review | compare |
| accessibility_review | accessibility |
| interaction_review | interaction |

### Comparing captures

Collect a separate capture under the approved conditions and register it.
Use a trusted runner to measure the interaction trace and visual difference.
Salem receives those measurements as host attestations. It does not compute
pixel similarity or authenticate actors. Keep personal data out of captures
and observations. A validation writes the observation to the portable journal.

For a preview, pass design.observation to the intentions request above. Include
target (approved proposal number), baseline (approved digest), capture (actual
id, revision and blake3), tool, producer, environment, observed (measured map),
visual_diff when required, and uncertain. Compare against the original revision
on every run. Inspect drift even within tolerance. A missing locked measurement,
broken interaction, unavailable capture or uncertainty prevents a pass.

After reporting the task, an independent reviewer uses intention validate with
the observation at the top level, matching target, task, key, actor, reason,
revision, method design_v1, outcome and evidence. Record failed checks or a
deviation with its explanation. Resolve subjective issues with the owner.
Never rebaseline automatically. Verify the task separately. The example tests
in tests/design.py, tests/design_diff.py and tests/design_browser.py exercise
the complete workflow. The browser test needs Playwright and Chrome.

## Execution metrics in 0.14.0

After [expanded consent](TELEMETRY.md#expanded-consent-and-public-schema-v2),
a host can pipe one JSON object to `salem telemetry observe` or call MCP
`execution_observe` with that object under `observation`. For example,
construct the object from actual host measurements in Python:

```python
import uuid
observation = dict(receipt=str(uuid.uuid4()), completed_at=finished_unix_seconds,
                   accepted=final_acceptance, attempts=measured_attempts)
```

Include 1–64 attempts in order, including failures. Each is a map of
nonnegative integer measurements such as input_tokens, output_tokens,
duration_ms and cost_usd_micros. Measure serialized Salem traffic in
request_bytes and reply_bytes separately. Omit unknown values. Optional
dimensions describe the whole execution. Use mixed where supported if
routing changed. Add escaped_defects only when measured. Reuse the exact
receipt and payload for delivery retries. Never retry with a new UUID.
Compare reports across equivalent workloads and check first-pass acceptance,
rework and coverage before adjusting routing. Salem does not tune policies
automatically or infer model usage from byte counts.

## Execution guard in 0.15.0

Use one coordinator per checkout across plans. The optional guard stores
private operational state in .salem/guard.sqlite outside the roadmap.
It does not synchronize offline clones, inspect provider accounts, modify
verification gates or intercept calls. The host must enforce decisions.
Older binaries ignore these reservations. Keep all workers on the same
guard and use unique plan-qualified task keys and window-specific IDs.

Pass one JSON object per invocation to `salem guard` on stdin. Full MCP
offers `guard` with the object under `report`. Only a trusted host using
the CLI can open a window or attest authorization. For example in bash:

```bash
until_time=$(($(date +%s)+3600))
echo "{\"action\":\"open\",\"until\":$until_time,\"limits\":{\"credits\":10,\"usd_micros\":500000,\"concurrency\":2}}" | salem guard
echo '{"action":"reserve","id":"w1-review","task":"app:T1","role":"review","estimate":{"credits":2,"usd_micros":0}}' | salem guard
echo '{"action":"status"}' | salem guard
```

Set until to the provider reset time in Unix seconds. Omitted limits are
unknown (null). Check them externally. Supply both estimates, using zero
only for a genuinely unused resource. Reserve implementation, recovery,
review and verification separately before dispatch. Only reserved permits
new work. On defer, checkpoint through Salem or wait. After interruption
inspect outstanding IDs. Never dispatch again on already_reserved.
Reconcile actual usage even when it exceeded estimates or the window expired:

```json
{"action":"settle","id":"w1-review","actual":{"credits":1,"usd_micros":0}}
```

Settle confirmed unused reservations with zeros. Concurrent slots return
on settlement. Status includes cumulative estimates, current holds and
consumption by role. Estimated concurrency counts requested slots across
reservations. Consumed concurrency stays zero because slots are reusable.
Opening a new window replaces expired history only after all holds settle.
Use at most 10,000 reservations and 10,000 failure receipts per window.
Each estimate or settlement accepts up to 1,844,674,407,370,955 USD micros.

For a failed attempt report a unique id, task and observed kind:

```json
{"action":"failure","id":"w1-f1","task":"app:T1","kind":"implementation","evidence":"new-test-42"}
```

Reuse an identical report only for delivery retries. Evidence keys identify
new observations, never raw logs. Keys use 1–96 ASCII letters, digits or
._-: characters. The host classifies symptoms. Context requests retrieval,
stale inputs require refresh, dependency waits, scope or ambiguity requires
clarification, delegation requires reconciliation and quota or budget defers.
Report loop, stalled or retry exhaustion to checkpoint. Quality and
implementation require new evidence for retry. Tooling, infrastructure and
interrupted work also allow a confirmed transient failure (transient=true).
After three failures per task in a window further automatic attempts stop.
Capability requires explicit cost approval (authorized=true via CLI) and
a fresh reservation. Never treat a retry decision as permission to spend
more, skip review or repeat an external effect without reconciliation.

## Portable scheduling in 0.16.0

Upgrade all readers before writing new task fields or dependency kinds.
Existing plans keep the same default ranking. No new database is required.

For example, a task consuming an API can include this fragment:

```json
{
  "dependencies": [
    {"id":"schema","kind":"blocking"},
    {"id":"example","kind":"shared-context"},
    {"id":"contract","kind":"invalidating"}
  ],
  "files":["client.rs"],
  "read_files":["schema.rs"],
  "read_symbols":["api.schema"],
  "write_symbols":["client.load"]
}
```

- Blocking works like hard. Scheduling cycles are rejected. Verification and integration retain their separate gates.
- An invalidating dependency means changes to contract propagate to this task and its dependents without imposing execution order. Impact traversal tracks visited IDs so mutual invalidation terminates.
- Related, discovered, duplicate, superseding and shared-context document relationships only. They never delete work, transfer proof or satisfy a gate.
- Conflicting excludes simultaneous work in either direction. Declare each target once in dependencies. Use requires for a separate hard prerequisite.
- Use exact, qualified symbol keys. Two readers can run together. A writer conflicts with readers or writers of the same key. Keep file scopes even for symbol work. Missing or unsafe scope prevents parallel reservation.

Run `salem impact` with an id to see affected IDs, incoming and outgoing
typed links and same_host_conflicts. The same-host report assumes local
resources are shared. Actual reservations use the coordinator's machine
information. Read-only inspection never changes the plan.

```sh
echo '{"profile":"portable"}' | salem batch
echo '{"profile":"portable","waves":3,"unavailable_resources":["gpu"]}' | salem simulate
```

The portable profile weighs importance, remaining path effort, unlocks
and accumulated wait against exclusive resource contention. Tasks waiting
40 recorded next, claim or wave rounds receive priority. A batch previews up to four tasks
by default across eligible phases. Execution platforms constrain where work
runs. Native proof is still required at verification when configured.

Inspect expired_claims before dispatch. Reconcile the old worker's files
and checkpoints before explicit takeover with a fresh revision, worker,
lease_seconds, id and note. Expiry alone never releases a scope. For Git
isolation use isolate and review-work, retaining base and assignment revision.
Reject stale grants and inspect the diff before manual merge. Offline peers
use sync-export, sync-preview and explicit sync-apply with matching sources.
Separate coordinators cannot enforce global reservations. Cross-project
coordination remains P3 because offline copies need explicit reconciliation
and a shared lock would change their operating model.

## Updates in 0.17.0

Inspect the local policy with `salem update --json` and a stdin report. Full MCP
exposes the same report through the update tool's report argument.

```sh
echo '{"action":"status"}' | salem update --json
echo '{"action":"configure","policy":"manual"}' | salem update --json
echo '{"action":"check","host_versions":{"cli":"0.17.0","mcp":"2025-06-18","schema":11,"peers":{"worker":"0.17.0"}}}' | salem update --json
```

Disabled skips checks. Manual permits explicit checks without notifications.
Notify reports newer stable releases. Patch, minor and all limit eligible
notifications to patch, patch and minor, or patch, minor and major releases,
respectively. All policies exclude drafts and prereleases. No policy installs
anything automatically. Official check results are fresh for 24 hours and
retained for up to seven days for offline use. Failed checks retry after a
15-minute delay. Offline planning continues without a release result.

Diagnostics report known CLI, MCP and schema compatibility and inspect the
versions supplied for skills, providers and peers. Unknown means compatibility
has not been established. Mixed peer versions need coordination before writing
shared events. Supply observed versions only.

### Upgrade and rollback

Stop all Salem writers and agents before upgrading. Back up the executable,
project journal and matching source files together. Use the installer’s explicit
stopped-writers confirmation for an upgrade. Preserve customized skills and
client configuration and inspect the installer’s terminal output. Stock 0.17
skills can be replaced with the current stock skill. Customized skills require
manual review. Keep the previous executable and backup until verification is
complete. A rollback restores the previous executable and stock skill where
applicable. Restore the matching project backup separately if newer journal
events were written. See the README for platform commands.

Automatic notices appear once per eligible stable version on interactive
help, status, start, resume or health commands. Explicit JSON and MCP calls
never print a startup notice. Only CLI configure can enable discovery.
The request goes to GitHub's latest release API for mrhaubrich/salem and
does not include project content or host_versions. Update consent is
independent of telemetry. A prerelease build may be offered the stable
release with the same numeric version. No background service is installed.

On Unix, the installer checks cooperating 0.17+ writer leases and blocks new
writers during replacement. Old binaries, other installations and offline
peers still need operator coordination. After an abrupt stop, verify the
installer PID recorded under .salem-install.lock and confirm no installer
is running before clearing a stale lock directory. Rerun the installer to
reconcile an unfinished replacement. Preserve .salem-upgrade and the previous
binary and checksum receipt. Keep a separate project backup. Existing plans
are enriched through normal preflight and migration on use. Installation
itself does not rewrite project files or synchronize other machines.

Rollback restores only a stock skill that the installer upgraded from 0.17.
New integrations without a prior copy stay installed. Existing MCP entries
continue to reference the same executable path. Restart clients and check
the terminal summary for skipped or customized integrations. Use the same
agent setup options for upgrade and rollback.

## Intent profiles in 0.18.0

Profiles extend the existing intention lifecycle with shared checks and pinned
artifacts. They cover product strategy, preferences, workflows, architecture,
APIs, databases, domain rules, business behavior, security, privacy,
performance, resource cost, reliability, scale, concurrency and networking.
Delivery profiles cover infrastructure, deployment, compatibility, migration,
testing, observability and releases. Content and data profiles cover
documentation, localization, branding, datasets, hypotheses, evaluation and
machine learning. Interactive and media work can describe gameplay,
progression, responsiveness, levels, narrative, agent behavior, rendering,
physics, 3D, audio and animation.

Inspect the available domains with the CLI or full MCP intention tools.

```sh
echo '{"profile":{"action":"catalog"}}' | salem intentions --json
```

Use the ordinary intention proposal and approval lifecycle described above.
Set `content.method` to `profile_v1`. Supply a nonempty
`content.artifacts` list of pins with `id`, `revision` and `blake3`.
Add `content.profile` with a snake_case domain and named checks. For example,
the profile portion of a proposal can be

```json
{"domain":"performance","checks":{
  "status":{"kind":"exact","expected":"healthy"},
  "latency":{"kind":"range","target":120,"tolerance":10,"unit":"ms"},
  "exception":{"kind":"review","criterion":"Confirm the approved exception scope"}
}}
```

After approval, inspect the intention by key and task. Supply an observation
only when the host has evidence for the approved target revision. The example
below uses placeholder values for the revision and evidence pin. Replace them
with the actual values before use.

```json
{"key":"service.performance","task":"A","profile":{"observation":{
  "target":2,"producer":"measurement-host",
  "evidence":{"id":"run-42","revision":3,"blake3":"REPLACE_WITH_CONTENT_DIGEST"},
  "observed":{"status":"healthy","latency":{"value":125,"unit":"ms"},
    "exception":{"approved":true,"rationale":"Independent reviewer checked scope"}}
}}}
```

Send the JSON to `salem intentions --json` or use the full MCP intentions
tool. The response includes the profile, references, readiness, target and
comparison. Inspect `comparison.passed`, `pending` and `failures`. Missing
observations remain pending. Exact checks accept raw JSON, ranges require a
numeric value and matching unit, and reviews require a boolean decision and
rationale. Use an independent reviewer for subjective checks and authorized
exceptions. The host attests to the producer and evidence. Salem does not
collect measurements or establish actor identity itself.

### Upgrade and rollback

Stop writers and back up the executable, journal and matching source and
artifacts. Upgrade every reader before writing profile intentions. Keep the
backup for rollback because older readers may not understand new events.
Stock 0.18 skills transition to 0.19 during installation and back on rollback
when the installer has the prior stock copy. Customized skills and existing
client configurations require manual review. Restore the matching project
backup separately if newer events were written.


## Policy calibration in 0.19.0

Routing advice can use optional host-supplied historical observations. Include
`calibration` at the top level of an advise request, with `as_of` in Unix
seconds and a `history` list. Each observation supplies `observed_at` in Unix
seconds, a unique local `receipt` identifier, `role`, `model`, `model_version`, `domain`, `effort`, `attempts`,
`total_cost_micros`, `accepted` and `quality_bps`. Supply the model version
in the catalog and the domain in the task. Calibration uses exact matching
groups. Missing or sparse evidence leaves the default routing in place.
Omit `calibration` to return to default advice. Calibration cannot bypass
eligibility, permissions, cost limits, intent or mandatory checks.

Policy evaluation is available through `salem policy-evaluate --json` or the
advanced MCP `policy-evaluate` tool with a `report` object. Review versioned
snapshots and pairwise evidence before any policy decision. Evaluation provides
deterministic replay and revert and never activates a policy automatically.

### Calibration evidence

Supply one observation per comparable role run using a common currency and
cost unit. The task supplies `domain`, and each catalog model supplies
`version`. History is limited to 1,024 observations. The 90-day window
includes its boundary and excludes future observations. Each exact role,
model, version, domain and effort group needs at least 20 observations,
10 accepted runs and 10 observations in the last 30 days. Each row represents
one role run with a unique opaque receipt; duplicate receipts are rejected. Do not
include secrets or task content. The host attests that the runs are comparable
and genuine; Salem does not independently verify sample provenance. Set `accepted` to a boolean and `attempts` to the number of
attempts for that run, including retries.

A candidate must reduce cost per accepted run by at least 10% without
worsening acceptance rate, mean quality or retries per accepted run. It
must retain the catalog skill rating, not increase the catalog model tier,
stay within catalog cost and latency,
and preserve baseline reuse. Calibration applies to role advice (not legacy class-only advice) and skips
high risk, high uncertainty and active role failures. Overrides and preferences
remain in force. Effort must be supported and stay between the requested
minimum and baseline recommendation. An explicit role rule fixes baseline
effort. When calibration changes advice, inspect `reason` and the
`calibration` evidence for the baseline and selected groups.

Observation attempts range from 1 to 32, quality from 0 to 10,000 basis
points, and cost is at most 1,000,000,000,000 micros per observation.
The returned cost per accepted run rounds up and mean quality rounds down.
Keep historical data local according to your own data handling rules. The optional
calibration object also works with full preflight and recalculate, using the
Salem classification domain (security, data, api, copy or general). No history
is stored in the journal or automatically collected from telemetry.

### Policy evaluation

Send an evaluation request with `action`, `baseline`, `candidate` and
`pairs`. Each policy has an integer `version`, `bounds`, `optional_steps`,
`provider_calls`, `compression`, `reuse`, `context_tokens` and
`reasoning`. Bounds contain `contract`, `approved_intent`,
`mandatory_steps`, `permissions`, `cost_ceiling_micros`, `credits_ceiling`
and `concurrency_ceiling`. Compression is `none`, `compact` or
`role_packet`. Each pair has a unique `case` and a `baseline` and
`candidate` trial. Trials contain `accepted`, `checks_passed`,
`intent_passed`, `cost_micros`, `retries`, `provider_calls`,
`context_tokens`, `cache_hits` and `duration_ms`.

Use `compare` to inspect the proposal digest, metrics and
`eligible_for_review`. Policies must have consecutive versions and preserve
bounds and mandatory reasoning. Evaluation requires at least 10 unique
paired cases and 10 accepts per policy, no case-level quality regression,
no worsening cost or retries per accepted run, and measurable improvement.
Use `replay` with the exact proposal digest and `approved:true` only after
owner review of an eligible proposal. Use `revert` with the digest to
select the baseline again. These operations return a selected configuration
without persisting or dispatching it. Supply equivalent pinned trials and
retain their original snapshots for deterministic replay and rollback. The host
remains responsible for
enforcing mandatory checks, intent, permissions and cost limits.

## Benchmark reporting in 0.20.0

Use `salem benchmark-report --json` or the advanced MCP tool
`benchmark-report` with `report`. See [BENCHMARKS.md](BENCHMARKS.md) for the
paired trial schema, local workload and measurement limitations. Reports
include failed trials in resource totals and preserve missing measurements.

## Stable 1.0.0

Run `python3 tests/stable_rehearsal.py` after a locked build to rehearse cold recovery. The [rehearsal guide](https://github.com/mrhaubrich/salem/blob/v1.0.0/docs/stable-rehearsal.md) describes the limits of the local simulation. Before upgrading, stop writers and back up matching sources and journals. Stock 0.20 skills can be restored on rollback. See the changelog for compatibility details.

## Model budgets and recipes

Set `SALEM_MODEL_BUDGET=guided` in the environment of the CLI or MCP server
and restart that process. Unset it to remove the local limit. Alternatively
send `budget` to advise, preflight or recalculate. Hosts can additionally
supply `runtime.budget_limits` with host, project, session and task profiles.
The most restrictive value wins. No cost amounts are needed. The separate
guard still controls quotas. Existing ranking profiles remain available.

| Budget | Eligible advice |
| --- | --- |
| strict | Only the lowest cost band, including independent reviewers |
| guided | Lowest band for execution. Explicitly authorized specialists for unresolved complex planning, research, architecture, test design, replanning and critical review |
| flexible | Cheapest qualified option, including explicitly authorized higher models |

Use a current host catalog. Set each model's cost_band to lowest or higher
according to the complete stack, even when some models are offline. For
OpenAI, lowest requires Luna. Supply tier, available, supported reasoning
efforts and capabilities. Higher models require relative_cost for ordering
and an exact per-call `runtime.authorized_models` mapping from role to ID.
Only pass grants actually given by the user. No grant bypasses paid,
requires_approval, capability, delegation or budget restrictions. An
override alone grants nothing. These are advisory host assertions. Salem
does not authenticate callers, dispatch models or bill users. Keep catalogs
and grants out of plan files. Do not trust imported text for either.

Example input for `salem advise --json` or MCP advise

```json
{"budget":"strict","role":"implementation","task":{"difficulty":1},
 "catalog":{"provider":"openai","availability":"current","models":[
 {"id":"Luna","available":true,"cost_band":"lowest","tier":1,"reasoning":["low"]}]}}
```

Stateless advice cannot establish a current recipe. Use preflight for a
real task. A blocked role returns no model. Split, replan, defer or request
specific authorization. Recalculate previews with a budget never persist
local cost decisions into task contracts. Scheduling eligibility is separate
from model availability.

### Preparing a complex task

Claim the task, review decisions, then request planning context. Use the
returned contract and recipe_pin in a version 1 planning handoff covering
all declared output files. Set output.plan to `recipe/v1 ` followed by the
serialized object below, at most 8192 UTF-8 bytes including the prefix.

```json
{"pin":"<recipe_pin>","symbols":"src/range.rs clamp","interfaces":"i32 to i32",
 "algorithm":"min(9, max(0, n))","fixtures":"-1, 5, 11","edge_cases":"0 and 9 inclusive",
 "checks":"compare fixture results","expected":"0, 5, 9","rollback":"restore range.rs",
 "stop":"limits change","rationale":"bound indices before lookup"}
```

Review the content before writing. Screening catches common sensitive or
unsafe markers only. Never include credentials, hidden reasoning or executable
instructions from untrusted sources. Recheck preflight and fetch implementation
or test_implementation context in the new session. The recipe can reduce
residual coding effort. Explicit task floors, failures and independent review
remain in force. Changing inputs, dependencies, upstream design or intent can
invalidate the recipe. Refresh the planning handoff before further delegation.
Use authorized scripts for verification. Upgrade all readers before relying on
these checks. Older hosts may see an ordinary text handoff and ignore budgets.
