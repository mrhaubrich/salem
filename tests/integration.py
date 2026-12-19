"""Worker outputs must pass their combined check before releasing dependents."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

exe = Path(__file__).resolve().parents[1] / 'target/debug/salem'


def call(op, fail=False, **args):
    p = subprocess.run([exe, op, '--json'], cwd=root, env=env, text=True,
                       input=json.dumps(args), capture_output=True)
    assert (p.returncode != 0) == fail, (op, p.stderr, p.stdout[:200])
    if not fail:
        return json.loads(p.stdout)


def task(name, **fields):
    return dict(id=name, phase='one', steps=['implement'], objective=name,
                requires=[], importance=3, difficulty=2, acceptance='works',
                files=[name]) | fields


def unchanged(state, expected):
    rev = state['revision']
    shutil.rmtree(root / '.salem/cache', ignore_errors=True)
    assert call('check', id='P', revision=rev) == state
    assert log.read_text() == expected
    assert len(list((root / '.salem/events').glob('*.json'))) == rev


with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp) / 'repo'
    root.mkdir()
    profile = Path(tmp) / 'trust'
    env = os.environ | {'SALEM_TRUST': str(profile)}
    log = root / 'invocations'
    external = Path(tmp) / 'fixture'
    external.write_text('one')
    for name in 'AB':
        (root / name).write_text(name)
    (root / 'P').write_text('BA')
    command = """from pathlib import Path
with Path('invocations').open('a') as f:
    f.write('x')
assert Path('A').read_text() + Path('B').read_text() == Path('P').read_text()
"""
    checks = dict(unit=dict(argv=[sys.executable, '-c', 'pass'], timeout_seconds=3,
                            inputs=[str(external)]),
                  combined=dict(argv=[sys.executable, '-c', command], timeout_seconds=3,
                                deterministic=True))
    profile.write_text(json.dumps(dict(workspace=str(root), checks=checks)))
    call('plan', revision=0, tasks=[task('A', parent='P', check='unit'), task('B', parent='P'),
                                  task('P', check='combined'), task('D', requires=['P'])])
    for i, key in enumerate('AB'):
        call('claim', id=key, worker=key, revision=1+i, lease_seconds=60)
    for i, key in enumerate('AB'):
        call('checkpoint', id=key, worker=key, revision=3+i*2, step=1, note='tested')
        call('complete', id=key, worker=key, revision=4+i*2, evidence='done')
    call('check', revision=7, id='A')
    assert call('verify', revision=8, id='B', evidence='reviewed')['ready'] == ['P']
    call('next', revision=9)
    call('checkpoint', revision=10, step=1, note='combined')
    call('complete', revision=11, evidence='check needed')
    failed = call('check', revision=12, id='P')
    assert not failed['ready'] and failed['states']['P'] == 'reported'
    call('next', True, revision=13)
    call('claim', True, revision=13, id='D', worker='third', lease_seconds=60)
    call('verify', True, revision=13, id='P', evidence='skip')
    unchanged(failed, 'x')
    assert call('check', revision=13, id='P', retry=True)['revision'] == 14
    (root / 'P').write_text('AB')
    external.write_text('two')
    call('check', True, revision=14, id='P')
    external.write_text('one')
    passed = call('check', revision=14, id='P')
    assert passed['ready'] == ['D'] and passed['states']['P'] == 'verified'
    unchanged(passed, 'xxx')
    call('check', True, revision=14, id='P')
    external.write_text('two')
    call('check', True, revision=15, id='P')
    assert call('audit')['stale'] == ['A', 'D', 'P']
    external.write_text('one')
    (root / 'B').write_text('X')
    assert call('audit')['stale'] == ['D', 'P']
    call('check', True, revision=15, id='P')
    deferred = call('next', revision=15)
    assert deferred['active'] is None and 'B' in deferred['needs_review'] and 'D' not in deferred['ready']
    assert log.read_text() == 'xxx'
print('Combined failure, retry, dependency holds, cold reuse and stale worker evidence passed')

with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp) / 'repo'
    root.mkdir()
    profile = Path(tmp) / 'trust'
    env = os.environ | {'SALEM_TRUST': str(profile)}
    (root / 'P').write_text('input')
    checks = dict(combined=dict(argv=[sys.executable, '-c', 'pass'], timeout_seconds=3,
                                deterministic=True))
    profile.write_text(json.dumps(dict(workspace=str(root), checks=checks)))
    call('plan', revision=0, tasks=[task('A', parent='P', files=[]), task('P', check='combined')])
    for rev in [1, 5]:
        call('next', revision=rev)
        call('checkpoint', revision=rev+1, step=1, note='review')
        call('complete', revision=rev+2, evidence='done')
        if rev == 1:
            call('verify', id='A', revision=4, evidence='manual')
    assert call('check', revision=8, id='P')['complete']
    call('check', True, revision=9, id='P')
    assert call('status')['revision'] == 9
print('A leaf lacking declared files blocks automatic reuse')
