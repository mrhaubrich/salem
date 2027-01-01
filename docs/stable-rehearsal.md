# Stable compatibility rehearsal

Run `cargo build --locked` and `python3 tests/stable_rehearsal.py` from the
checkout. On Windows use `python`. The rehearsal creates disposable projects,
approves a task-scoped intent, records a checkpoint and copies only sources and
the journal to a second workspace. A fresh process recovers the checkpoint,
approved intent and the blocked delivery. A contract export starts a new plan
without carrying execution history or approvals. CLI and MCP results are
compared for recovery, intent, roadmap and role advice.

The model catalog is a fixture. No provider is called and no real model switch
is asserted. The native package tests exercise skill installation and rollback,
CLI/MCP version parity and the previous binary's journal upgrade and backup
restore. The monorepo suite separately exercises offline exchange and conflicts.
Run these checks on each supported native platform. Copying a workspace locally
simulates a second host and cannot establish network filesystem guarantees.

To rehearse manually, work in a disposable checkout. Keep one writer per plan,
copy the matching sources and journal without the cache, and inspect
`recovery`, `intentions` and `roadmap` before resuming. Keep a backup before
upgrading. An export of the plan is not a substitute for a journal backup.
