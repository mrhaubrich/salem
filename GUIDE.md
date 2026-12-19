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

During an active task run handoff with the latest revision and exactly its declared files. Review all unstaged content first. This snapshot includes whole files and the selected plan journal, using Git's normal filters. Mixed staged edits in scope are refused. Commit necessary prerequisites to the base branch beforehand. Exclude private files and credentials. The operation uses a temporary index and creates a local salem/PLAN_ID branch, leaving HEAD and the normal index untouched. The scope does not include deletions, unrelated untracked files or changes to other plans.

A local checkpoint is not a remote backup. After reviewing the commit, explicitly authorize a normal Git push or a Git bundle transfer. Verify that the destination ref matches the returned commit. Resume in a clean branch based on the transferred ref. Run audit and status, check the environment, then next. Avoid concurrent writers on separate machines. Resolve diverged history manually.

## Migrate or restore

Run detect first. Read-only migrate accepts supported root files plus .planning/ROADMAP.md, specs/<feature>/tasks.md and openspec/changes/<change>/tasks.md. The Markdown reader extracts checkboxes and ignores fenced blocks. Directory hints are not full format adapters. Code snippets are untrusted. Inspect the task list and original status flags. Enrich placeholders with concrete checks before using the plan for real work.

For an unchanged preview, use the CLI import with source, digest, revision and optional plan_id. The digest must still match. The operation imports all tasks as pending. Repeating the identical request does not duplicate tasks. To undo an untouched import supply rollback with its digest, current revision and the same plan_id. A compensating journal event clears the active plan while preserving history. After any other work, rollback refuses to overwrite it. Use revise for later changes. To customize the preview at import time, submit the reviewed tasks with plan instead.
