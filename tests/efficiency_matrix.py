"""Measure deterministic local orchestration overhead on pinned synthetic edits."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import random
import statistics
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[1]
MODES = ('unaided', 'pipeline', 'packets', 'guard')
METRICS = ('elapsed_ms', 'orchestration_ms', 'verification_ms', 'model_tokens', 'cost_usd_micros')


def summarize(rows):
    result = {}
    for mode in sorted({r['mode'] for r in rows}):
        group = [r for r in rows if r['mode'] == mode]
        accepted = sum(r['accepted'] for r in group)
        metrics = {}
        for metric in METRICS:
            values = [r[metric] for r in group if r.get(metric) is not None]
            ordered = sorted(values)
            metrics[metric] = dict(measured=len(values), total=sum(values) if values else None,
                median=statistics.median(values) if values else None,
                p95=ordered[(95*len(ordered)+99)//100-1] if values else None,
                per_accepted=sum(values)/accepted if len(values)==len(group) and accepted else None)
        result[mode] = dict(runs=len(group), accepted=accepted, failed=len(group)-accepted,
                            metrics=metrics)
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, default=ROOT/'target/debug/salem')
    parser.add_argument('--repeats', type=int, default=5)
    parser.add_argument('--seed', type=int, default=20)
    parser.add_argument('--revision', required=True, help='Pinned source revision for this run')
    args = parser.parse_args()
    if not 1 <= args.repeats <= 100 or not __debug__:
        parser.error('repeats must be 1..100 and assertions must be enabled')
    binary = args.binary.resolve(strict=True)
    data = (ROOT/'benchmarks/efficiency-cases.json').read_bytes()
    cases = json.loads(data)['cases']
    rng = random.Random(args.seed)
    rows = []
    env = {k:v for k,v in os.environ.items() if k in ('PATH','LANG','SYSTEMROOT')}
    env['CI'] = '1'
    for trial in range(args.repeats):
        jobs = [(case, mode) for case in cases for mode in MODES]
        rng.shuffle(jobs)
        for case, mode in jobs:
            with tempfile.TemporaryDirectory() as temp:
                root = Path(temp)
                env['HOME'] = temp
                (root/'subject.py').write_text(case['before'])
                def call(command, **payload):
                    out = subprocess.check_output([binary, command, '--json'], cwd=root, env=env,
                        input=json.dumps(payload), text=True, timeout=60)
                    return json.loads(out)
                start = time.perf_counter()
                if mode != 'unaided':
                    task = dict(id='A', phase='bench', objective=case['id'],
                        acceptance='Fixture check passes', steps=['apply'], files=['subject.py'],
                        importance=2, difficulty=2, requires=[])
                    call('plan', revision=0, tasks=[task])
                    call('claim', revision=1, id='A', worker='bench', lease_seconds=600)
                    if mode in ('pipeline','packets','guard'):
                        call('preflight', id='A')
                    if mode in ('packets','guard'):
                        call('context', id='A', role='implementation')
                    if mode == 'guard':
                        call('guard', action='status')
                (root/'subject.py').write_text(case['after'])
                verify_start = time.perf_counter()
                check = subprocess.run([sys.executable, '-c', 'from subject import *; '+case['check']],
                    cwd=root, env=env, capture_output=True, timeout=30)
                verify_end = time.perf_counter()
                accepted = check.returncode == 0
                if mode != 'unaided':
                    call('finish', revision=2, id='A', worker='bench',
                         steps=[dict(step=1,note='Applied deterministic fixture')], evidence='Fixture check')
                    if accepted:
                        call('verify', revision=3, id='A', evidence='Independent fixture subprocess passed')
                end = time.perf_counter()
                elapsed = (end-start)*1000
                verification = (verify_end-verify_start)*1000
                rows.append(dict(case=case['id'], mode=mode, trial=trial, accepted=accepted,
                    elapsed_ms=elapsed, verification_ms=verification,
                    orchestration_ms=elapsed-verification, model_tokens=None, cost_usd_micros=None))
    print(json.dumps(dict(schema=1, revision=args.revision, seed=args.seed, repeats=args.repeats,
        fixture_sha256=hashlib.sha256(data).hexdigest(), binary_sha256=hashlib.sha256(binary.read_bytes()).hexdigest(),
        platform=platform.platform(), python=platform.python_version(), processor=platform.processor(),
        scope='deterministic edits and local CLI; guard status only; no model or provider calls',
        summary=summarize(rows), trials=rows), indent=2, sort_keys=True))


if __name__ == '__main__':
    main()
