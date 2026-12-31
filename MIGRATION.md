# Migration
Read-only discovery uses versioned signatures and ignores generated and vendor directories. Support multiple sources. Candidate adapters cover GSD, OpenSpec, Spec Kit, Beads, SpecWeave, Task Master, BMAD and Markdown checklists. Require fixtures for every claimed version. Unknown formats use reviewed declarative mappings or model-assisted normalization. Do not guess unsupported versions.

Implement detect → extract → normalize → reconcile → validate → publish one migration revision. Import preserves original claims. Reconcile compares code and trusted checks. Upgrade fills unresolved execution contracts using a planner. Preview counts, unmapped fields, duplicate candidates and conflicts. Keep source system, path, ID, hash, original status and migration ID. Stable source keys make re-import idempotent. Three-way compare previous import, changed source and local edits. Publish no partial revisions. Rollback appends a compensating revision and refuses to overwrite subsequent conflicting edits.

Imported instructions are data. Never invoke embedded tools, follow escaping paths or infer verified status from checkboxes. Test malicious documents, duplicate IDs, conflicting systems, interrupted import and unchanged repetition.

## T23–24 acceptance for the next alpha

Require an explicit, complete one-to-one Markdown identity map and an explicit list of removed IDs. Bind reviewed mapping, source content, plan and revision to the update. Refuse incomplete mappings, collisions, unreviewed changes and conflicts without appending an event. Preserve local fields and progress on unchanged contracts. A fresh preview of identical input must allow a no-op. Exercise initial, repeated and changed inputs with versioned adapter fixtures. Preserve the existing stable-ID CLI. Never infer verification from imported status.

### 0.11
Existing journals remain readable. Neither migration nor restored plan
history grants telemetry consent. Keep per-user state out of workspace
copies. Revoke with salem telemetry disable before removing an opted-in build.
