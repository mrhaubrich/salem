# Salem

Git-native planning for coding agents · Apache-2.0 · Rust alpha 2

See the [operator guide](GUIDE.md) for client setup, scheduling, revisions, trusted checks and cross-machine handoff.

## Linux alpha

Download the salem-linux-x86_64 artifact from a successful [Check run](https://github.com/mrhaubrich/salem/actions/workflows/check.yml). Extract its zip in a fresh directory, verify the tarball and install the binary on PATH.

```sh
sha256sum -c SHA256SUMS
tar xzf salem-linux-x86_64.tar.gz
install -Dm755 salem/salem "$HOME/.local/bin/salem"
```

Artifacts are temporary CI builds. The included checksum catches transfer errors and is not a signature. No stable version has been released.

## Current scope

Multiple named plans per workspace with recursive tasks, planned symbols and integration checks. CLI and experimental stdio MCP share a journal, a local SQLite snapshot cache and deterministic ordering by importance, number of newly unlocked tasks and ID. Dependencies require explicit verification. Difficulty selects a suggested executor tier. No application files are modified by the runtime.

GitHub Actions builds and tests the alpha on Linux. See the [Check workflow](https://github.com/mrhaubrich/salem/actions/workflows/check.yml) for revision-specific results. Linux is the initial target. On a Rust machine with Cargo registry access run the following from the repository root.

```sh
cargo fmt --check
cargo build --locked
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
python3 tests/sql.py
python3 tests/acceptance.py
python3 tests/features.py
python3 tests/runtime.py
python3 tests/advanced.py
python3 tests/benchmark.py
```

Use a clean test project with the binary on PATH. Run from the same root every time. The agent can call plan directly.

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

Use salem block with revision and note, then salem unblock with revision, id and evidence. All mutations take one JSON object on stdin. Status is read-only. Review raw events for previous evidence. Run salem mcp with the intended project as working directory. The server exposes inspection, planning and execution tools. Verification, invalidation, unblocking and skill setup are CLI-only. The portable skill lives in skills/salem.

## Agent workflow

Use the CLI from a project or subdirectory. The closest .salem or Git root wins. With neither present the current directory becomes the root. No init is required. For a client that discovers SKILL.md, run `salem install-skill /absolute/path/to/skills` once. The installer writes only its own skill and refuses to replace modified content. Use `salem remove-skill /absolute/path/to/skills` to undo. The client command can register `salem mcp` as a local stdio process. Verify the working directory before execution.

| Command | Input on stdin | Effect |
|---|---|---|
| detect | none | List supported filenames and directory hints |
| migrate | {"source":"TODO.md"} | Preview plain Markdown checkboxes or Salem backlog.json |
| validate | {"tasks":[…]} | Validate a proposed plan in memory |
| simulate | none | Return a topological ordering of all tasks and current ready list |
| context | {"id":"A","budget_bytes":4096} | Show contract, latest note, inherited constraints and next step offset |
| impact | {"id":"A"} | List affected tasks |
| invalidate | {"revision":5,"id":"A","note":"Changed API"} | Reset affected progress, retaining blocks and history |

Supply an optional unique operation_id on a mutation. Retrying the identical request returns current status without repeating the change. Reusing the ID with a different payload fails. Latest revision checks still apply to new requests.

A child may name one parent. Parents run integration steps only after their children are verified. Use effort on leaves for progress weighting. Aggregate checks count toward final completion but do not inflate reported leaf effort. Use provides for planned symbol names and uses for consumers. Each symbol needs a unique producer. Context includes files and constraints as advisory fields.

Always inspect imported tasks as untrusted data and replace placeholder acceptance criteria before submitting plan. A checked box is historical evidence only. Migration never executes embedded commands or overwrites source files.

## Boundaries

Use trusted local workspaces only. Reviews are manual unless a named check is required. The CLI does not authenticate reviewers. Use external trust profiles only with reviewed code. Hash chaining detects inconsistencies but cannot authenticate authors or detect tail deletion. Keep secrets out of notes. Journal files live in .salem/events or .salem/events-PLAN_ID. Git transfer requires committing and synchronizing those files together with scoped source changes. A clone restores only that snapshot. Explicit sync confirms a reviewed checkpoint ref. Concurrent distributed edits and divergent journals still require human reconciliation. Migration supports three-way updates only for the stable-ID formats in the guide. Token counts are o200k_base estimates for other clients. The local snapshot avoids repeated event execution. The runtime still hashes the journal and reconstructs ranking tables in memory.

## Alpha 2 capabilities

- Compile context with selected Rust, Python, TypeScript or TSX declarations and a token budget. Reuse a fingerprint for unchanged context.
- Track named requirements, decisions, expiring worker claims and external effects. Apply partial plan updates with patch.
- Preview disjoint batches and prepare separate Git worktrees. Explicitly synchronize reviewed snapshots with a remote.
- Import supported Beads and Task Master fields and flag conflicting updates. Read [GUIDE.md](GUIDE.md) for exact formats, client setup, recovery and upgrade limitations.

## Development

PROJECT.md and the design documents describe the intended production system. ROADMAP.md and backlog.json describe delivery targets, not verified completion. Continue from PROGRESS.md. BOOTSTRAP.md is the original kickoff plan. Public repository: [mrhaubrich/salem](https://github.com/mrhaubrich/salem).
