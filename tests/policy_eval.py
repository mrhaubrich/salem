"""Offline policy evaluation, replay authorization and immutable guard bounds."""
import copy
import json
from pathlib import Path
import os
import subprocess
import tempfile

exe = Path(__file__).resolve().parents[1] / ('target/debug/salem.exe' if os.name == 'nt' else 'target/debug/salem')
bounds = dict(contract='contract-1', approved_intent='intent-1',
              mandatory_steps=['implementation', 'review', 'verification'],
              permissions=['read', 'write'], cost_ceiling_micros=100000,
              credits_ceiling=10, concurrency_ceiling=2)
baseline = dict(version=1, bounds=bounds, optional_steps=['research'],
                provider_calls=4, compression='none', reuse=False, context_tokens=4000,
                reasoning=dict(implementation='medium', review='high', research='low'))
candidate = copy.deepcopy(baseline)
candidate.update(version=2, optional_steps=[], provider_calls=2, compression='compact',
                 reuse=True, context_tokens=2000)
trial = dict(accepted=True, checks_passed=True, intent_passed=True, cost_micros=100,
             retries=1, provider_calls=4, context_tokens=4000, cache_hits=0, duration_ms=100)
improved = dict(trial, cost_micros=50, retries=0, provider_calls=2,
                context_tokens=2000, cache_hits=1, duration_ms=80)
request = dict(action='compare', baseline=baseline, candidate=candidate,
               pairs=[dict(case=f'case-{i}', baseline=copy.deepcopy(trial),
                           candidate=copy.deepcopy(improved)) for i in range(10)])


with tempfile.TemporaryDirectory() as root:
    def cli(report, error=False):
        p = subprocess.run([exe, 'policy-evaluate', '--json'], input=json.dumps(report),
                           cwd=root, capture_output=True, text=True)
        assert bool(p.returncode) == error, (report, p.stdout, p.stderr)
        if not error:
            return json.loads(p.stdout)

    result = cli(request)
    assert result['reason'] == 'eligible_for_review' and result['eligible_for_review']
    assert result['selected'] is None and not result['dispatch'] and not result['persisted']
    assert result['requires_host_enforcement'] and result['quality_regressions'] == 0
    assert result['baseline']['accepted'] == result['candidate']['accepted'] == 10
    assert result['candidate']['per_accepted']['cost_micros'] == 50
    digest = result['proposal']
    reordered = copy.deepcopy(request)
    reordered['pairs'].reverse()
    assert cli(reordered)['proposal'] == digest

    replay = dict(request, action='replay', proposal=digest, approved=True)
    assert cli(replay)['selected'] == candidate
    assert cli(dict(request, action='revert', proposal=digest))['selected'] == baseline
    for bad in [dict(replay, approved=False), dict(replay, proposal='wrong'),
                dict(request, action='replay'), dict(request, action='revert'),
                dict(request, approved=True), dict(request, action='unknown')]:
        cli(bad, error=True)
    tampered = copy.deepcopy(replay)
    tampered['pairs'][0]['candidate']['cost_micros'] += 1
    cli(tampered, error=True)

    sparse = copy.deepcopy(request)
    sparse['pairs'].pop()
    assert cli(sparse)['reason'] == 'insufficient_evidence'
    cli(dict(sparse, action='replay', proposal=cli(sparse)['proposal'], approved=True), error=True)
    duplicate = copy.deepcopy(request)
    duplicate['pairs'][1]['case'] = duplicate['pairs'][0]['case']
    cli(duplicate, error=True)

    for key in ['accepted', 'checks_passed', 'intent_passed']:
        bad = copy.deepcopy(request)
        bad['pairs'][0]['candidate'][key] = False
        # Acceptance requires passing checks and intent.
        if key != 'accepted':
            bad['pairs'][0]['candidate']['accepted'] = False
        # Keep 10 accepted on both sides so the quality guard is reached.
        extra = copy.deepcopy(request['pairs'][0])
        extra['case'] = 'extra'
        bad['pairs'].append(extra)
        r = cli(bad)
        assert r['reason'] == 'quality_regression' and r['quality_regressions'] == 1, r

    for metric in ['cost_micros', 'retries']:
        bad = copy.deepcopy(request)
        for pair in bad['pairs']:
            pair['candidate'][metric] = pair['baseline'][metric] + 1
        assert cli(bad)['reason'] == 'cost_or_retry_regression'
    same = copy.deepcopy(request)
    for pair in same['pairs']:
        pair['candidate'] = copy.deepcopy(pair['baseline'])
    assert cli(same)['reason'] == 'no_measured_improvement'

    for key, value in [('contract', 'other'), ('approved_intent', 'other'),
                       ('mandatory_steps', ['implementation', 'verification']),
                       ('permissions', ['read', 'write', 'network']),
                       ('cost_ceiling_micros', None), ('credits_ceiling', 11),
                       ('concurrency_ceiling', 3)]:
        bad = copy.deepcopy(request)
        bad['candidate']['bounds'][key] = value
        cli(bad, error=True)
    for edit in ['reasoning', 'version', 'optional', 'trial']:
        bad = copy.deepcopy(request)
        if edit == 'reasoning':
            bad['candidate']['reasoning']['review'] = 'low'
        elif edit == 'version':
            bad['candidate']['version'] = 4
        elif edit == 'optional':
            bad['candidate']['optional_steps'] = ['review']
        else:
            bad['pairs'][0]['candidate']['cost_micros'] = -1
        cli(bad, error=True)

    req = dict(jsonrpc='2.0', id=1, method='tools/call',
               params=dict(name='policy-evaluate', arguments=dict(report=request)))
    output = subprocess.check_output([exe, 'mcp'], input=json.dumps(req)+'\n',
                                     cwd=root, text=True, timeout=10)
    reply = json.loads(output)['result']
    assert not reply['isError'], reply
    assert json.loads(reply['content'][0]['text']) == result
    assert not list(Path(root).iterdir())
print('Offline policy comparison, replay, guard bounds and MCP parity passed')
