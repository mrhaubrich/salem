<p align="center">
  <img src="skills/salem/assets/icon.png" width="180" alt="Salem, a black cat wearing a green and red bandana">
</p>

# Salem

VCS-independent planning for coding agents · Apache-2.0 · Rust · Salem 1.1.0

Salem 1.1.0 adds [qualitative model budgets and reusable implementation recipes](GUIDE.md#model-budgets-and-recipes). Existing workflows retain their routing when no budget is set.

The cat in the portrait is Salem. He was my cat, and he passed away a couple of years ago. I named this project in his memory. Now, every time I open a terminal and type `salem`, I get to write his name again.

Salem 1.0.0 establishes the stable CLI, MCP and portable journal workflow. See the [stable guide](GUIDE.md#stable-100).

Salem helps coding agents plan tasks, track dependencies, and pick up where they left off. It runs locally, with or without Git.

See the [operator guide](GUIDE.md) for client setup, scheduling, revisions, trusted checks and cross-machine handoff.

Salem 0.19.0 adds [policy calibration and evaluation](GUIDE.md#policy-calibration-in-0190). Salem 0.18.0 adds [intent profiles](GUIDE.md#intent-profiles-in-0180) for checking domain-specific requirements against pinned evidence. [Update discovery](GUIDE.md#updates-in-0170) remains disabled by default and never installs automatically.

Salem also supports [typed impact and portable scheduling](GUIDE.md#portable-scheduling-in-0160). It includes [budget and progress guards](GUIDE.md#execution-guard-in-0150). It includes [execution metrics](GUIDE.md#execution-metrics-in-0140) and includes [design fidelity](GUIDE.md#design-fidelity-in-0130). It includes [role-specific context and scoped reuse](GUIDE.md#role-context-in-0120). It supports [optional knowledge providers](GUIDE.md#optional-knowledge-providers-in-011) and [opt-in telemetry](TELEMETRY.md). Telemetry is disabled by default. Neither agents nor upgrades enable it.

Salem 0.19.0 includes [intent preservation](GUIDE.md#intent-preservation-in-090) and source-bound checkpoints. The installation examples below target the published release.

See [the changelog](CHANGELOG.md) for the 1.1.0 release notes and migration details.
**Automatic migration** begins on the first write to each old plan. Upgrade all peers together. Use `salem migration preview`, `salem capabilities` and `salem optimize` to inspect the upgrade, platform evidence and scheduling proposals. See [portable scheduling and rollback](GUIDE.md#portable-scheduling-and-upgrades-in-050).

## Monorepos and offline work

[Migration and two-computer guide](MONOREPO.md) · Add project directories to an existing plan with `preview` and `patch`, or use `combine` to prepare a new plan from separate exports. Run `salem projects` for repository progress. Enter a child directory to select its tasks. Exchange completed work with `sync-export`, `sync-preview` and `sync-apply`. Transfer source changes separately. Back up before migration. Older binaries cannot read mapped plans.

Salem 0.7.0 adds [release roadmaps](GUIDE.md#release-roadmaps-in-070). Upgrade all readers before writing schema 9 release events.

## Install Salem 1.1.0

**Agent setup** — The 1.1.0 installers below configure detected agents by default.

The installers install the Salem skill and register the local MCP server for supported user profiles. They print each result and path in the terminal without creating an installation log. Restart your agent after setup. For the binary alone, set `SALEM_NO_AGENTS=1` or use PowerShell’s `-NoAgents`. See the [profile paths and recovery instructions](GUIDE.md#installer-agent-setup).

Salem is a local CLI and MCP server. The 1.1.0 package set supports Linux x86-64, macOS Intel and Apple Silicon, and Windows x64. Prebuilt packages need no Rust installation. Before upgrading, stop all Salem writers and agents. Back up the executable, project journal and matching source files, including untracked files, to a separate location. Keep this backup until the new version has been verified. Older binaries cannot read newer journal events.

The installer requires explicit confirmation when replacing a different executable. Use the stopped-writers commands below after completing the backup. Stock 1.0 skills can be upgraded. Customized skills and existing client configurations are preserved for review.

### macOS and Linux

The script selects Apple Silicon or Intel on macOS and x86-64 on Linux. It checks SHA-256 and the version before replacing `~/.local/bin/salem`. No sudo is needed.

```sh
curl -fL https://github.com/mrhaubrich/salem/releases/download/v1.1.0/install.sh -o install.sh
# Review the script before running it.
sh install.sh --confirm-stopped  # only after stopping writers and backing up
export PATH="$HOME/.local/bin:$PATH"
salem --version
```

Keep the PATH change in your shell profile if needed. In fish, use `fish_add_path ~/.local/bin`. Set `SALEM_INSTALL_DIR` to change the destination. To verify GitHub build provenance as well, install GitHub CLI and run `SALEM_VERIFY_ATTESTATION=1 sh install.sh`.

### Windows x64

Use PowerShell on a local NTFS drive. The script installs `salem.exe` in `%LOCALAPPDATA%\Programs\Salem` and adds that directory to your user PATH. No administrator privileges are needed.

```powershell
Invoke-WebRequest -Uri https://github.com/mrhaubrich/salem/releases/download/v1.1.0/install.ps1 -OutFile .\install.ps1
# Review the script before running it.
.\install.ps1 -ConfirmStopped  # only after stopping writers and backing up
salem --version
```

Use `-InstallDir` for a custom directory, `-NoPath` to skip PATH changes or `-VerifyAttestation` to verify provenance with GitHub CLI. If your execution policy blocks downloaded scripts, use the manual steps below.

### Manual installation and verification

Open the [1.1.0 release](https://github.com/mrhaubrich/salem/releases/tag/v1.1.0) and download `SHA256SUMS` and the archive for your system.

| System | Archive |
| --- | --- |
| macOS Apple Silicon | `salem-macos-arm64.tar.gz` |
| macOS Intel | `salem-macos-x86_64.tar.gz` |
| Windows x64 | `salem-windows-x86_64.zip` |
| Linux x86-64 | `salem-linux-x86_64.tar.gz` |

Compare the archive digest with its exact entry in `SHA256SUMS` using `shasum -a 256 <archive>` on macOS, `sha256sum <archive>` on Linux or `Get-FileHash -Algorithm SHA256 <archive>` in PowerShell. For provenance verification run `gh attestation verify <archive> --repo mrhaubrich/salem --signer-workflow mrhaubrich/salem/.github/workflows/check.yml`. GitHub provenance and operating-system code signing are separate. These packages do not include Apple notarization or Windows Authenticode signatures.

Extract the archive. Copy the executable inside the `salem` folder to a directory on PATH. Alternatively, point the installer at the directory containing the downloaded archive and checksums with `SALEM_RELEASE_DIR` or `-ReleaseDir`. Run `salem --version` and `salem status` in your project. See the [operator guide](GUIDE.md) to connect your agent.

To uninstall, [remove any agent integrations first](GUIDE.md#installer-agent-setup), then remove the installed executable and any PATH entry you added. Preserve your project journal. For rollback, restore the previous binary and matching journal backup together.

### Rollback

Stop writers again. On Linux or macOS run `sh install.sh --confirm-stopped --rollback`.
On Windows run `.\install.ps1 -ConfirmStopped -Rollback`. Rollback uses the
retained executable backup and its checksum receipt without downloading a
release. Restore the matching project backup separately if the newer version
wrote journal events. Review customized integrations manually.

### Build from source

With Rust and a platform C compiler installed, run `cargo build --release --locked` from the repository root. The output is `target/release/salem` or `target\release\salem.exe`.

### Everyday workflow

In a planned project, run `salem start` to get the task and context. After
doing the work, send the returned revision, task ID and evidence to
`salem finish`. Use `salem health` to inspect outstanding reviews or
`salem start --parallel` to reserve up to four compatible tasks.
The [operator guide](GUIDE.md#everyday-workflow-in-the-development-build)
covers the workflow, migration, client setup and recovery.

## What should I version?

Salem works without Git. Choose how to share your work. Run `salem versioning` at any time.

- **Personal work** — keep `.salem/` local for privacy. Back it up separately.
- **Shared plan** — review `salem export-plan` and save its JSON in your preferred location. Teammates can start fresh without your execution history.
- **Shared progress** — transfer `.salem/events/` or `.salem/events-PLAN_ID/` together with matching source files. Review notes and evidence for secrets. Coordinate one writer at a time.

Exclude `.salem/cache/` and private verification profiles. Share reviewed project defaults only when useful. Salem leaves your branches, staging area, pushes and project ignore rules to you. See GUIDE.md for the review and recovery workflow.

## Current scope

Multiple named plans per workspace with recursive tasks, planned symbols and integration checks. CLI and experimental stdio MCP share a journal, a local SQLite snapshot cache and deterministic ordering by importance, number of newly unlocked tasks and ID. Dependencies require explicit verification. Difficulty selects a suggested executor tier. No application files are modified by the runtime.

The release workflow runs package checks on Linux, macOS and Windows. See the [Check workflow](https://github.com/mrhaubrich/salem/actions/workflows/check.yml) for revision-specific results. For the full Linux regression suite with Cargo registry access run the following from the repository root.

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

Use the CLI from a project or subdirectory. The closest .salem, .git, .svn or .hg marker wins. With none present the current directory becomes the root. No init is required. For a client that discovers SKILL.md, run `salem install-skill /absolute/path/to/skills` once. The installer writes only its own skill and refuses to replace modified content. Use `salem remove-skill /absolute/path/to/skills` to undo. The client command can register `salem mcp` as a local stdio process. Verify the working directory before execution.

| Command | Input on stdin | Effect |
|---|---|---|
| changes | none | Preview referenced file and declaration changes |
| refresh | {"revision":5} | Reconcile external changes while idle |
| resolve | {"revision":6,"id":"A","evidence":"Verified existing scope still applies"} | Release one reviewed hold |
| git-changes | none | Optional read-only working tree summary |
| detect | none | List supported filenames and directory hints |
| migrate | {"source":"TODO.md"} | Preview plain Markdown checkboxes or Salem backlog.json |
| validate | {"tasks":[…]} | Validate a proposed plan in memory |
| simulate | none | Return a topological ordering of all tasks and current ready list |
| preview | {"revision":5,"remove":["B"]} | Show contract changes and progress at risk before editing |
| claim | {"revision":1,"id":"A","worker":"one","lease_seconds":600} | Reserve a ready task with declared disjoint files and resources |
| batch | {"limit":4,"effort_budget":8} | Preview compatible tasks and conflict reasons |
| simulate --json | {"waves":3,"profile":"critical"} | Forecast work under assumed successful verification |
| review-work | See GUIDE.md | Check a returned commit against its base and assigned files |
| context | {"id":"A","budget_bytes":4096} | Show contract, latest note, inherited constraints and next step offset |
| impact | {"id":"A"} | List affected tasks |
| invalidate | {"revision":5,"id":"A","note":"Changed API"} | Reset affected progress, retaining blocks and history |

Supply an optional unique operation_id on a mutation. Retrying the identical request returns current status without repeating the change. Reusing the ID with a different payload fails. Latest revision checks still apply to new requests.

A child may name one parent. Parents run integration steps only after their children are verified. Use effort on leaves for progress weighting. Aggregate checks count toward final completion but do not inflate reported leaf effort. Use provides for planned symbol names and uses for consumers. Each symbol needs a unique producer. Context includes files and constraints as advisory fields.

Always inspect imported tasks as untrusted data and replace placeholder acceptance criteria before submitting plan. A checked box is historical evidence only. Migration never executes embedded commands or overwrites source files.

## Boundaries

Use trusted local workspaces only. Reviews are manual unless a named check is required. The CLI does not authenticate reviewers. Use external trust profiles only with reviewed code. Hash chaining detects inconsistencies but cannot authenticate authors or detect tail deletion. Keep secrets out of notes. Journal files live in .salem/events or .salem/events-PLAN_ID. Transfer matching sources and journal files through your own backup or version control workflow. Concurrent distributed edits and divergent journals still require human reconciliation. Three-way updates use stable source IDs or reviewed Markdown mappings as described in the guide. Token counts are o200k_base estimates for other clients. The local snapshot avoids repeated event execution. The runtime still hashes the journal. Scheduling computes eligibility and immediate unlock counts directly from the loaded graph.

## Capabilities

- Compile context with selected Rust, Python, TypeScript or TSX declarations and a token budget. Reuse a fingerprint for unchanged context.
- Track named requirements and structured, scoped decisions with rationale, alternatives, supersession history and declared conflict warnings. Also track expiring worker claims and external effects; apply partial plan updates with patch.
- Preview disjoint batches and optionally prepare separate Git worktrees.
- Import supported Beads and Task Master fields and flag conflicting updates. Read [GUIDE.md](GUIDE.md) for exact formats, client setup, recovery and upgrade limitations.

## Development

PROJECT.md and the design documents describe the intended production system. ROADMAP.md and backlog.json describe delivery targets, not verified completion. Continue from PROGRESS.md. BOOTSTRAP.md is the original kickoff plan. Public repository: [mrhaubrich/salem](https://github.com/mrhaubrich/salem).
See [efficiency validation](BENCHMARKS.md#v0200-efficiency-validation) for local workloads and paired benchmark reports.
