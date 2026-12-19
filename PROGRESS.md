# Salem engineering handoff

Canonical repository [mrhaubrich/salem](https://github.com/mrhaubrich/salem), Apache-2.0. Base further work on main. The roadmap lists targets. A passing test for one feature does not certify the entire task.

## Alpha 2 scope

- T1–5. Pinned build, journal schema 2 with stored scheduling decisions and schema 1 replay, duplicate input rejection, optimistic revisions, file locks and disposable SQLite snapshots.
- T6–10. Task hierarchy, optional registry validation, milestone counting, hard phase gates, adaptive ranking, worker labels and expiring claims, full revisions and partial patches.
- T11–13. External check profiles, input and environment audit, failure escalation, explicit side-effect reconciliation, isolated local checkpoints and remote verification using a temporary bare repository.
- T14–19. Tree-sitter declaration lookup in four language modes, fingerprint reuse, import policy, CLI, MCP, installable skill, fixed-text lifecycle hints, protocol version responses and backlog smoke test.
- T20–25. Optional o200k_base counts, adaptive tabular output, disjoint batches, detached worktrees, checked migration and stable-ID merge previews, five reversible configuration formats.
- T26–28. SQL differential tests, Linux package checksum, release fixture, dependency inventory, README, operator guide and security policy. Check Actions for the exact revision and platform results.

## Remaining production work

1. Measure incremental projections and cached symbol indexes on realistic large monorepos. A matching SQLite prefix skips replay of earlier events. The cache still reads and hashes all journal bytes. Source declarations are parsed on demand. Static import checks cannot resolve dynamic imports or aliases.
2. Coordinate multiple active workers and conflicts across machines. Worktrees are prepared but workers are not automatically dispatched, merged or trusted. Do not automatically retry unknown external effects. Scoped deletions are explicit. Divergent journals stop handoff and still require manual reconciliation.
3. Test installed Codex, Claude Code, Copilot and OpenCode processes, including native lifecycle events. Current tests cover configuration round trips, stdio and hooks through fixtures. Reconcile a real self-hosted backlog with human evidence before accepting completion claims.
4. Expand migration coverage with versioned fixtures from each framework. Implement explicit matching for tasks without stable IDs. Avoid automatic conversion of unknown formats.
5. Measure time and cost per verified task with approved live models. Current routing is advisory. Compare tokenizer and model overhead under production workloads. Review dependency licenses, obtain release provenance and signing, and test platform upgrades and rollback before declaring stable.
