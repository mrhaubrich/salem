# SRM001 · v0.7 coverage at 43c4e4d

|ID|Existing coverage|Gap and write scope|
|---|---|---|
|SRM001|v0.6 tracks task milestone counts, typed prerequisites, decisions, named plans and external intents. Default journal is absent in this checkout. Roadmap revision 1 has 40 pending tasks, no changed or stale evidence, no file declarations and no parallel grants.|Record this matrix in docs/release-audit.md. Preserve the initial seed and four-worker preview.|
|SRM002|BENCHMARKS.md and synthetic fixtures measure parts of the workflow.|Freeze a paired offline fixture in tests/releases.py and document its limits here.|
|SRM003|src/model.rs replays state from events. SQLite is disposable and scheduling also uses in-memory SQL.|Add src/releases.rs, src/model.rs and development-releases.json. Group tasks across phases without changing their scheduler dependencies or original contracts.|
|SRM004|src/store.rs already locks reads, audits trusted checks and detects source drift.|Use these checks for release readiness. Wire src/main.rs, src/mcp.rs, skills/salem/SKILL.md and GUIDE.md to the same core.|
|SRM005|Host owns credentials, publication and independent sign-off.|Add comparison, receipts and history in src/releases.rs, cover with tests/releases.py. Update Cargo.toml, Cargo.lock, README.md, CHANGELOG.md, SELF_HOST.md, scripts/install.sh, scripts/install.ps1, tests/package.py and .github/workflows/check.yml.|

Coordinate overlapping files serially. Keep journal changes in .salem/events-roadmap. A new operation requires upgraded readers. Keep ordinary plans unchanged. Use optional task-backed gates so platforms, release notes, migration, docs, performance and installers can reuse existing evidence. No service, new database or model calls are required.

## SRM002 · offline comparison

Use the same four tasks in tests/releases.py at the baseline above with Python 3.13 on Linux x86_64. The control is a checklist of A and B, optional C and unassigned work in an unrelated phase. Compare the required IDs by hand with the first delivery. At zero verified tasks both methods must hold. After A and B pass, both must accept even if C is pending. Alter a.py after verification and repeat. A static checklist misses that change. Salem must withhold readiness until evidence is current. This is a correctness fixture and makes no claim about agent cost or speed.

Design references checked against GitHub repository license metadata on 2026-12-30:

|Pattern|Reference|Metadata|
|---|---|---|
|Bounded pipelines|mitaash96/herdsman|Undetermined|
|Budget and recovery|mckova/agent-hive, giksn-research/rinne|MIT|
|Coordination and task graphs|gastownhall/gastown, gastownhall/beads|MIT|
|Routing and capabilities|autohandai/routes, code-yeongyu/oh-my-openagent|NOASSERTION|
|Guards and handoffs|future-agi/omega, saintdle/agentflow|Apache-2.0|
|Idempotence and host separation|ramannanda9/agent-harness, openhands/openhands|MIT|

These patterns were considered as ideas only. No third-party code was imported. MIT and Apache notices must be preserved for any future compatible reuse after checking the exact source and file licenses. Undetermined entries are excluded from reuse pending review. No external package or service is required.

Compatibility review also covers src/adapt.rs (portable contract export),
src/policy.rs (revision integrity), src/migration.rs and tests/upgrade.py.
The v0.6 reader accepts ordinary schema 8 checkpoints. Release-bearing plans
and subsequent writes use schema 9 and an isolated cache fingerprint so
old readers cannot silently ignore gate definitions.
