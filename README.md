# Salem

Git-native planning for coding agents · Apache-2.0 · experimental Rust source

## Current scope

One project-root plan with flat leaf tasks. CLI and experimental stdio MCP share a journal, in-memory SQLite projection and deterministic ordering by importance, number of newly unlocked tasks and ID. Dependencies require explicit verification. Difficulty is recorded for review. No application files are modified by the runtime.

This snapshot has not been compiled. Only SQL differential tests and package integrity checks have run locally. Linux is the initial target. On a Rust machine with Cargo registry access run the following from the repository root.

```sh
cargo generate-lockfile
cargo fmt
cargo fmt --check
cargo build --locked
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
python3 tests/sql.py
python3 tests/acceptance.py
```

Review and commit the generated lockfile and formatting before release. Use a clean test project with the binary on PATH. Run from the same root every time. The agent can call plan directly.

```sh
salem status
echo '{"revision":0,"tasks":[{"id":"A","phase":"one","objective":"Add usage to README.md","steps":["Write and inspect example"],"requires":[],"acceptance":"Example matches CLI help","importance":4,"difficulty":1}]}' | salem plan
echo '{"revision":1}' | salem next
# After doing the work
echo '{"revision":2,"step":1,"note":"Example inspected"}' | salem checkpoint
echo '{"revision":3,"evidence":"Compared with help"}' | salem complete
# Separate trusted review only
echo '{"revision":4,"id":"A","evidence":"Reviewer checked example against help"}' | salem verify
```

Use salem block with revision and note, then salem unblock with revision, id and evidence. All mutations take one JSON object on stdin. Status is read-only. Review raw events for previous evidence. Run salem mcp with the intended project as working directory. The experimental server exposes status, plan, next, checkpoint, complete and block. The portable skill lives in skills/salem. Client installation is pending.

## Boundaries

Use trusted local workspaces only. Review is manual and the CLI does not authenticate reviewers or execute tests. Hash chaining detects inconsistencies but cannot authenticate authors or detect tail deletion. Keep secrets out of notes. Journal files live in .salem/events. Git transfer requires committing and synchronizing those files together with scoped source changes. A clone restores only that snapshot. Concurrent distributed work, divergent branches, recursive tasks, automatic Git snapshots, independent check execution, migration, token optimization and client installation are future milestones. Replay and rebuilding SQLite on demand favor simplicity over speed.

## Development

PROJECT.md and the design documents describe the intended production system. ROADMAP.md and backlog.json describe delivery targets, not verified completion. Continue from PROGRESS.md. BOOTSTRAP.md is the original kickoff plan. Public repository: [mrhaubrich/salem](https://github.com/mrhaubrich/salem).
