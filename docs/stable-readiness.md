# Stable release readiness

The stable contract covers the local CLI, MCP, skill, portable journal and
user-controlled installer. Run `python3 tests/stable_readiness.py` to check
version and workflow contracts. In the separate CI audit job, run it with
`--release-dir release` after collecting the four native packages. It checks
the release checksum manifest, package reports, lockfile identity, executable
and dependency inventory digests, and required archive contents. A successful
audit does not replace native tests, a security audit or human code review.

The release requires Linux x86-64, macOS ARM64 and x86-64, and Windows x86-64
checks, an independent artifact audit job, the configured opt-in telemetry rollout gate, and a ready Salem roadmap.
Planning never dispatches a release. GitHub Actions publishes only after its
checks and artifact validation pass. Publication is recorded separately.

The previous Linux binary is exercised for journal upgrade and rollback in CI.
Other native jobs test installer and rollback fixtures. Local copied workspaces
simulate host transfer; concurrent writers on separate copies require explicit
synchronization. Provider advice is tested with a fixture and does not verify
live model access. Keep matching source and journal backups before upgrading.
Custom skills and existing client configurations remain user-controlled.
