# Release gates
Use trusted versioned checks with arguments, allowed cwd, timeout, output cap, expected result and named evidence. Capture check digest, input closure, environment signature, exit status, sanitized bounded diagnostics and artifacts by digest. A passing command without required assertions is insufficient. Deny cache reuse when dependencies are incomplete, results depend on external state or a check is nondeterministic. Record manual acceptance explicitly where automation is insufficient.

Run unit, property, integration and fault-injection suites. Include cold clone resume, concurrent claims, stale leases, cycle creation, invalid signatures, failing parent integration, dirty trees, symlink escape, prompt injection, oversized inputs, changed acceptance tests, toolchain mismatch and interrupted schema upgrade. Keep fixtures synthetic. Run offline by default.

Before public release verify owner, license and name, dependency licenses, vulnerability review, redaction, reporting policy, contributor guide, changelog, platform matrix, signed or attested release artifacts with checksums, reproducible installation and uninstall, backup/restore and upgrade rollback. Document unsupported clients and limitations. Fail release if a required gate lacks evidence.

## Local candidate acceptance

CLI and MCP must report the manifest version. The Linux archive must include the changelog, operator instructions, license, dependency inventory and notices. Verify checksum, install and remove the skill in an isolated directory and exercise self-import. Compare a previous alpha journal before and after upgrade, including cold replay, a new checkpoint read by the previous binary and restoration of the original backup. Local checks do not authorize publication.

## Alpha 3 local evidence

Linux x86-64 passed the locked build, Rust tests, Clippy, formatting, repository and SQL checks, Python acceptance, features, runtime, advanced, migration, benchmark smoke and package tests. Run `python3 tests/upgrade.py OLD_BINARY NEW_BINARY` to repeat the two-binary test. The local Alpha 2 baseline was 5f2362f. The tested path covers a schema 2 checkpoint and restoration, not every operation.

### T28 local review, 19 December 2026

- The prior lockfile triggered RUSTSEC-2026-0459 for libsqlite3-sys 0.30.1. With rusqlite 0.41.1 and libsqlite3-sys 0.39.1, cargo-audit 0.23.0 reported no known vulnerabilities against RustSec revision c5d0516f42507460e57f18636b3dccc07e4344cb. Repeat the scan before distributing a build.
- The Linux archive includes 124 notice files for all 67 external packages in Cargo.lock, including target-specific dependencies. Six missing license texts came from the upstream revisions in the crates' Cargo metadata. The exact URLs and checksums are in tests/fixtures/notices/sources.json. The two Windows import library packages use the matching winapi 0.3.9 repository notices. The inventory records each declaration and notice digest. This is a coverage check, not legal approval.
- Linux x86-64 packaging reproduced identical bytes from the same staged files. Installation, skill removal, journal replay, rollback to Alpha 2, and rejection of an altered archive and an incomplete inventory passed. A scan of 133 archive files found no local checkout or home paths and no PEM or OpenSSH private key headers. This limited scan cannot rule out other sensitive data.
- The local candidate archive SHA-256 was `94c8f38e2d7b93bc51a0536a8077e8531d286ff961a5eceb009be46c7de8116c`. The executable SHA-256 was `861ea2f2b85217812785b4647dacde3769b4eb9f1375e217e0a0afa3549652ec`. These are unsigned measurements. Trusted build attestation remains outstanding. No macOS release run or publication approval is claimed.

## T8, T16, T21 and T22 pass acceptance

Preview full revisions and partial patches through the actual revision rules. Show added, removed, changed and transitively invalidated tasks and progress at risk without writing events. Match CLI and MCP previews. Preserve the default simulation output. For opt-in parallel simulation show bounded waves, resource and path conflicts, effort limits, unresolved tasks and model tiers. Never promote reported or blocked work to verified. Batch and isolation must share selection rules. Fail closed on unsafe scopes and unresolved effects. Roll back only newly created clean worktrees on partial setup failure. Test against disposable repositories.

T22 return review must compare a worker commit with the current base and contract revision, require a clean coordinator and eligible assignment, and reject unrelated history, empty diffs, out-of-scope changes, symlinks and submodules. A review is read-only and cannot mark a task complete. Keep merges and verification explicit.

## Git-independent replanning acceptance

Ordinary planning, execution, recovery and review must work without Git and leave Git refs, index, working files and ignore rules untouched. Remove Salem-managed commits, branches and pushes. Retain explicit isolation and read-only inspection. Explain local, portable plan and journal options on creation. Detect changed referenced files without executing source content. Retarget only proven moves on untouched pending work. Hold ambiguous tasks and their dependents, preserve unrelated work, ask for a decision and replay the same result without filesystem access. Demonstrate cold replay and old journal compatibility.
