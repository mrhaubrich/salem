"""Session-bound context acknowledgments and lossless symbol expansion."""
import json
from pathlib import Path
import subprocess
import tempfile

exe = Path(__file__).resolve().parents[1] / 'target/debug/salem'


def call(op, fail=False, **args):
    proc = subprocess.run([exe, op, '--json'], cwd=root, input=json.dumps(args),
                          capture_output=True, text=True)
    assert (proc.returncode != 0) == fail, (proc.stderr, proc.stdout[:300])
    if fail:
        return proc.stderr.removeprefix('Error: ')
    return json.loads(proc.stdout)


def context(**args):
    return call('context', id='A', **args)


with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    source = root / 'api.py'
    source.write_text('def a(): return 1\ndef b(): return 2\n')
    task = dict(id='A', phase='one', steps=['apply'], requires=[], objective='Work',
                importance=3, difficulty=2, acceptance='ok', constraints=['ação' * 80],
                files=['api.py'])
    for plan in ['default', 'other']:
        call('plan', revision=0, tasks=[task], plan_id=plan)
    base = context(session='one')
    key = base['fingerprint']
    assert context(session='two', known=key) == context(session='two')
    assert context(known=key)['constraints'] == task['constraints']
    assert context(session='one', known=key)['unchanged']
    assert context(session='one', plan_id='other', known=key)['constraints'] == task['constraints']
    for bad in ['', '   ', 123, 's'*129]:
        assert 'session' in context(session=bad, fail=True)
    args = dict(session='one', symbols=['b', 'a'])
    full = context(**args)
    delta = context(**args, known=key)
    assert delta['base'] == key and delta['revision'] == base['revision']
    assert base | delta['delta'] | {'fingerprint': delta['fingerprint']} == full
    assert context(**args, known=delta['fingerprint'])['unchanged']
    assert context(session='two', symbols=['a','b'], known=key)['constraints'] == task['constraints']
    hint = json.loads(context(**args, known=key, budget_bytes=1, fail=True))
    assert context(**args, known=key, **hint['required']) == delta
    assert hint['required']['budget_bytes'] < len(json.dumps(full).encode())
    for part in hint['parts']:
        one = context(session='one', symbols=part['symbols'], known=key, **part['required'])
        assert len(one['delta']['excerpts']) == 1
    assert 'context_overflow' in context(**args, known=key, fail=True,
                                        budget_tokens=hint['required']['budget_tokens'] - 1)
    req = dict(jsonrpc='2.0', id=1, method='tools/call',
               params=dict(name='context', arguments=dict(id='A', known=key, **args)))
    response = subprocess.check_output([exe, 'mcp'], cwd=root, text=True, input=json.dumps(req)+'\n')
    assert json.loads(json.loads(response)['result']['content'][0]['text']) == delta
    source.write_text('def a(): return 3\ndef b(): return 2\n')
    assert context(**args, known=full['fingerprint']) == context(**args)
    assert call('status')['revision'] == 1
    call('next', revision=1)
    assert context(**args, known=key) == context(**args)
print('Session isolation, stale fallback, bounded symbol deltas and MCP parity passed')

with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    call('plan',revision=0,tasks=[task,dict(task,id='B',files=['other.py'])])
    initial = context(session='work')
    key = initial['fingerprint']
    call('claim',revision=1,id='B',worker='other',lease_seconds=600)
    ack = context(session='work',known=key)
    assert ack == dict(unchanged=True,revision=2,fingerprint=key)
    assert context(session='fresh',known=key)['revision']==2
    hint = json.loads(context(session='work',known=key,budget_tokens=1,fail=True))
    assert context(session='work',known=key,**hint['required'])==ack
    call('claim',revision=2,id='A',worker='owner',lease_seconds=600)
    assert context(session='work',known=key)['fingerprint']!=key
print('Cross-revision context reuse and ownership invalidation passed')
