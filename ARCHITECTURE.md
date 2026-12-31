# Runtime
One Rust executable exposes CLI and local stdio MCP. Both call the same service operations. Proposed libraries are serde, rusqlite, clap, rmcp and blake3. Verify maintained versions, licenses and MSRV at implementation. Use native Git via argv only for explicit inspection and optional worktree operations. Default execution uses filesystem snapshots and journaled decisions. SQLite is a disposable indexed projection, never authoritative. Avoid persistent background services.

Prompt → host skill → service → checked domain command → atomic record → derived SQLite index → bounded response. Under a per-worktree writer lock, validate expected revision, apply one event, sync and atomically rename on the same filesystem. Rebuild an inconsistent projection on next access. For status use in-memory replay when the index is stale. Git worktrees get distinct local indexes. No database lock is a distributed lock.

Resolve explicit workspace first, then nearest Salem root, then Git, Mercurial or SVN root or selected directory. Stop on ambiguity or unsafe symlinks. Do not initialize parent repositories by accident. Store local trust separately from versioned records. Restrict read/write roots and subprocess environments. A changed executable check or generator requires trusted policy covering that exact action. Never run imported commands on discovery.

### Optional integrations in 0.11
Knowledge negotiation is read-only and host delegated. A task-scoped
evidence fingerprint feeds local classification. No provider index is copied.
Telemetry is a separate deterministic path after command execution. The CLI
and MCP feed a typed projection, an atomic per-user accumulator and a
short-lived upload worker. Only the provider module implements HTTPS batch
delivery. See TELEMETRY.md for consent, retention and failure semantics.
