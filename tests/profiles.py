"""Profile contracts, pinned evidence, drift and independent acceptance."""
import json
import shutil
import subprocess
import tempfile
from pathlib import Path

from design import Demo, exe


class Profiles(Demo):
    def __init__(self, root):
        self.root = Path(root)
        (self.root / 'app.py').write_text('pass')
        task = dict(id='A', phase='profile', objective='Deliver', steps=['build'],
                    requires=[], importance=2, difficulty=2, files=['app.py'],
                    acceptance='Contract satisfied')
        self.call('plan', revision=0, tasks=[task])
        self.pin = self.asset('baseline', body='approved contract')
        self.evidence = self.asset('measurement', body='test output')
        self.catalog = self.call('intentions', profile=dict(action='catalog'))['domains']
        self.checks = {
            'scope': dict(kind='exact', expected=['account', 'settings']),
            'terminology': dict(kind='exact', expected='Workspace'),
            'schema': dict(kind='exact', expected={'version': 2}),
            'monitoring': dict(kind='exact', expected='enabled'),
            'evaluation': dict(kind='review', criterion='Evaluation covers the agreed cases'),
            'timing': dict(kind='range', target=120, tolerance=10, unit='ms'),
            'visual': dict(kind='range', target=0, tolerance=0.01, unit='fraction'),
        }
        self.content = dict(scope=dict(kind='screen', id='home', tasks=['A']),
                            authority='owner', owner='owner', strength='locked',
                            property='contract', value='approved', objective='Deliver',
                            rationale='Preserve contract', method='profile_v1',
                            artifacts=[self.pin])
        self.obs = dict(producer='dev', target=0, evidence=self.evidence, observed={
            'scope': ['account', 'settings'], 'terminology': 'Workspace',
            'schema': {'version': 2}, 'monitoring': 'enabled',
            'evaluation': dict(approved=True, rationale='Cases reviewed independently'),
            'timing': dict(value=120, unit='ms'),
            'visual': dict(value=0, unit='fraction'),
        })

    def propose(self, domain, checks=None, **changes):
        return self.change('propose', content=self.content | dict(
            profile=dict(domain=domain, checks=self.checks if checks is None else checks)) | changes)

    def approve(self, target):
        self.change('approve', target=target, authorized=True)
        self.target = target
        self.obs['target'] = target

    def inspect_profile(self, **changes):
        return self.call('intentions', key='home', task='A',
                         profile=dict(observation=self.obs | changes))

    def validate(self, ok=True, actor='reviewer', outcome='passed', **changes):
        return self.change('validate', ok, actor=actor, method='profile_v1',
                           target=self.target, task='A', evidence='Checked contract',
                           outcome=outcome, observation=self.obs | changes,
                           **({'deviation': 'Approved variance requested'} if outcome == 'deviation' else {}))

    def report(self):
        rev = self.call('status')['revision']
        self.call('next', revision=rev)
        self.call('finish', revision=rev+1, steps=[dict(step=1, note='done')],
                  evidence='implemented', durable=True)


with tempfile.TemporaryDirectory() as root:
    d = Profiles(root)
    assert isinstance(d.catalog, dict) and len(d.catalog) == 41, d.catalog
    domain = next(iter(d.catalog))
    for profile in (
        dict(domain='not_a_domain', checks=d.checks),
        dict(domain=domain, checks={}),
        dict(domain=domain, checks={'timing': dict(kind='range', target=1, tolerance=-1, unit='ms')}),
        dict(domain=domain, checks={'timing': dict(kind='range', target=1, tolerance=1, unit='')}),
        dict(domain=domain, checks={'review': dict(kind='review', criterion='')}),
    ):
        d.change('propose', False, content=d.content | dict(profile=profile))
    d.change('propose', False, content=d.content | dict(
        profile=dict(domain=domain, checks=d.checks), artifacts=[]))
    # Every advertised domain accepts the same pinned, versioned contract.
    for domain in d.catalog:
        target = d.propose(domain)
        d.approve(target)
        result = d.inspect_profile()
        assert result['target'] == target and result['profile']['domain'] == domain
        assert result['ready'] and result['comparison']['passed'], (domain, result)
    # Approved references and comparisons survive a cold cache rebuild.
    shutil.rmtree(d.root / '.salem/cache', ignore_errors=True)
    result = d.inspect_profile()
    assert result['ready'] and result['comparison']['passed']
    assert result['references'][0]['blake3'] == d.pin['blake3']
    for key, value in dict(scope=['account'], terminology='Space', schema={'version': 1},
                           monitoring='disabled', evaluation=dict(approved=False, rationale='Cases missing'),
                           timing=dict(value=131, unit='ms'), visual=dict(value=0.02, unit='fraction')).items():
        comparison = d.inspect_profile(observed=d.obs['observed'] | {key: value})['comparison']
        assert not comparison['passed'] and key in comparison['failures'], (key, comparison)
    for key, value in dict(timing=dict(value=130, unit='ms'),
                           visual=dict(value=0.01, unit='fraction')).items():
        assert d.inspect_profile(observed=d.obs['observed'] | {key: value})['comparison']['passed']
    incomplete = dict(d.obs['observed'])
    del incomplete['timing']
    comparison = d.inspect_profile(observed=incomplete)['comparison']
    assert not comparison['passed'] and 'timing' in comparison['pending']
    d.report()
    d.validate(False, actor='dev')
    d.validate(False, producer=' dev ')
    d.validate(False, target=0)
    for outcome in ('passed', 'failed', 'deviation'):
        d.validate(False, outcome=outcome, unexpected=True)
        d.validate(False, outcome=outcome, observed=d.obs['observed'] | {'surprise': 1})
        d.validate(False, outcome=outcome, observed=d.obs['observed'] | {'timing': {'value': 'bad', 'unit': 'ms'}})
    d.validate(False, observed=incomplete)
    d.call('verify', False, id='A', revision=d.call('status')['revision'], evidence='missing review')
    for outcome in ('failed', 'deviation'):
        rev = d.validate(outcome=outcome, observed=incomplete)
        assert not d.call('intentions', task='A')['resolved']['passed']
        d.call('verify', False, id='A', revision=rev, evidence='incomplete review')
    rev = d.validate()
    assert d.call('intentions', task='A')['resolved']['passed']
    result = d.inspect_profile()
    for ref in result['references']:
        path = d.root / ref['path']
        original = path.read_bytes()
        path.write_bytes(b'tampered')
        assert not d.inspect_profile()['ready']
        assert not d.call('intentions', task='A')['resolved']['passed']
        d.call('verify', False, id='A', revision=rev, evidence='tampered baseline')
        path.write_bytes(original)
    # Evidence is independently pinned and is rechecked at verification time.
    evidence_result = d.call('artifacts', action='verify', id=d.evidence['id'], revision=d.evidence['revision'])
    path = d.root / evidence_result['path']
    original = path.read_bytes()
    path.write_bytes(b'tampered evidence')
    assert not d.call('intentions', task='A')['resolved']['passed']
    d.call('verify', False, id='A', revision=rev, evidence='tampered measurement')
    path.write_bytes(original)
    d.call('verify', id='A', revision=rev, evidence='independent checks')
    req = dict(jsonrpc='2.0', id=1, method='tools/call',
               params=dict(name='intentions', arguments=dict(key='home', task='A',
                           profile=dict(observation=d.obs))))
    response = subprocess.check_output([exe, 'mcp'], cwd=d.root, text=True,
                                       input=json.dumps(req)+'\n')
    assert json.loads(json.loads(response)['result']['content'][0]['text']) == d.inspect_profile()
    (d.root / 'app.py').write_text('changed after independent review')
    assert not d.call('intentions', task='A')['resolved']['passed']

with tempfile.TemporaryDirectory() as root:
    d = Profiles(root)
    target = d.propose(next(iter(d.catalog)))
    d.approve(target)
    d.report()
    rev = d.call('status')['revision']
    d.change('except', False, actor='other', target=target, task='A', authorized=True,
             evidence='unauthorized', expires=rev+3)
    d.change('except', target=target, task='A', authorized=True,
             evidence='owner accepts temporary variance', expires=rev+3)
    assert d.call('intentions', task='A')['resolved']['passed']
    d.change('discuss')
    d.change('discuss')
    assert not d.call('intentions', task='A')['resolved']['passed']

print('All profile domains, drift, evidence, review, expiry and MCP passed')
