# Salem 1.2.0 candidate readiness

The optional daemon candidate is not a published release. Its project budget
is set to `guided` in `.salem/runtime.json`. Embedded execution remains the
default. See [daemon operations](daemon.md) for the supported runtime modes.

## Evidence

The Linux development build passed formatting, Clippy, 19 Rust tests,
the daemon integration suite and the available Python regression suite.
Candidate [CI](https://github.com/mrhaubrich/salem/actions/runs/53173264737)
passed Linux, Windows and macOS Intel/ARM jobs and the release artifact audit.
The publish job was skipped. Native service registration is mocked on Unix
and skipped on Windows in the automated tests.

## Remaining release gates

- Independently review SRM045–SRM055 and reconcile the roadmap's affected
  historical evidence. No manual acceptance has been recorded for these tasks.
- Validate actual per-user service registration, removal and login behavior
  on supported platforms. Windows ACLs depend on the user's profile.
- Complete update staging, safe activation and rollback coordination with
  active tasks, and installer cleanup of registered services.
- Extend failure tests for interrupted migrations, lost replies and cancellation
  at commit boundaries. Existing tests cover normal concurrency, restart,
  stale endpoint recovery and host-sensitive operation rejection.
- Extend diagnostics with redacted resource and storage health reporting and
  exercise log rotation during runtime.
- Establish and approve resource targets with repeated native measurements,
  including concurrent workloads and maintenance. The Linux debug sample in
  daemon.md is preliminary.

The release gate requires the Salem roadmap to report `ready`. Do not
publish or mark tasks verified solely on the basis of passing CI.
