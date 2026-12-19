# Versioned records
Use .salem/manifest.json, .salem/plans/<id>/revisions/<digest>.json and .salem/plans/<id>/events/<event-id>.json. Store long immutable contracts by digest in .salem/objects/. Keep cache under Git's worktree-specific metadata or OS cache. Use UTF-8 canonical sorted JSON with stable array ordering and integers for scores. Reject duplicate keys and unknown major versions. Hash canonical bytes excluding the digest field. Immutable revision records reference prior revision and changed objects. Rebuild from the reachable objects. Never edit history in place.

Event fields are schema, id, plan, revision, parents[], operation_id, kind, entity, expected_version, payload and observed_at. Replay topologically with stable ID tie-breaking. Deduplicate identical operation IDs, reject different payloads for one ID. Concurrent incompatible edits to one entity produce a conflict requiring a resolution event. Wall time never resolves conflicts.

Projection tables
- node(id PK, kind, revision, digest, body)
- edge(src, relation, dst, PK(src,relation,dst)), reverse index (dst,relation,src)
- task(id PK, phase, parent, state, version, lease, attempt)
- evidence(id PK, task, check_id, fingerprint, outcome, summary)
- applied(operation_id PK, digest, response_ref)
- optional FTS5 over paths, symbols and decision summaries

Use foreign keys. A task requires a prerequisite, a child belongs to one parent, a check verifies a requirement, a task provides a symbol. Keep requires acyclic after expanding aggregate dependencies. Separate relations for reads, writes, constrains, benefits_from, discovered_from, conflicts_with and milestone membership. Only explicit hard edges and gates block eligibility.
