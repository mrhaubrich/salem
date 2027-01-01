"""Historical routing calibration remains local, bounded and reversible."""
import copy
import json
import os
from pathlib import Path
import subprocess
import tempfile

exe = Path(__file__).resolve().parents[1] / (
    'target/debug/salem.exe' if os.name == 'nt' else 'target/debug/salem')
NOW = 1_800_000_000
models = [
    dict(id='baseline', version='v1', tier=2, available=True, reasoning=['low'],
         relative_cost=1, relative_latency=1),
    dict(id='z-alternative', version='v2', tier=2, available=True, reasoning=['low'],
         relative_cost=1, relative_latency=1),
]
request = dict(task=dict(difficulty=2, domain='backend', routing={
    'implementation': dict(tier=2, reasoning='low')}),
    role='implementation', catalog=dict(availability='current', models=models))


def observation(model, **changes):
    record = dict(observed_at=NOW, role='implementation', model=model['id'],
                  model_version=model['version'], domain='backend', effort='low',
                  attempts=1, total_cost_micros=100 if model['id']=='baseline' else 20,
                  accepted=True, quality_bps=9500)
    record.update(changes)
    return record


def calibrated(history=None):
    args = copy.deepcopy(request)
    rows = history if history is not None else [observation(m) for m in models for _ in range(20)]
    args['calibration'] = dict(as_of=NOW, history=[dict(row, receipt=f'receipt-{i}')
                                                for i, row in enumerate(rows)])
    return args


with tempfile.TemporaryDirectory() as root:
    def cli(args, error=False):
        p = subprocess.run([exe, 'advise', '--json'], input=json.dumps(args), text=True,
                           cwd=root, capture_output=True)
        assert bool(p.returncode) == error, (args, p.stdout, p.stderr)
        if not error:
            return json.loads(p.stdout)

    baseline = cli(request)
    assert baseline['model'] == 'baseline', baseline
    changed = cli(calibrated())
    assert changed['model'] == 'z-alternative' and changed['reason'] == 'historical_calibration', changed
    evidence = changed['calibration']
    assert evidence['domain'] == 'backend' and evidence['as_of'] == NOW
    assert evidence['policy_version'] == 1
    for key, model in [('baseline', 'baseline'), ('selected', 'z-alternative')]:
        entry = evidence[key]
        assert entry['model'] == model and entry['effort'] == 'low'
        assert entry['samples'] == 20 and entry['accepted'] == 20
        assert entry['recent_samples'] == 20 and entry['retries'] == 0
    assert evidence['baseline']['expected_cost_per_accepted_micros'] == 100
    assert evidence['selected']['expected_cost_per_accepted_micros'] == 20
    assert cli(request) == baseline

    for edits in [dict(observed_at=1), dict(observed_at=NOW+1),
                  dict(observed_at=NOW-31*86400), dict(model_version='other'),
                  dict(domain='frontend'), dict(role='review'), dict(effort='high'),
                  dict(quality_bps=1000), dict(accepted=False),
                  dict(total_cost_micros=5000), dict(attempts=2)]:
        history = ([observation(models[0]) for _ in range(20)] +
                   [observation(models[1], **edits) for _ in range(20)])
        result = cli(calibrated(history))
        assert result['model'] == 'baseline', (edits, result)
    history = ([observation(models[0]) for _ in range(20)] +
               [observation(models[1]) for _ in range(19)])
    assert cli(calibrated(history))['model'] == 'baseline'
    # Failed attempts contribute their cost to the accepted-result ratio.
    history = ([observation(models[0]) for _ in range(20)] +
               [observation(models[1], accepted=i < 10, total_cost_micros=100)
                for i in range(20)])
    assert cli(calibrated(history))['model'] == 'baseline'

    for flag in ['paid', 'requires_approval']:
        args = calibrated()
        args['catalog']['models'][1][flag] = True
        assert cli(args)['model'] == 'baseline'
    for setting in ['override', 'preferences']:
        args = calibrated()
        args[setting] = dict(model='baseline')
        assert cli(args)['model'] == 'baseline'
    for changes in [dict(tier=1), dict(tier=3), dict(relative_cost=3),
                    dict(relative_latency=3), dict(available=False), dict(version='new')]:
        args = calibrated()
        args['catalog']['models'][1].update(changes)
        assert cli(args)['model'] == 'baseline', changes
    args = calibrated()
    args['runtime'] = dict(switching=False, current_model='baseline')
    assert cli(args)['model'] == 'baseline'
    for changes in [dict(risk=5), dict(uncertainty=5)]:
        args = calibrated()
        args['task'].update(changes)
        plain = copy.deepcopy(args)
        del plain['calibration']
        assert cli(args) == cli(plain)
    args = calibrated()
    args['failures'] = dict(implementation=1)
    plain = copy.deepcopy(args)
    del plain['calibration']
    assert cli(args) == cli(plain)

    for changes in [dict(attempts=0), dict(attempts=33), dict(accepted=20),
                    dict(quality_bps=10001), dict(total_cost_micros=-1),
                    dict(effort='unknown'), dict(model_version='')]:
        cli(calibrated([observation(models[1], **changes)]), error=True)
    duplicate = calibrated()
    duplicate['calibration']['history'][1]['receipt'] = 'receipt-0'
    cli(duplicate, error=True)
    for cal in [None, {}, dict(as_of=NOW, history='bad'),
                dict(as_of=NOW, history=[observation(models[0])]*1025)]:
        args = copy.deepcopy(request)
        args['calibration'] = cal
        cli(args, error=True)

    # Equal skill ratings must not hide a higher catalog tier.
    args = calibrated()
    for model in args['catalog']['models']:
        model['ratings'] = dict(coding=2)
    args['catalog']['models'][1]['tier'] = 3
    assert cli(args)['model'] == 'baseline'

    # With no explicit effort, a supported lower effort may be calibrated.
    args = calibrated()
    del args['task']['routing']['implementation']['reasoning']
    args['catalog']['models'][0]['reasoning'] = ['high']
    args['catalog']['models'][1]['reasoning'] = ['medium']
    for row in args['calibration']['history']:
        row['effort'] = 'high' if row['model'] == 'baseline' else 'medium'
    result = cli(args)
    assert result['model'] == 'z-alternative' and result['reasoning'] == 'medium', result
    args['task']['routing']['implementation']['reasoning'] = 'high'
    assert cli(args)['model'] == 'baseline'

    req = dict(jsonrpc='2.0', id=1, method='tools/call',
               params=dict(name='advise', arguments=calibrated()))
    output = subprocess.check_output([exe, 'mcp'], input=json.dumps(req)+'\n',
                                     cwd=root, text=True, timeout=10)
    reply = json.loads(output)['result']
    assert not reply['isError'], reply
    assert json.loads(reply['content'][0]['text']) == changed
    assert not list(Path(root).iterdir())
print('Historical calibration, eligibility, rollback and MCP parity passed')

# Enrichment uses the classified domain without writing history or changing task tiers.
with tempfile.TemporaryDirectory() as root:
    def call(op, **args):
        return json.loads(subprocess.check_output([exe, op, '--json'], cwd=root,
                          text=True, input=json.dumps(args)))

    task = dict(id='A', phase='one', steps=['edit'], requires=[], objective='edit',
                acceptance='checked', importance=3, difficulty=2,
                routing={'implementation': {'tier': 2, 'reasoning': 'low'}})
    call('plan', revision=0, tasks=[task])
    before = call('export-plan')
    pre = call('preflight', id='A')
    domain = pre['classification']['signals']['domain']
    history = [dict(observation(m, domain=domain), receipt=f'r-{i}-{j}')
               for i, m in enumerate(models) for j in range(20)]
    options = dict(catalog=copy.deepcopy(request['catalog']),
                   calibration=dict(as_of=NOW, history=history))
    enriched = call('preflight', id='A', **options)
    impl = enriched['routing']['roles']['implementation']
    assert impl['model'] == 'z-alternative' and impl['calibration']['domain'] == domain, impl
    assert impl['tier'] == 2
    recalc = call('recalculate', **options)
    row = recalc['tasks']['A']
    assert row['classification']['signals']['domain'] == domain
    assert row['roles']['implementation'] == impl
    assert recalc['dry_run'] and not recalc['dispatch']
    assert call('export-plan') == before and call('status')['revision'] == 1
print('Calibrated preflight and recalculation remain read-only')
