# Salem 1.2.0 candidate readiness

The optional daemon is disabled by default. The project budget is `guided`.
See [daemon operations](daemon.md) for local setup, update handoff and recovery.

## Verification

Linux development checks cover formatting, Clippy, Rust tests, CLI and MCP
regressions, daemon lifecycle and concurrency, cancellation, journal replay,
guard reservations, installer handoff and update staging. The installer handoff
test uses disposable binaries and a disposable workspace.

A Linux debug benchmark with 50 tasks measured 0.115 s startup, 0.120 s
shutdown, and median warm batches of 20 status calls at 0.173 s embedded and
0.170 s daemon. The daemon used 13,780 KiB resident memory after the workload.
Its CPU counter did not change during the one-second idle sample. These are
single-host observations, including client process startup. Cache hit rate and
native Windows/macOS resource measurements are not established by this sample.

## Release gates

- Run the current candidate's native CI and artifact audit. Earlier runs do not
  validate subsequent changes.
- Review the current source and evidence independently for SRM045–SRM055.
  Record reports and approvals in the matching Salem roadmap journal. Do not
  treat a passing test or this document as manual approval.
- Validate native service registration and removal on supported hosts.
  Login behavior and platform resource limits require separate evidence.
- Confirm telemetry rollout prerequisites and the roadmap's ready state before
  publishing. Preserve project journals and keep SQLite caches out of Git.

The release workflow requires the roadmap gate and the configured telemetry
validation. No release is implied by a candidate branch or passing checks.
