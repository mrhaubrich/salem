"""Offline routing and trusted-check workload. Run from a trusted checkout only."""
import argparse
import json
import os
from pathlib import Path
import random
import shutil
import statistics
import subprocess
import sys
import tempfile
import time

repo = Path(__file__).resolve().parents[1]
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('binary', type=Path, nargs='?', default=repo/'target/release/salem')
binary = parser.parse_args().binary.resolve(strict=True)
seed = json.loads((repo/'development.json').read_text())
suites = {'T18_setup': 'tests/self_host.py', 'T14_context': 'tests/context.py',
          'T23_reconcile': 'tests/migration.py'}
fixture = 'tests/fixtures/migration-v1.json'
profiles = ('default', 'shortest', 'critical')
randomizer = random.Random(26)
routes = {}
samples = {}
failures = []
verified = 0
if not __debug__:
    raise SystemExit('This workload requires Python assertions')


def call(op, metric=None, **args):
    start = time.perf_counter()
    response = subprocess.check_output([binary, op, '--json'], cwd=root, env=env,
                                       input=json.dumps(args), text=True, timeout=90)
    if metric:
        samples.setdefault(metric, []).append((time.perf_counter()-start)*1000)
    return json.loads(response)


for trial in range(5):
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()/'project'
        root.mkdir()
        trust = root.parent/'checks.json'
        env = {k: os.environ[k] for k in ('PATH', 'LANG') if k in os.environ}
        env.update(SALEM_TRUST=str(trust), HOME=str(root.parent), TMPDIR=str(root.parent))
        local = root/'target/debug/salem'
        local.parent.mkdir(parents=True)
        shutil.copy(binary, local)
        checks = {}
        for task in seed['tasks']:
            key = task['id']
            if key in suites:
                inputs = ['target/debug/salem'] + ([fixture] if key == 'T23_reconcile' else [])
                checks[key] = dict(argv=[sys.executable, suites[key]], timeout_seconds=60,
                                   inputs=inputs)
                for name in task['files'] + ([fixture] if key == 'T23_reconcile' else []):
                    target = root/name
                    target.parent.mkdir(parents=True, exist_ok=True)
                    shutil.copy(repo/name, target)
        trust.write_text(json.dumps(dict(workspace=str(root), checks=checks)))
        tasks = [t | {'check': t['id']} if t['id'] in checks else t for t in seed['tasks']]
        state = call('plan', 'plan', **(seed | {'tasks': tasks}))
        for profile in randomizer.sample(profiles, len(profiles)):
            batch = call('batch', 'batch.'+profile, profile=profile)
            assert batch['preview'] and len(set(batch['ids'])) == 4
            assert set(batch['ids']) <= set(state['ready'])
            assert set(batch['tiers']) == set(batch['ids'])
            assert routes.setdefault(profile, batch['tiers']) == batch['tiers']
        assert call('status')['revision'] == 1
        # Keep verifier order independent from the advisory routing previews.
        for key in randomizer.sample(list(suites), len(suites)):
            start = time.perf_counter()
            worker = dict(worker='offline', id=key)
            state = call('claim', revision=state['revision'], lease_seconds=900, **worker)
            for step in range(1, len(call('context', id=key)['steps'])+1):
                state = call('checkpoint', revision=state['revision'], step=step,
                             note='Offline evaluation fixture', **worker)
            state = call('complete', revision=state['revision'], evidence='Exercise verifier', **worker)
            assert state['states'][key] == 'reported'
            if key == 'T23_reconcile':
                (root/fixture).write_text('{')
                state = call('check', 'injected_failure', id=key, revision=state['revision'])
                assert state['states'][key] == 'reported'
                failed = call('context', id=key)['last_check']
                assert failed['unchanged'] and failed['code'] == 1 and not failed['passed']
                assert state['states']['T24_mapping'] == 'pending' and 'T24_mapping' not in state['ready']
                shutil.copy(repo/fixture, root/fixture)
            state = call('check', 'check.'+key, id=key, revision=state['revision'])
            if state['states'][key] != 'verified':
                failures.append([trial, key])
            else:
                verified += 1
            samples.setdefault('workflow.'+key, []).append((time.perf_counter()-start)*1000)
        shutil.rmtree(root/'.salem/cache')
        assert call('audit')['stale'] == []
        assert call('status')['states'] == state['states']

summary = {}
for metric, series in samples.items():
    summary[metric] = dict(n=len(series), median_ms=round(statistics.median(series), 2),
                           total_ms=round(sum(series), 2))
elapsed = sum(sum(v) for k, v in samples.items() if k.startswith('workflow.'))
print(json.dumps(dict(routes=routes, timings=summary, injected_failures=len(samples['injected_failure']),
                      retries=len(samples['injected_failure']),
                      unexpected_failures=failures, verified=verified, paid_calls=0,
                      model_tokens=None, local_cost_usd=None,
                      workflow_ms_per_verified=round(elapsed/verified, 2) if verified else None),
                 indent=2, sort_keys=True))
assert verified == 15 and not failures
