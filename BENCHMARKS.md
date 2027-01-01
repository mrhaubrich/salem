# Evidence plan
Seed synthetic repositories with 100, 1,000 and 10,000 leaves, chains, broad fan-out, diamonds, conflicts and an interrupted operation. Capture hardware, OS, toolchain, client, model, revision and seed. Measure cold rebuild separately. For warm runs use 10 warmups and 100 samples. Report p50/p95 and peak memory. Initial p95 targets on the documented 1,000-leaf reference workload are startup under 50 ms, indexed lookup under 10 ms, scheduling under 20 ms and context compilation under 100 ms. Exclude model and verification command time from those timings. Also measure full user-visible duration.

Use fixed greenfield, existing-project and migration fixtures. Compare plain Codex, Markdown plans, compact JSON, adaptive TOON and strong-planner/small-executor runs. Hold acceptance tests and revision fixed, randomize run order and repeat at least five times within an approved budget. Report planning, cached and fresh inputs, output, retries, human interventions, first-pass success, false completion, recovery and total cost per verified task. Keep unsuccessful attempts in cost totals. Label missing token telemetry unknown or estimated. Enable optimization defaults only with measured gains and no correctness regression. No paid evaluation without authorization.

T14 acceptance for process-local symbol reuse. Identical bytes and language reuse declaration ranges across symbol requests. Changed bytes or language force fresh parsing. Preserve file labels, order, size limits and unresolved errors. Policy checks always parse independently. Bound retained ranges and file count.

Run `python3 tests/symbol_benchmark.py` after a debug build. On Linux with Rust 1.100.1, the T14 pass based on 5f2362f measured 17.497/20.402 ms p50/p95 with changing comments and 0.990/1.218 ms with unchanged bytes. Each series used 10 warmups and 100 timed MCP calls for one generated Python file with 1,000 declarations. File writes are outside timing. This synthetic comparison covers cache misses and hits only.

T3 T4 T26 streaming replay acceptance. Hash every journal byte before trusting a cached prefix. Preserve cold, partial and full snapshot results, including valid byte-level rewrites, stale snapshots beyond the journal end and subsequent appends. Reject gaps, symlinks and corrupted prefix or tail events. Avoid retaining event payloads across iterations. Compare isolated peak RSS on identical padded journals.

Run `python3 tests/journal_benchmark.py /path/to/baseline target/debug/salem` on Linux. A single paired debug run against f392034 measured peak RSS of 73.09 versus 8.00 MiB with a matching snapshot and 72.70 versus 8.60 MiB without one. Each status call ran in a fresh process. The 67-event journal includes 66 MiB of JSON whitespace to isolate payload retention from growth in projected state. This is a memory stress fixture, not a production latency estimate.

T5 T9 T26 acceptance. Match the SQLite eligibility and immediate unlock counts for mixed task states, including multiple unmet prerequisites. Preserve ranking, saved-choice validation, simulation and ready order across global, strict and adaptive policies. Compare full simulation output and queue latency against 98990ef.
Measurement clarification. Queue paginates tasks without invoking the scheduler. Keep its smoke test and measure simulate directly to exercise ranking.

Run `python3 tests/scheduler_benchmark.py /path/to/98990ef/salem` after a debug build. Full CLI simulation matched byte for byte on 60-task global and strict plans and a 1,000-task adaptive plan. Adaptive median/p95 elapsed time fell from 89.16/118.58 ms to 40.72/59.30 ms in a local Linux run (10 warmups, 100 samples per binary, alternating order, some concurrent test activity). Includes process startup, snapshot loading and output. This does not isolate scheduler time.

Run `cargo build --release --locked` and `python3 tests/wave_benchmark.py`. The local Linux release CLI scheduled 1,000 tasks with 20 exclusive resources over 50 waves in 81.16 ms median (two warmups and ten timed calls). Every sample checked dependency order, resource uniqueness and complete coverage. The timer includes process startup and response transfer and excludes Python verification.

## T5 scale measurements

Run these commands on Linux to benchmark the current checkout. Both scripts use temporary directories and leave the project journal untouched.

```sh
cargo build --locked --release
python3 tests/journal_benchmark.py --scale target/release/salem
python3 tests/symbol_benchmark.py --scale target/release/salem
```

The baseline used the existing Linux x86-64 release binary (SHA-256 `8d98d338f8aedc4b03b34192c9db72f8e07b01902170260e5df0d80b38e66d17`) and fixtures from 28b960d on an AMD EPYC 9V74 host running Linux 6.18.64. Other builds ran concurrently. Each series discarded 10 warmups and timed 100 requests. These measurements cover application cache state with the OS page cache intact.

| Workload | p50 ms | p95 ms | Peak MiB |
| --- | ---: | ---: | ---: |
| Status with snapshot | 7.334 | 9.994 | 10.25 |
| Status after snapshot deletion | 8.922 | 15.419 | 10.25 |
| MCP with every file changed | 86.328 | 163.932 | 18.80 |
| MCP with unchanged files | 8.668 | 11.992 | 15.45 |

The journal fixture extends one task in Salem's 22-task plan to 1,024 checkpoints. The plan, claim and checkpoints create 1,026 events. Each fresh CLI process must reproduce the entire expected status, including the same lease. Timing includes startup and output. Linux child peak RSS includes any inherited launcher footprint before execution.

The symbol fixture combines 19 Salem Rust files and ten generated Python modules with 1,000 functions each. Each series uses its own MCP process. Every response must return the Rust declaration and ten Python matches with correct file order, lines and current return values. Timing excludes source writes and Python assertions. Peak RSS uses Linux VmHWM. Forced misses measure index rebuilding inside a running server. Neither this mixed workload nor the journal fixture establishes performance on the separate 1,000-leaf reference plan.

## T26 offline routing and verification

From a trusted checkout, run `cargo build --locked --release` and `python3 tests/evaluation.py target/release/salem`. The script executes three fixed local regression suites in temporary copies. It never reads the live task journal or invokes a model. Five independent trials shuffle profile and verifier order using seed 26. Each starts with the 22-task development plan and attaches trusted checks to three tasks. The profile previews are advisory. The same three tasks run independently of those recommendations so each check has five samples.

On Linux x86-64, AMD EPYC 9V74, using the 7bad3f3 release build, median plan creation took 14.21 ms. Median four-task previews took 2.76 ms for default, 2.56 ms for shortest and 2.26 ms for critical. All 15 previews selected three review tasks and one medium task. Critical chose T11_inputs in place of T18_setup. Concurrent build activity and the small sample size limit comparisons.

| Suite | First attempt passed | Successful check median | Claim through verification median |
| --- | ---: | ---: | ---: |
| Setup and recovery | 5/5 | 138.90 ms | 181.55 ms |
| Context budgets | 5/5 | 1126.43 ms | 1175.30 ms |
| Migration with injected failure | 0/5 | 258.16 ms | 383.84 ms |

Each migration trial first supplied malformed fixture JSON. All five checks exited with code 1, left the task reported and kept its dependent unavailable. Restoring the fixture recovered all five on one retry each. The unsuccessful calls consumed 382.60 ms total. No unexpected failures, false approvals or manual recoveries occurred. All 15 verifications survived journal-only replay and audit.

Claim through verification averaged 613.75 ms per verified task, including failed attempts and retries. This covers CLI startup, context, fixture checkpoints and trusted checks. It excludes setup, planning, previews, final replay and implementation time. The evaluation made zero paid calls and incurred zero model fees. Local computing cost, model token counts, cache savings, implementation quality and cost per model tier remain unknown. The experiment supports no change to default model routing.

## v0.20.0 efficiency validation

Build with `cargo build --locked`. Run
`python3 tests/efficiency_matrix.py --revision COMMIT --binary target/debug/salem`.
The fixture pins ten categories, edits and acceptance checks. Five repetitions
are shuffled with a recorded seed. Each trial uses a fresh temporary workspace.
The unaided mode applies the same deterministic edit and check directly.
Pipeline adds planning, claim and preflight; packets adds role context; guard
also reads guard status. These are local orchestration smoke workloads, with
no agent, provider, visual rendering or real security audit. The UI fixture
checks a layout contract only. The edit is fixed, so this does not measure
agent implementation quality. Timing includes process startup and verification.
Use a release binary for performance comparisons and record its hash.

For real comparisons, collect equivalent host-attested trials on pinned
revisions for plain agents, v0.6, adaptive pipeline, providers, packets,
budgets, learned routing, full stack and comparable competitors when available.
Keep acceptance checks and budgets fixed. Include failed attempts and retries,
randomize order, and record model versions, environment and fidelity evidence
separately. Supply the measured trials to `salem benchmark-report --json`
or advanced MCP `benchmark-report` with a `report` object. The request has
`revision`, `fixture`, `baseline` and `trials`. Each trial has `case`,
`repeat`, `variant`, `accepted`, optional `fidelity` and a `metrics` map.
All variants must have identical case/repeat pairs. Supported metric names
are elapsed_ms, orchestration_ms, verification_ms, input_tokens,
cached_input_tokens, output_tokens, reasoning_tokens, cost_usd_micros, retries
and interventions. Omit unmeasured metrics. Totals and per-accepted values
require complete coverage, including failed runs. Median and p95 describe
only measured observations. Reports do not establish provenance or authorize
automatic policy changes.

The local synthetic run used five repeats per case and mode. All 200 checks
passed. Median elapsed times in milliseconds were 21.64 unaided, 55.19
pipeline, 66.05 packets and 71.52 with guard status. These debug-build
measurements show overhead for this small workload. Model tokens, costs,
actual provider latency and visual fidelity were unmeasured. No production
savings or default routing change is established.

## 1.1 budget rehearsal

After a locked build run `python3 tests/budget_e2e.py`. It pairs legacy and
guided CLI/MCP sessions for an algorithm, a routine edit and a blocked reviewer.
Timing includes fresh process startup and assertions. The fixture does not call
models or estimate model quality, cost, rework or tokens. Use benchmark-report
with actual host measurements covering planning, execution and unsuccessful
attempts before drawing conclusions about savings.
