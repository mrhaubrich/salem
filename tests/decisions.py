"""Decision registry validation, lookup, task context and replay."""
import json
from pathlib import Path
import shutil
import subprocess
import tempfile

binary = Path(__file__).resolve().parents[1] / 'target/debug/salem'


def call(op, fail=False, **args):
    p = subprocess.run([binary, op, '--json'], input=json.dumps(args), cwd=root,
                       text=True, capture_output=True)
    assert (p.returncode != 0) == fail, (op, p.stderr, p.stdout[:500])
    if not fail:
        return json.loads(p.stdout)


def task(name, files=(), decisions=()):
    return dict(id=name, phase='main', objective='Work '+name, acceptance='checked',
                steps=['implement'], importance=3, difficulty=2, requires=[],
                files=list(files), decisions=list(decisions))


def decision(text, **fields):
    return dict(decision=text, why='Keeps the public contract stable', **fields)


with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    registry = {
        'D1': decision('Keep the parser strict', alternatives=['Ignore unknown fields'],
                       decided_by='Marco', date='2025-01-01', scope='project'),
        'D2': decision('Use a bounded cache', scope='module', module='src/cache'),
        'D3': decision('Use the current retry policy', scope='task'),
        'D4': decision('Prefer the established interface', scope='project',
                       conflicts_with=['D1']),
        'D5': decision('Retain old behavior', scope='project', status='superseded'),
        'D6': decision('Use the replacement behavior', scope='project', supersedes='D5'),
        'LEGACY': 'Preserve the existing wire format',
    }
    call('plan', revision=0, tasks=[
        task('A', ['src/cache/store.rs'], ['D1', 'D2', 'D3', 'D4', 'D6', 'LEGACY']),
        task('B', ['src/main.rs'], ['D1', 'D3']),
    ], registry=dict(requirements={}, decisions=registry))

    # ID lookup returns the full record and links supersession history.
    full = call('decisions', id='D6')['decisions']['D6']
    assert full['decision'] == 'Use the replacement behavior'
    assert full['supersedes'] == 'D5'
    assert full['history'] and any('D5' in str(item) for item in full['history'])
    assert call('decisions', id='D1')['decisions']['D1']['why'] == 'Keeps the public contract stable'
    assert call('decisions', id='LEGACY')['decisions']['LEGACY'] == 'Preserve the existing wire format'

    # Search and explicit task context include matching applicable decisions only.
    searched = call('decisions', q='parser')['decisions']
    assert 'D1' in searched
    context = call('decisions', task='A')
    assert set(context['decisions']) >= {'D1', 'D2', 'D3', 'D4', 'D6', 'LEGACY'}
    assert 'why' not in context['decisions']['D1']
    assert 'D2' not in call('decisions', task='B')['decisions']
    assert context['warnings'] and any('D1' in str(w) and 'D4' in str(w)
                                       for w in context['warnings'])

    # Invalid records and invalid status values must be rejected.
    for bad in [
        {'decision': 'missing why'},
        {'why': 'missing decision'},
        decision('bad status', status='final'),
        decision('bad scope', scope='folder'),
        decision('module without prefix', scope='module'),
        decision('wrong alternatives', alternatives='string'),
    ]:
        call('validate', True, tasks=[task('C', decisions=['BAD'])],
             registry=dict(requirements={}, decisions={'BAD': bad}))

    # Read results must be reconstructed from the event log after cache removal.
    before = call('decisions', task='A')
    shutil.rmtree(root / '.salem/cache', ignore_errors=True)
    assert call('decisions', task='A') == before

    # The MCP adapter exposes the same lookup and response envelope.
    request = dict(jsonrpc='2.0', id=1, method='tools/call',
                   params=dict(name='decisions', arguments=dict(id='D6')))
    server = subprocess.run([binary, 'mcp'], cwd=root, input=json.dumps(request) + '\n',
                            text=True, capture_output=True, timeout=10)
    assert server.returncode == 0, server.stderr
    reply = json.loads(server.stdout.splitlines()[0])
    assert not reply.get('error'), reply
    assert not reply['result']['isError'], reply
    result = json.loads(reply['result']['content'][0]['text'])
    assert result['decisions']['D6']['decision'] == 'Use the replacement behavior'

# Scope all includes project and architecture decisions; task scope is explicit.
with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    call('plan', revision=0, tasks=[task('X', ['lib/file.rs'], ['P', 'ARCH', 'MOD', 'TASK'])],
         registry=dict(requirements={}, decisions={
             'P': decision('Project rule', scope='project'),
             'ARCH': decision('Architecture rule', scope='architecture'),
             'MOD': decision('Module rule', scope='module', module='lib'),
             'TASK': decision('Task rule'),
         }))
    result = call('decisions', task='X')['decisions']
    assert set(result) >= {'P', 'ARCH', 'MOD', 'TASK'}
# Accepted decision changes require a metadata-preserving supersession patch.
with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    original = decision('Keep stable API', alternatives=['Breaking API'], decided_by='Marco',
                        date='2025-01-01', scope='project')
    call('plan', revision=0, tasks=[task('A', ['src/lib.rs'], ['OLD'])],
         registry=dict(requirements={}, decisions={'OLD': original}))
    superseded = original | {'status': 'superseded'}
    replacement = decision('Adopt revised stable API', scope='project', supersedes='OLD')
    call('patch', revision=1, upsert=[], registry=dict(requirements={}, decisions={
        'OLD': superseded, 'NEW': replacement}))
    old_record = call('decisions', id='OLD')['decisions']['OLD']
    assert old_record['why'] == original['why'] and old_record['status'] == 'superseded'
    assert call('decisions', id='NEW')['decisions']['NEW']['history']

    # Even a superseded record cannot be edited or removed.
    changed = superseded | {'why': 'rewritten rationale'}
    call('patch', True, revision=2, upsert=[], registry=dict(requirements={}, decisions={
        'OLD': changed, 'NEW': replacement}))
    call('patch', True, revision=2, upsert=[], registry=dict(requirements={}, decisions={
        'NEW': replacement}))

# A task that retains an older link follows the accepted replacement. This
# shared applicability rule also drives decision registry invalidation.
with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    old = decision('Keep original API', scope='task')
    call('plan', revision=0, tasks=[task('A', decisions=['OLD']), task('B', decisions=['OLD'])],
         registry=dict(requirements={}, decisions={'OLD': old}))
    superseded = old | {'status': 'superseded'}
    replacement = decision('Use revised API', scope='task', supersedes='OLD')
    call('patch', revision=1, upsert=[task('A', decisions=['NEW'])], registry=dict(
        requirements={}, decisions={'OLD': superseded, 'NEW': replacement}))
    for name in ['A', 'B']:
        current = call('decisions', task=name)['decisions']
        assert 'NEW' in current and 'OLD' not in current, (name, current)
    # Editing the replacement invalidates both tasks because both resolve OLD
    # to NEW, even though B has not had its task record rewritten.
    next_replacement = decision('Use final revised API', scope='task', supersedes='NEW')
    preview = call('preview', revision=2, upsert=[task('A', decisions=['FINAL'])], registry=dict(
        requirements={}, decisions={'OLD': superseded,
                                    'NEW': replacement | {'status': 'superseded'},
                                    'FINAL': next_replacement}))
    assert set(preview['changed']) >= {'A', 'B'}, preview

# Module scoped updates only put affected task progress at risk.
with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    tasks = [task('IN', ['src/cache/file.rs']), task('OUT', ['src/main.rs'])]
    old = decision('Use cache implementation A', scope='module', module='src/cache')
    call('plan', revision=0, tasks=tasks,
         registry=dict(requirements={}, decisions={'CACHE': old}))
    updated = old | {'status': 'superseded'}
    replacement = decision('Use cache implementation B', scope='module', module='src/cache',
                           supersedes='CACHE')
    preview = call('preview', revision=1, upsert=[], registry=dict(requirements={},
                   decisions={'CACHE': updated, 'CACHE2': replacement}))
    assert 'IN' in preview['changed'] and 'OUT' not in preview['changed'], preview

# Proposed records cannot retire accepted history; superseded records must retain a successor.
with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    tasks = [task('Z')]
    call('plan', True, revision=0, tasks=tasks, registry=dict(requirements={}, decisions={
        'OLD': decision('Old accepted choice', status='superseded', scope='project'),
        'NEW': decision('Possible future choice', status='proposed', scope='project', supersedes='OLD'),
    }))
    call('plan', True, revision=0, tasks=tasks, registry=dict(requirements={}, decisions={
        'ORPHAN': decision('Retired without replacement', status='superseded', scope='project'),
    }))
    call('plan', True, revision=0, tasks=tasks, registry=dict(requirements={}, decisions={
        '': decision('Blank ID', scope='project'),
    }))
    call('plan', True, revision=0, tasks=tasks, registry=dict(requirements={}, decisions={
        'DRIVE': decision('Invalid module prefix', scope='module', module='C:/src'),
    }))
print('Decision validation, history, scoped context, conflicts, legacy records and replay passed')
