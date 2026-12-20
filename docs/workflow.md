# Proposed workflow contract (v020)

This document freezes an interface proposal for the v020 workflow work. The
request and response objects below are illustrative contract fixtures, not
claims about the current CLI or MCP implementation. Field names and examples
are proposed; implementation tasks T33–T43 may refine them only with a
documented compatibility reason. Revisions and operation IDs are scoped to a
plan. A caller must use the latest revision returned by the server for a new
mutation.

## Current commands and proposed operations

| Proposed operation | Current Salem operation(s) | Current behavior |
| --- | --- | --- |
| `start` | `next`; `claim` for separately owned work | `next` selects or resumes one active task. `claim` reserves one ready task for a worker. Neither is named `start`. |
| `progress` | `checkpoint` | Records the next sequential completed step; it does not save project files. |
| `finish` | `complete` | Records a completion report. Independent verification is still required. |
| `resume` | `next`; `takeover` for explicit recovery | `next` resumes the active task. Takeover is a separate coordinator action for reclaiming a reservation. |
| `status` | `status` | Read-only consolidated plan, task and reservation state. |

Current CLI and MCP clients continue to use the current names and payloads.
This proposal does not assert that aliases or a combined lifecycle operation
already exist. Legacy clients can continue using `next`, `checkpoint`,
`complete` and `status`; adapters must preserve their meaning and output unless
the caller explicitly opts into the proposed contract. Existing status remains
readable while proposed replies are introduced. Named plans use the same
`plan_id` on every operation and must not mix state from different plans.

## Common rules

- `revision` is the plan revision observed by the caller. Mutations with a
  stale revision fail without changing state and return current status so the
  caller can inspect before retrying.
- `operation_id` identifies one mutation attempt. Repeating the identical
  request with the same ID returns the recorded outcome; reusing the ID with a
  different payload is an error. A retry after refreshing state uses a new ID.
- `worker` identifies a coordination participant; it is not authenticated
  identity. Parallel assignments require declared, nonoverlapping file and
  resource scopes. No Git or distributed lock is implied.
- A task can be `ready`, `active`, `blocked`, `stale`, `reported` or
  `verified`. `reported` means a worker submitted completion evidence.
  `verified` means the required checks and review passed. A report never
  becomes verified merely because a task was edited or finished.
- Compact replies are the default for a successful new operation. They retain
  the resulting revision, operation/task identity, state transition and any
  required action. Full replies include the complete status projection and
  diagnostic details. Errors and warnings are never elided in compact mode.

A single start supplies the task contract and applicable constraints. An ordinary
finish may submit all step evidence without intermediate progress calls. Enforce
explicit gates regardless of verbosity. Reassess file impact and dependent work
before suggesting the next task. Surface unresolved decisions even when every
task previously passed verification. Model advice is optional and resolved
against the current host catalog at dispatch. Missing advice never blocks work.

## Request and response fixtures

These are standalone JSON values, suitable for fixture parsing. Each response
is paired with the request immediately before it. Additional fields may be
added compatibly; consumers must ignore unknown response fields. Requests
reject unknown fields unless an adapter explicitly documents an extension.

### Start one task

```json
{"request":{"op":"start","plan_id":"default","revision":12,"worker":"agent-a","operation_id":"start-001","verbosity":"compact"},"response":{"ok":true,"revision":13,"operation_id":"start-001","task":{"id":"T33_defaults","state":"active","worker":"agent-a","objective":"Infer draft defaults","acceptance":"Preserve supplied fields","files":["src/planning.rs"],"constraints":["Preview before activation"]},"required_action":"work on T33_defaults"}}
```

When no task is eligible, `start` returns a successful read result with no
assignment and an explanation; it does not silently select blocked or stale
work. Resuming an already active task is idempotent for the same worker, or
returns a conflict with ownership details for a different worker.

### Progress checkpoint

```json
{"request":{"op":"progress","plan_id":"default","revision":13,"task_id":"T33_defaults","worker":"agent-a","step":1,"evidence":"Added deterministic ID handling","operation_id":"progress-001","verbosity":"compact"},"response":{"ok":true,"revision":14,"operation_id":"progress-001","task_id":"T33_defaults","completed_steps":[1],"state":"active"}}
```

Progress records a claim about work and evidence. It does not mark the task
verified. A duplicate identical operation replays its response. Step IDs or
indices must be unique within the task; invalid batches fail atomically.

### Finish, reported versus verified

```json
{"request":{"op":"finish","plan_id":"default","revision":14,"task_id":"T33_defaults","worker":"agent-a","evidence":"Implemented defaults and ran the focused checks","operation_id":"finish-001","verbosity":"full"},"response":{"ok":true,"revision":15,"operation_id":"finish-001","task":{"id":"T33_defaults","state":"reported","reported_evidence":"Implemented defaults and ran the focused checks","verified":false},"verification":{"state":"pending","required":["independent review"]},"next":["T31_routing"]}}
```

`finish` submits evidence and leaves the task reported until required checks
and any independent review pass. A response must not use `verified: true`
unless verification actually completed under the plan's declared policy.

### Resume and stale state

```json
{"request":{"op":"resume","plan_id":"default","revision":15,"task_id":"T33_defaults","worker":"agent-a","operation_id":"resume-001","verbosity":"compact"},"response":{"ok":true,"revision":16,"operation_id":"resume-001","task":{"id":"T33_defaults","state":"stale","verified":false},"required_action":"review changed inputs and refresh evidence","reason":"declared file changed after the recorded check"}}
```

Resume does not restore stale verification. It returns the cause and required
review action. If the task remains active and inputs are unchanged, resume
returns the active task without resetting progress.

### Blocked task

```json
{"request":{"op":"start","plan_id":"default","revision":16,"worker":"agent-a","operation_id":"start-002","verbosity":"full"},"response":{"ok":true,"revision":16,"operation_id":"start-002","assignment":null,"status":{"tasks":[{"id":"T34_advice","state":"blocked","blocked_by":["T31_routing","T33_defaults"]}],"required_action":"resolve prerequisites before starting T34_advice"}}}
```

Blocked tasks remain visible in status with blockers and actionable reasons.
They are not assigned by start. Resolving a blocker triggers fresh eligibility
assessment; it does not imply that stale evidence elsewhere is valid.

### Parallel start and independent finishes

```json
{"request":{"op":"start","plan_id":"team-plan","revision":20,"worker":"coordinator","limit":2,"operation_id":"start-wave-1","verbosity":"full"},"response":{"ok":true,"revision":21,"operation_id":"start-wave-1","assignments":[{"task_id":"T30_contract","worker":"coordinator","files":["docs/workflow.md"]},{"task_id":"T31_routing","worker":"worker-b","files":["tests/routing_cases.json"]}],"unassigned":[],"status":{"active":2,"default_limit":4}}}
```

```json
{"request":{"op":"finish","plan_id":"team-plan","revision":21,"task_id":"T31_routing","worker":"worker-b","evidence":"Routing fixtures added","operation_id":"finish-routing-1","verbosity":"compact"},"response":{"ok":true,"revision":22,"operation_id":"finish-routing-1","task":{"id":"T31_routing","state":"reported","verified":false},"remaining_assignments":["T30_contract"]}}
```

Assignments are reserved atomically and must not overlap declared scopes.
Workers finish independently using the newest shared revision. A competing
start that observes a changed revision must refresh status before retrying.
Parallel count is configurable from 1 through 32; the default preview remains
four tasks. Starting parallel work does not create agents or merge source.

### Named plan, compact reply, retry, and stale revision

```json
{"request":{"op":"progress","plan_id":"release-plan","revision":8,"task_id":"T30_contract","worker":"agent-a","step":1,"evidence":"Drafted request and response fixtures","operation_id":"progress-contract-1","verbosity":"compact"},"response":{"ok":true,"revision":9,"operation_id":"progress-contract-1","task_id":"T30_contract","state":"active","completed_steps":[1]}}
```

```json
{"request":{"op":"progress","plan_id":"release-plan","revision":8,"task_id":"T30_contract","worker":"agent-a","step":1,"evidence":"Drafted request and response fixtures","operation_id":"progress-contract-1","verbosity":"compact"},"response":{"ok":true,"revision":9,"operation_id":"progress-contract-1","replayed":true,"task_id":"T30_contract","state":"active","completed_steps":[1]}}
```

```json
{"request":{"op":"finish","plan_id":"release-plan","revision":8,"task_id":"T30_contract","worker":"agent-a","evidence":"Done","operation_id":"finish-contract-1","verbosity":"compact"},"response":{"ok":false,"error":{"code":"stale_revision","message":"expected current revision 9","current_revision":9},"status":{"plan_id":"release-plan","revision":9}}}
```

The repeated progress request is an identical safe retry. The finish request
uses an obsolete revision and must not be applied. The caller inspects status,
then sends a new request with the current revision and a fresh operation ID if
the intended transition is still appropriate.

### Consolidated full status

```json
{"request":{"op":"status","plan_id":"release-plan","verbosity":"full"},"response":{"ok":true,"plan_id":"release-plan","revision":9,"tasks":[{"id":"T30_contract","state":"active","completed_steps":[1],"reported":false,"verified":false,"worker":"agent-a"},{"id":"T31_routing","state":"blocked","blocked_by":["T30_contract"],"reported":false,"verified":false},{"id":"T32_impact","state":"stale","stale_reason":"declared file changed","reported":true,"verified":false}],"claims":[],"required_actions":[{"task_id":"T31_routing","action":"wait for T30_contract"},{"task_id":"T32_impact","action":"review changed input and rerun checks"}]}}
```

Status is read-only and consolidated: it includes current task states, reported
and verified flags, ownership, blockers, stale reasons and required actions.
Full status may include task history and diagnostics; compact status may omit
those details but retains the current revision and action summary.

## Legacy interoperability

These legacy examples show selected response fields for a one-task plan.

```json
{"request":{"tool":"next","arguments":{"revision":12}},"response":{"active":{"id":"T33_defaults"},"revision":13}}
```

```json
{"request":{"tool":"checkpoint","arguments":{"revision":13,"id":"T33_defaults","step":1,"note":"Added deterministic ID handling"}},"response":{"revision":14,"progress":{"recorded_steps":1}}}
```

```json
{"request":{"tool":"complete","arguments":{"revision":14,"id":"T33_defaults","evidence":"Implemented defaults and ran focused checks"}},"response":{"revision":15,"reported":1,"active":null}}
```

```json
{"request":{"tool":"status","arguments":{}},"response":{"revision":15,"active":null,"reported":1}}
```

These legacy objects document the current operation vocabulary and the
reported/verified distinction; response detail varies by existing command and
is not a new wire guarantee. An adapter implementing the proposed contract
must map these operations without converting completion reports into verified
work or silently changing the journal semantics.

## T29 baseline before implementation

Run `python3 tests/overhead.py` with tiktoken installed and the o200k_base
vocabulary cached. Linux x86_64, Python 3.12.16, 30 successful runs per row,
22 tasks in an empty directory. Each run used nine operations through
completion reporting. These timings exclude repository scanning of real source
trees, agent reasoning and implementation time.

| Transport | Median ms | p95 ms | Request tokens | Reply tokens | Payload within replies |
| --- | ---: | ---: | ---: | ---: | ---: |
| CLI cold | 18.977 | 27.789 | 52 | 2297 | 2297 |
| CLI warm | 17.901 | 20.363 | 52 | 2297 | 2297 |
| MCP cold | 9.694 | 11.428 | 294 | 1434 | 1105 |
| MCP warm | 7.096 | 11.201 | 294 | 1434 | 1105 |

CLI requests count JSON input only. MCP includes JSON-RPC envelopes. Discovery
separately used 4035 tokens for the tool list response and 132 for the other
handshake messages. These wire counts do not measure provider billing.
Compare the same transport and equivalent final state in T46.

Release binary SHA-256 `36ab44a9f5467ccc485b0e1cb52430aa40e60f19a5974fea0e934f47a97861e0`.

## Implemented interface and migration

The earlier examples describe the design. Use [the guide](../GUIDE.md) for the
executable interface. The CLI keeps legacy status intact and uses `health` for
the combined view. Everyday MCP exposes that view as `status`. A progress
entry uses `step` and `note`. Finish uses `evidence`. Compact acknowledgements
omit redundant request fields. Full replies include a snapshot, while retries
return a durable receipt without the old snapshot. A stale revision returns
a conflict. Inspect current health before submitting a revised operation.
New workflow events require an updated reader. Keep old binaries paired with
their own journal backups.

## T46 comparison

Run both commands against the same locked release build with Python tiktoken
and the o200k_base vocabulary available.

```sh
python3 tests/overhead.py
python3 tests/overhead.py --workflow everyday
```

Each mode runs 30 disposable trials per transport and temperature. A separate
status read outside the timed exchange verifies the selected task was reported,
both steps recorded and no verification granted. The initial plan, development
work, model reasoning and billing are outside these measurements.

| Tokens per two-step task | Legacy (9 calls) | Everyday (2 calls) |
| --- | ---: | ---: |
| CLI JSON input | 52 | 21 |
| CLI JSON output | 2,297 | 193 |
| MCP JSON-RPC requests | 294 | 73 |
| MCP JSON-RPC replies | 1,434 | 268 |
| Task payload within MCP replies | 1,105 | 193 |
| Separate MCP tool list per connection | 4,035 | 1,505 |

Both reply transports beat the 80% reduction target. Total MCP task traffic
fell 80.3%. Including the tool list and 132 additional handshake tokens on
a brand new connection, total MCP traffic fell from 5,895 to 1,978 tokens
(66.4%). Keep the connection open to amortize discovery. Real task content,
retries and review prompts change these counts.
