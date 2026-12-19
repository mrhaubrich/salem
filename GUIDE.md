# Salem operator guide

## Setup

Build with `cargo build --release --locked` on Linux. Put the binary in its permanent location before generating a client entry. Choose an existing private configuration directory. Run `salem client codex preview /absolute/path/config.toml`. Review the entry and backup location. Use the same command with `install` or `remove`. The installer creates an external recovery backup under ~/.local/state/salem/backups, keeps unrelated settings and refuses to overwrite an existing entry or undo later edits. Recovery copies can contain private settings. Keep this directory private. Configurations must be valid TOML for codex or strict JSON for claude, copilot, vscode and opencode. JSON comments and trailing commas are unsupported. Never point the installer at an untrusted profile.

Install the skill separately with `salem install-skill /absolute/path/to/skills`. Verify the MCP process runs from the selected checkout. Restart the client and inspect status before editing. The automated tests exercise file formats in disposable directories. They do not launch the clients. Using the CLI directly is always possible.

## Work in a plan

After installation, ask the agent to plan a project. There is no init step. The CLI accepts one JSON object on stdin. Use `status --json`, `simulate --json` or `audit --json` to supply a non-default plan_id. A plan_id is a short ASCII name with letters, digits, underscores or hyphens. Reuse the same plan_id on all calls. Separate journals share the working tree. File conflict isolation across plans is not automated.

Create plans with revision 0. For edits call revise with the current revision and the entire new tasks array. Omitted tasks leave the current plan. Historical records remain. Block active work before revising. Changes invalidate the affected descendants and consumers. Cancel work by removing it and repairing references in the same revision. Do not recycle an ID for unrelated work.

Use policy global (the compatibility default), adaptive or strict in the plan. A trusted local .salem/config.toml may supply a default with `policy = "adaptive"`. Phase order is first occurrence. Strict creates hard edges from the previous phase. Adaptive uses importance, urgency, downstream effort, available unlocks, current phase and wait age. A task waiting 40 eligible selections gains priority. Risk and uncertainty are advisory. Simulate lists a valid dependency order and a separate current ranking. The order is not a future time prediction.

Use a stable worker string on next to reserve an active task. Pass it on checkpoint, block, complete and resume. An explicit CLI takeover with revision, new worker and note permits recovery. Names are coordination hints, not authenticated identities. Inspect pending effects before taking over. Locks are local to a single journal directory.

Use queue with offset, limit (1–200) and format auto, json or toon. Auto compares encoded JSON byte lengths for the two row payloads. TOON supports only this uniform table. Context budget_bytes refuses oversized records. Neither feature measures model tokens. MCP checkpoint acknowledgements omit the full contract.

## Verify

For a task with check set to a named check, declare all relevant existing relative files in files. After complete, use the CLI check with revision and id. Manual verify cannot substitute for a named check. Supply SALEM_TRUST as an absolute canonical path to a private profile outside the repository. Example profile for a trusted Cargo project follows. Substitute the actual workspace and executable paths.

```json
{"workspace":"/home/me/project","checks":{"unit":{"argv":["/home/me/.cargo/bin/cargo","test","--locked"],"timeout_seconds":120}}}
```

Run only reviewed commands in trusted repositories. Tests and build scripts can execute arbitrary code. Checks run with a reduced environment and discarded output. The timeout controls the direct child. A passing verdict requires successful exit and unchanged declared inputs. Inspect returned task state and context.last_check. A failed test is a recorded result, so successful journaling does not imply the test passed. Audit identifies changed inputs of verified checks and their dependents. Invalidate before continuing. Only listed file content is covered. Changes to the compiler, environment or trusted profile require manual review. Cache is disposable and must remain local.

## Transfer

During an active task run handoff with the latest revision and exactly its declared files. Review all unstaged content first. This snapshot includes whole files and the selected plan journal, using Git's normal filters. Mixed staged edits in scope are refused. Commit necessary prerequisites to the base branch beforehand. Exclude private files and credentials. The operation uses a temporary index and creates a local salem/PLAN_ID branch, leaving HEAD and the normal index untouched. To record an intentional removal, keep the path in files and also list it in delete. The path must be absent on disk and tracked as a regular file in the checkpoint or HEAD. Missing files otherwise stop the snapshot. Unrelated untracked files and other plans are excluded. Existing journal entries must match the checkpoint exactly. If local history is shorter or divergent, inspect both histories in separate worktrees before continuing.

A local checkpoint is not a remote backup. After reviewing the commit, explicitly authorize a normal Git push or a Git bundle transfer. Verify that the destination ref matches the returned commit. Resume in a clean branch based on the transferred ref. Run audit and status, check the environment, then next. Avoid concurrent writers on separate machines. Resolve diverged history manually.

## Migrate or restore

Run detect first. Read-only migrate accepts supported root files plus .planning/ROADMAP.md, specs/<feature>/tasks.md and openspec/changes/<change>/tasks.md. The Markdown reader extracts checkboxes and ignores fenced blocks. Directory hints are not full format adapters. Code snippets are untrusted. Inspect the task list and original status flags. Enrich placeholders with concrete checks before using the plan for real work.

For an unchanged preview, use the CLI import with source, digest, revision and optional plan_id. The digest must still match. The operation imports all tasks as pending. Repeating the identical request does not duplicate tasks. To undo an untouched import supply rollback with its digest, current revision and the same plan_id. A compensating journal event clears the active plan while preserving history. After any other work, rollback refuses to overwrite it. Use revise for later changes. To customize the preview at import time, submit the reviewed tasks with plan instead.

## Execution extensions in alpha 2

New journal entries use schema 2. Older entries remain readable. Replay validates the stored selection against the eligible set. Make a clean Git snapshot before upgrading. To roll back, restore the original ref and its matching binary together. Never give an older binary a mixed journal.

### Plan changes and context

Pass an optional registry object to validate and plan. It contains requirements and decisions, each a map from IDs to nonempty descriptions. Each task references its applicable IDs in string arrays. When the registry is present, references and coverage must agree. Replacing definitions conservatively invalidates verification. Use patch with revision, upsert (complete task objects) and remove (IDs) to preserve untouched contracts. An invalid result does not advance the journal.

Example read requests for the CLI or MCP follow.

```json
{"id":"A","symbols":["normalize"],"budget_tokens":1500}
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

After handoff, review the snapshot, history and remote URL. When explicitly authorized to publish, pass remote (a configured remote name) and commit (the complete reviewed hash) to the CLI sync operation. It pushes just the selected handoff ref and checks the destination with ls-remote. Divergence or ambiguous URLs stop synchronization. It does not force-push or reconcile divergent edits. A confirmed remote is evidence of that ref at the time of the check only.

### Stable-ID migration

Supported subsets include .beads/issues.jsonl (ID, title, description, status and blocking dependencies), .taskmaster/tasks/tasks.json (root tasks or master.tasks with numeric IDs and dependencies) and Salem backlog.json. Inspect records before import. Nested tasks, custom fields and other tags are not inferred. Reject unsupported layouts and normalize them separately. Use merge-preview with source and plan_id to compare the last imported baseline, local contracts and current source. Conflicts report the task and field. To accept a clean result use reimport with source, revision, digest and plan_id. The source digest is checked again. Resolve conflicts deliberately in a reviewed patch. Markdown checklists have line-based IDs and are unsuitable for incremental reimport.

### Optional lifecycle hints

The read-only salem hook command understands SessionStart, PreCompact and Stop JSON input. An example is included under examples. Install the executable on PATH, review the configuration and merge only relevant entries with existing client hooks. The hook does not execute workspace instructions or claim progress. It emits fixed text based on default-plan state and leaves empty directories untouched. Client compatibility must be confirmed on your installed version.
