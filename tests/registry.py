"""Scoped registry invalidation with independent trusted evidence and cold replay."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

binary = Path(__file__).resolve().parents[1] / 'target/debug/salem'


def call(op, fail=False, **args):
    p = subprocess.run([binary, op, '--json'], input=json.dumps(args), cwd=root,
                       env=env, text=True, capture_output=True)
    assert (p.returncode != 0) == fail, (op, p.stderr, p.stdout[:300])
    if not fail:
        return json.loads(p.stdout)


def task(name, **fields):
    return dict(id=name, phase='main', objective='Work '+name, steps=['apply'],
                requires=[], acceptance='tests pass', importance=3, difficulty=2) | fields


def finish_all(state):
    while state['ready']:
        rev = state['revision']
        name = call('next', revision=rev)['active']['id']
        call('checkpoint', revision=rev+1, step=1, note='tested')
        call('complete', revision=rev+2, evidence='implemented')
        state = call('check' if name == 'Z' else 'verify',
                     revision=rev+3, id=name, evidence='reviewed')
    assert set(state['states'].values()) == {'verified'}
    return state['revision']


def replay():
    state = call('status')
    shutil.rmtree(root / '.salem/cache', ignore_errors=True)
    assert call('status') == state
    return state


with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp) / 'plan'
    root.mkdir()
    (root / 'source').write_text('stable')
    profile = Path(tmp) / 'profile'
    profile.write_text(json.dumps(dict(workspace=str(root), checks=dict(
        unit=dict(argv=[sys.executable, '-c', 'pass'], timeout_seconds=5)))))
    env = os.environ | {'SALEM_TRUST': str(profile)}
    tasks = [task('A', decisions=['shared']), task('B', requires=['A']),
             task('C', requires=['B']), task('P', decisions=['shared']),
             task('Q', parent='P'), task('R', parent='Q'),
             task('Y', decisions=['other']),
             task('Z', requirements=['shared'], files=['source'], check='unit')]
    defs = dict(decisions=dict(shared='first', other='unchanged'),
                requirements=dict(shared='separate namespace'))
    rev = finish_all(call('plan', revision=0, tasks=tasks, registry=defs))
    evidence = call('context', id='Z')['last_check']
    assert evidence['passed']
    defs['decisions']['shared'] = 'second'
    req = dict(revision=rev, upsert=[], registry=defs)
    preview = call('preview', **req)
    touched = set('ABCPQR')
    assert set(preview['progress_at_risk']) == touched, preview
    assert preview['changed'] == ['A', 'P']
    assert preview['causes']['A']['registry']
    assert not preview['causes']['B']['registry']
    assert preview['causes']['R']['inherited_from'] == 'P'
    assert call('status')['revision'] == rev
    call('patch', **req)
    state = replay()
    assert state['states'] == {t['id']: 'pending' if t['id'] in touched else 'verified'
                               for t in tasks}
    assert call('context', id='Z')['last_check'] == evidence
    assert call('audit')['stale'] == []
    rev = finish_all(state)
    defs['requirements']['shared'] = 'changed requirement'
    call('revise', revision=rev, tasks=tasks, registry=defs)
    state = replay()
    assert state['ready'] == ['Z']
    assert call('context', id='Z')['last_check'] is None
    assert all(status == 'verified' for k, status in state['states'].items() if k != 'Z')
    call('patch', True, revision=rev+1, upsert=[], registry=dict(requirements={}, decisions={}))
    assert call('status') == state
print('Scoped requirement and decision edits, inherited resets and evidence replay passed')

# An optional pre-scope binary creates real old events, including a selected task
# that would be ineligible if today's narrower reset rules replayed that edit.
if len(sys.argv) > 1:
    current = binary
    binary = Path(sys.argv[1]).resolve()
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        env = os.environ.copy()
        defs = dict(requirements={}, decisions=dict(D='old'))
        rev = finish_all(call('plan', revision=0, registry=defs,
                              tasks=[task('A'), task('B', decisions=['D'])]))
        defs['decisions']['D'] = 'legacy'
        call('patch', revision=rev, registry=defs, upsert=[])
        before = call('next', revision=rev+1)
        assert before['active']['id'] == 'A'
        binary = current
        assert replay() == before
        call('block', revision=rev+2, note='waiting')
        defs['decisions']['D'] = 'new'
        call('patch', revision=rev+3, registry=defs, upsert=[])
        assert replay()['states'] == {'A': 'blocked', 'B': 'pending'}
    print('Legacy registry replay and mixed-version reset rules passed')
