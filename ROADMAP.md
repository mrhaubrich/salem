# Delivery plan

IDs are stable. Requirements refer to predecessor IDs. Areas indicate logical ownership. Each row is a delivery task that may be subdivided into smaller verified steps. Start evaluation fixtures in task 1.

|ID|Phase|Area|Requires|Deliverable|Acceptance|
|---|---|---|---|---|---|
|1|Foundation|core||Create Rust workspace, binary, test harness and CI|Clean locked build passes and help writes nothing|
|2|Foundation|workspace|1|Resolve root and implement lazy initialization|Two plan starts preserve IDs and status leaves empty directory untouched|
|3|Foundation|records|2|Implement schemas, canonical hashing and revision storage|Tampered object rejected and shuffled keys hash identically|
|4|Foundation|journal|3|Implement writer lock, durable events and deterministic replay|Duplicate operation applies once and incompatible forks conflict|
|5|Foundation|index|4|Build SQLite projection and reverse dependency lookup|Delete cache and recover identical graph and status|
|6|Planning|graph|5|Implement recursive tasks, steps, milestones and gates|Reject parent and expanded dependency cycles|
|7|Planning|contracts|6|Validate requirement coverage, blueprint, symbols and acceptance registry|Missing producers block readiness and valid future symbols resolve|
|8|Planning|planning|7|Implement plan-only, revision diff and targeted invalidation|One interface change marks only dependent evidence stale|
|9|Execution|scheduler|6|Rank eligible leaves and explain cross-phase decisions|Golden tests cover ties, strict deadlock, adaptive selection and aging|
|10|Execution|claims|8,9|Implement leases, steps, transitions and progress|Concurrent claim has one winner and parent cannot double-count effort|
|11|Execution|verification|10|Run trusted checks and persist evidence with bounded logs|Changed inputs or failed parent checks prevent completion|
|12|Execution|recovery|11|Implement durable intents and failure memory|Crash after effect resumes without duplicate mutation|
|13|Execution|portability|12|Support private state, portable plans and user-managed journal transfers|Restore matching sources and journal without Git or cache and resume the recorded step|
|14|Codex|context|8,10|Compile bounded contracts with focused expansion|Mandatory overflow blocks and fresh sessions receive all constraints|
|15|Codex|cli|13,14|Wire planning, execution, recovery and inspection commands|Empty project to first verified task passes scripted CLI test|
|16|Codex|mcp|15|Expose shared operations over stdio with typed errors|Protocol replay matches CLI outcomes and cancellation preserves state|
|17|Codex|installer|16|Add reversible Codex integration, skills and supported hooks|Disposable profile plans from one prompt and resumes with hooks disabled|
|18|Codex|self-host|17|Import this backlog and reconcile actual progress|No duplicate IDs or unsupported completion claims after two imports|
|19|Scale|analysis|14|Index code and enforce architectural constraints|Changed definitions invalidate affected excerpts and forbidden imports fail|
|20|Scale|encoding|16,19|Implement adaptive serialization, caching and session deltas|Round trips preserve content and stale acknowledgments force full context|
|21|Scale|simulation|9,11|Add scheduling profiles, simulations and model recommendations|Dry simulation leaves repository unchanged and flags infeasible tasks|
|22|Scale|parallel|13,21|Add compatible batching and isolated worktree execution|Conflicting writers serialize and merged outputs are reverified|
|23|Migration|import|8,11|Build staged import, provenance, three-way reconciliation and undo|Malicious imports run nothing and interrupted import publishes nothing|
|24|Migration|adapters|23|Implement fixture-backed known adapters and generic mappings|Every advertised version passes original, repeat and changed-source fixtures|
|25|Clients|hosts|17|Implement Claude Code, Copilot CLI, VS Code and OpenCode adapters|Each advertised host passes install, resume and uninstall in a clean profile|
|26|Release|evaluation|18,20,22,24,25|Run benchmark matrix and calibrate effort and model routing|Publish raw methodology, coverage, failures and measured costs|
|27|Release|distribution|26|Exercise platform CI, schema upgrades, restore and release packaging|Clean install, upgrade failure rollback and checksum verification pass|
|28|Release|public|27|Prepare public documentation, security policy and release review|License and owner confirmed, history screened, release gates evidenced|
