# Monorepos and offline work in Salem 0.4

Use one plan for the repository. Each child project has a directory, its own ready and running tasks and progress counts. The repository owns the revision, task IDs, decisions, file reservations and dependency graph. Independent named plans still have separate journals. They do not coordinate with one another until you combine their contracts.

## Migrate one existing plan

Stop all writers and copy the project, including hidden files, the entire `.salem` directory and the matching executable, outside the checkout. Test on a disposable copy first. Finish or block active work and settle reservations before changing the mapping. Use Salem 0.4 or later on every machine. Mapped plans write schema 7 events. To roll back, restore the matching old executable, source and journal together. Preserve newer work separately.

From the repository root, check `salem status`. If the revision is 12, create `mapping.json` with the following content. Replace the example paths and revision. For a named plan include its `plan_id` on every call.

```json
{
  "revision": 12,
  "projects": {
    "api": {"path": "apps/api"},
    "web": {"path": "apps/web"}
  }
}
```

```sh
salem preview < mapping.json
# Review projects, changed tasks, indirect effects and progress_at_risk.
salem patch < mapping.json
salem projects
```

In PowerShell, use `Get-Content -Raw mapping.json | salem preview` and then the same pipeline with `salem patch`. A mapping-only patch preserves task IDs, history and progress unless it changes which decisions apply. The preview shows the impact before you commit it. Provide the complete mapping when updating it. Omit it to keep the current mapping. A new plan accepts the same `projects` object alongside `tasks`.

Always declare task files relative to the repository root, using forward slashes. The longest matching directory wins. Tasks with files across projects, no files or unmapped paths belong to `root`. To assign an exception, use `"api":{"path":"apps/api","tasks":["A","B"]}`. Explicit ownership overrides path inference. Update those lists when removing tasks. A nested repository or separate .salem directory creates a different workspace boundary.

## Combine separate named plans

Exporting preserves the task contracts, not the history of who executed them. **Combined tasks start pending.** Keep the original journals as evidence. Use the mapping-only migration above when the tasks already share one plan. Do not concatenate journals.

This example uses a POSIX shell and jq. Run from the root. The two source plans must already use repository-relative paths. Review exports for private data. Use a fresh target name.

```sh
echo '{"plan_id":"api"}' | salem export-plan --json > api.json
echo '{"plan_id":"web"}' | salem export-plan --json > web.json
jq -n --slurpfile a api.json --slurpfile w web.json \
  '{plan_id:"joined",sources:{api:{path:"apps/api",plan:$a[0]},web:{path:"apps/web",plan:$w[0]}}}' \
  | salem combine > joined.json
salem validate < joined.json
# Inspect joined.json and add cross-project prerequisites before creating the plan.
salem plan < joined.json
echo '{"plan_id":"joined"}' | salem projects --json
```

`combine` is read-only. It prefixes task, requirement and decision IDs with the project name and two underscores, rewrites parent and dependency links and confines structured decisions to their source project. It retains file paths, phase names, resource names and symbol names. Review these shared names, especially with strict phase ordering. Resolve incompatible policies, duplicate symbol producers and missing references before importing. Add `"requires":["api__A"]` to a web task to wait for verification of API task A. New work should use the joined plan exclusively. Use `"plan_id":"default"` as the target only when the default plan is empty.

## Work in different projects

From a mapped directory, `salem batch` and `salem start` select that child automatically in the default plan. For a named plan, supply its ID. The following examples use the default plan from the root.

```sh
echo '{"project":"api","worker":"office"}' | salem start --json
echo '{"project":"web","phase":"ui","worker":"home"}' | salem start --json
salem projects
```

A scoped start returns an `assignments` array, one task by default. Pass `"parallel":true` for up to four. Use the exact worker name returned, including the numeric suffix. Use `resume` with that worker and task ID to recover a reservation. Each mutation needs the latest shared revision. Unscoped `next` uses the single-active-task workflow. Finish or block it before switching to reservations. Use `project:"root"` for shared tasks or `project:"*"` to ignore directory selection. Project selection influences scheduling, not file access.

Reservations require declared file scopes. Overlapping files, directories and resources block concurrent grants across projects. Dependencies and strict phase barriers still apply. `projects` shows global counts, running and ready IDs and external prerequisites. Use `batch` to inspect conflicts. Completion runs the shared change analysis. Review affected tasks and resolve questions before continuing. A repository architecture or project decision applies across children. Add `"project":"api"` to a structured decision to restrict it to that child. Module and task scope still apply within it.

## Work offline on two computers

1. Choose one computer as the integration copy. Start from the same clean, mapped plan with no active work. Record the common revision and copy the matching source and event directory exactly to the other computer. Keep journals outside automatic two-way sync. Agree on disjoint projects, files and resources before disconnecting. Independent copies cannot enforce live locks.
2. Work and finish tasks locally. Use distinct worker names. Do not revise the plan or decisions on either side during this round. Share completed task reports only for tasks that were pending without progress at the split. An in-progress checkpoint or reservation remains local.
3. On the second computer, export one completed task at a time. Replace 13 with the revision at the split. Transfer the report privately and merge the corresponding source files separately using your normal tools.

```sh
echo '{"base_revision":13,"id":"W"}' | salem sync-export > web-report.json
```

4. On the integration copy, finish local claims, review the source changes and report, then preview. These examples use jq. For a named plan, add the same plan_id to the export, preview and apply requests.

```sh
jq '{report:.}' web-report.json > request.json
salem sync-preview < request.json > review.json
cat review.json
# Only after reviewing the evidence, affected tasks and an empty conflicts array
jq -s '.[0] + (.[1] | {revision,review})' request.json review.json | salem sync-apply
```

5. Recheck the work locally. An imported report needs independent verification or the configured trusted check. It cannot grant itself verification. Import prerequisites first and verify them before importing dependent work. After reconciliation, use the integration copy's source and journal as the next common baseline. Back up the other copy before replacing it.

The preview checks common history, contracts, current task eligibility, local work since the split, declared files and resources. It rejects a stale review or a report that no longer matches the local source. Report files include task IDs, paths, digests and evidence. They do not include source contents or authenticate the sender. Only exchange reports with trusted peers. Independently changed contracts, overlapping work and conflicting file versions need manual reconciliation. If tasks share files or have undeclared dependencies, coordinate those tasks in one checkout. Offline exchange does not merge arbitrary event histories.
