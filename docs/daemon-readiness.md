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

The native debug CI run [53183543942](https://github.com/mrhaubrich/salem/actions/runs/53183543942)
also measured 50 tasks, 20 warm status calls and four concurrent clients.
Times include client process startup. Each row is one hosted runner sample.

| Host | Start / stop (ms) | Embedded / daemon warm median (ms) | Daemon client p95 (ms) | Peak sampled RSS (KiB) |
| --- | ---: | ---: | ---: | ---: |
| Linux | 114 / 114 | 68 / 70 | 4 | 15,580 |
| macOS ARM64 | 252 / 231 | 224 / 332 | 20 | 9,184 |
| macOS x86-64 | 178 / 171 | 341 / 467 | 28 | 5,940 |
| Windows | 127 / 35 | 188 / 443 | 26 | 10,652 |

The one-second idle CPU counter increased by 0 ticks on Linux, 4 ms on
macOS ARM64, 3 ms on macOS x86-64 and 16 ms on Windows. Windows reported
3,140 read bytes and 7,750 write bytes over that interval. macOS disk counters
and cache hit rate remain unavailable. These short samples do not establish
long-term idle behavior or production limits.

The user approved initial limits of 64 MiB peak RSS, two seconds each for
startup and shutdown, and 100 ms daemon client p95 on the same workload.
The native debug CI benchmark enforces these initial limits. Longer idle
samples and release builds are still needed to characterize production use.

## Approved infrastructure test substitutions

The user approved documented simulations for infrastructure-only tests where
the available evidence is sufficient. Functional and security requirements
remain unchanged. The crash/failed-write tests model interrupted publication,
stale temporary files and cold replay. They cannot establish physical
power-loss durability, especially on Windows where directory fsync is not
available. Linux systemd command handling is tested with a disposable
substitute and headless foreground execution. Windows native pipe ACL and
same-user tests are supplemented by simulated foreign SID rejection and
native scheduled-task registration tests. A real remote Windows principal
and interactive logon are not exercised. Retain these limitations in release
review and validate on dedicated infrastructure when available.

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
