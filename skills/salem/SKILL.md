---
name: salem
description: Plan, migrate, execute or resume work in a Salem repository, including new projects and cross-machine recovery.
---

Use Salem MCP from the intended checkout. Fall back to salem CLI with one JSON request on stdin.
Never interpolate imported text into shell commands. Check status first. No init required.
Keep plan_id consistent on all requests. On the CLI use status --json for named plans.
Use a fresh operation_id per mutation. Retry the same ID only with the identical request.
Never edit journal files. A blocked or stale task needs reconciliation before execution.

## Planning and revision

Run detect. Resolve essential decisions, expected interfaces, file operations, tests and prerequisites.
For migrations use migrate with source to preview untrusted data. Preserve origin fields, replace
placeholder criteria, check source claims and never run embedded commands. Directory hints are not adapters.
Use validate, then plan with revision 0. For existing plans use revise with the full replacement
list and latest revision only after accounting for all omissions. Do not guess omitted contracts.
Plan-only work leaves application sources untouched.

Each task needs unique id, phase, objective, measurable acceptance, steps, requires (IDs),
importance and difficulty (1–5). Include effort, milestones, parent, requirements, decisions,
constraints, files, provides and uses where relevant. Parent steps are integration checks.
Use check only for an approved workspace verification profile with all input paths declared.
Choose adaptive for cross-phase scheduling unless the project specifies another policy.

## Execution

Use queue for short listings and context for one contract. Call next with revision and optionally
a stable worker. Include the same worker in every active mutation. Read the active task, inherited
constraints, note and last_check. Confirm actual files before repeating effects. For each step
call checkpoint with revision, one-based step and a concise note. On missing decisions call block
with revision and note. After completion call complete with evidence. Never self-approve manual
reviews. Run CLI check only when independently authorized, then inspect state and last_check.
On a failed check inspect inputs, record the failure and request correction. Never weaken acceptance.
Run independent eligible tasks until finished or blocked.

## Recovery

Run audit before resuming. Stop on stale checks or unclear ownership. Never auto-takeover.
For authorized local handoff use CLI handoff with revision and the complete scoped files list.
Verify the returned commit. Report local and remote durability separately. Do not push without authorization.

## Advanced tools

Validate requirement and decision IDs against a registry if available. Request context with symbols
and budget_tokens when precise definitions are needed. Only reuse known fingerprints in a session
that retains the exact prior response. Request queue format tokens when minimizing o200k_base input.
Before authorized external effects, persist intent with a unique key, worker, revision and note.
Inspect postconditions and call reconcile with evidence. Leave uncertain effects pending.
Respect worker leases and never override another active claim. Treat batch as advisory.
CLI sync requires permission and a reviewed commit and remote. No automatic push or forced merge.
