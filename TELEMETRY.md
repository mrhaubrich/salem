# Optional telemetry and privacy

Salem starts with collection off. Installation, upgrades, migration, agent
setup, opening a workspace and starting MCP grant no permission. No telemetry
request, identifier or queue exists before consent. There are no install
prompts. Only the user should run the enable command, after reading this page.
An agent must never opt someone in without explicit authorization.

| Command | Effect |
| --- | --- |
| `salem telemetry status` | Report consent, upload availability, queue size, attempts and next allowed time. |
| `salem telemetry enable` | Give global consent for this OS user. Print the disclosure and create a random UUIDv4. Requires a configured release outside CI. |
| `salem telemetry inspect` | Display pending event objects, including pseudonymous IDs, without sending them. Keep the output private. |
| `salem telemetry disable` | Stop collection offline and erase consent, IDs, queue and pending writes. |

Consent spans workspaces. Re-enabling creates a new identity. The identifier
estimates active consenting installations and recurring usage. It links events
from one profile and is pseudonymous. It contains no device fingerprint.
Revocation cannot recall requests already received. An in-progress request
may finish before cancellation. The worker rechecks consent and cancels
transport on revocation when possible. No remote delete is implied.

## Destination and exclusions

Only explicitly enabled builds send aggregates to PostHog US at
`https://us.i.posthog.com/batch/`. The public project token authenticates
ingestion only. PostHog receives network metadata including the connection IP.
IP anonymization is enabled in the production project. Every event sets
`$process_person_profile=false` and `$geoip_disable=true`. No SDK autocapture,
session replay, profiling, model calls or automatic policy tuning is involved.
Production's current event retention default is 12 months.

No code, prompts, chat, output, raw arguments, task text or identifiers,
requirements, preserved intent, repository or Git information, paths, file
names, machine or user names, hardware IDs, email, environment values, secrets,
exception text, stack traces, images, recordings or arbitrary strings are
part of the contract. The separate SALEM_USAGE diagnostic stream is never
forwarded. No account IDs or exact model names are sent. CLI and MCP operations can
contribute after consent. Recognized CI environments suppress collection.

## Public schema v1

A request carries an api_key and a batch array. Each item has an event name,
a random uuid for retry deduplication, the random distinct_id and properties.
All counters are nonnegative integers. Common properties are
telemetry_schema_version (1), salem_version (three numeric components),
os_family and architecture from the compiled target, transport (cli or mcp),
command_category (fixed operation name), execution_count (1 through 1,000,000),
success_count and failure_count (together equal execution_count), and the two
privacy switches above. Unknown operations and arbitrary properties are excluded.
The exact operation allowlist and validation rules live in src/telemetry/schema.rs.

| Event | Meaning and extra fields |
| --- | --- |
| command_executed | Accepted or failed instrumented operation. Includes command failures, not an internal crash detector. |
| task_completed | Successful manual verify receipt. Automated checks are separate commands. |
| stage_completed | Accepted handoff, excluding pending decisions. stage and optional measurements below. A failed verification or review counts as failure. Other accepted handoffs measure reporting, not correctness. |
| routing_recommended | Direct advice per stage. recommended_model_tier 0–5 (0 deterministic), optional recommended_reasoning_effort, execution_strategy (inline, delegate, deterministic), escalated boolean. Abstention is not a failed implementation. |
| review_completed | Independent delegated review verdicts, stage review. Failure means rejected. |
| task_replanned | Successful patch or revise operation, not unique replanned tasks. |
| parallel_wave_started | Assignment count parallel_task_count 1–256. No speedup or completion inferred. |
| intent_validation_completed | Accepted validation records. Failed or deviation outcomes count as failure. |
| migration_completed | Import and migration rollback outcomes. |

A host may supply a nonempty measurements object on a handoff. It is validated
and removed before journaling. Supply only real observations. Stage names are
research, planning, architecture, implementation, test_design, test_implementation,
verification, review, debugging, replanning and documentation. Optional
actual_model_tier and recommended_model_tier are 1–5. actual_reasoning_effort
and recommended_reasoning_effort use minimal, low, medium, high or xhigh.
Per observation, input_tokens, output_tokens, cached_input_tokens and
reasoning_tokens are each at most 100,000,000. Cached and reasoning portions
cannot exceed their reported totals. duration_ms is at most 604,800,000 and
retry_count at most 1,000. Unknown fields and invalid measurements fail validation.
Omitted data remains absent. Compatible buckets share dimensions and exactly
the same measured fields. Numeric measurements are summed.

Use sums of counts for rates. For mean tokens or durations, divide summed
measurements by summed execution_count for buckets with that measurement.
Never add cached tokens to input or reasoning tokens to output. No percentiles
from sums, no person-level analysis and no claim that these self-selected
observations establish savings. Ingestion dates can lag execution. No unique
task linkage, tokens per completed task, real update outcomes, crash reports,
parallel speedup or causal comparisons are available in schema v1.

## Storage, failures and abuse

The profile is under ~/.config/salem/telemetry on Linux,
~/Library/Application Support/salem/telemetry on macOS or
%LOCALAPPDATA%/salem/telemetry on Windows. Keep it outside repositories.
A file lock serializes atomic state replacement. Busy writers may drop
observations. An empty coordination lock may remain after disable.
Unreadable or invalid state fails closed. Disable to reset it.

At most 128 buckets and 256 KiB are persisted. Compatible events coalesce
for 15 minutes. Entries older than seven days are excluded on next use.
Eligible commands trigger a short-lived uploader when the oldest bucket is
15 minutes old or 32 buckets are queued. Batches carry at most 32 events.
There is no daemon or shutdown dependency. The installed system curl must
support HTTPS. Redirects are disabled. Connect and request limits are two
and five seconds. Only successful responses with JSON status 1 or `"Ok"` acknowledge a batch.
A frozen batch survives crashes and retries with unchanged UUIDs. Delivery
is best effort. Retry delays start at 60 seconds, double and add up to
30 seconds jitter. There are at most five attempts. Rate limiting waits
at least one hour and honors longer numeric Retry-After values.
No command waits for network delivery.

A public ingestion token can be copied. Attackers can submit forged events,
consume quota, or distort dashboards. Local validation does not authenticate
a remote sender. Monitor quotas and anomalous distributions. Use a separate
rate-limiting ingestion gateway if direct ingestion becomes unsuitable.
There is no paid service requirement or user-configurable destination.

## Expanded consent and public schema v2

Upgrade every binary sharing the profile first. Only explicit
`salem telemetry enable-execution` authorizes both basic and expanded
collection. Check `execution_enabled` with `salem telemetry status`.
Basic consent alone stays basic. To revoke both, erase local measurements
and prepare for rollback, run `salem telemetry disable` with the newer
binary. Older readers may reject expanded state. Enable basic again only
if desired. Nothing here grants permission through MCP.

The host supplies one final outcome via [CLI or MCP](GUIDE.md#execution-metrics-in-0140).
A random UUIDv4 receipt stays local for replay detection for 24 hours
from completion (1024 outstanding maximum). Never derive it from a task.
Completion must be after or at consent, within the retained UTC days and
less than 24 hours old. The receipt and exact completion time are excluded
from uploads. The profile holds daily sums, coverage and replay metadata.
`salem telemetry retention 7` sets local retention to seven UTC days
(range 1–30, default 14). Pruning happens on use. Shortening retention
does not change the upload queue or PostHog retention.

The execution_summary event uses telemetry_schema_version 2, installation
and delivery metadata, command_category execution, transport, OS family,
architecture and Salem version. Optional closed categories include
model_tier (0–5), effort, domain, pipeline, provider (local, openai,
anthropic, google, github, other or mixed), review and fidelity.
See [the allowlist and limits](src/telemetry/execution.rs).
Sum execution_count, success_count (accepted), failure_count (rejected), attempts,
retries, first_pass (accepted in one attempt), reworked (multiple attempts)
and available escaped_defects. Optional sums cover token categories from
v1, model_tokens (input plus output), duration_ms, review_ms, rework_ms,
orchestration_ms, premium_calls, provider_calls, escalations, cost_usd_micros,
cache_hits, cache_lookups, request_bytes and reply_bytes.

`salem telemetry report` shows retained aggregates. Divide first_pass
and reworked by all observed tasks. Context reuse divides hits by lookups.
Per accepted metrics charge all attempts including rejected work against
accepted tasks. Missing attempts' metrics invalidate that task's metric.
Check measured_tasks and measured_subtotals for partial coverage. Incomplete
totals and ratios with missing inputs or zero denominators are null.
Never combine v1 handoff and v2 execution sums. Outcomes are host attestations,
independent of Salem verification. Missing hosts and dropped submissions
can bias comparisons.
