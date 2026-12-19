"""Exercise real scheduling rounds, plan revisions and journal-only recovery."""
import json
from pathlib import Path
import shutil
import subprocess
import tempfile

binary = Path(__file__).resolve().parents[1] / 'target/debug/salem'


def run(op, **args):
    result = subprocess.run([binary, op, '--json'], cwd=root, text=True,
                            input=json.dumps(args), capture_output=True)
    assert result.returncode == 0, (op, result.stderr)
    return json.loads(result.stdout)


def task(name, priority=1, **kwargs):
    return dict(id=name, phase='main', objective='Implement '+name, acceptance='tests',
                steps=['apply'], importance=priority, difficulty=2, requires=[],
                files=[name+'.rs']) | kwargs


def replay():
    before = run('simulate')
    shutil.rmtree(root / '.salem/cache', ignore_errors=True)
    assert run('simulate') == before
    return before['ranking']


with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    high = [task(f'H{i:02}', 5) for i in range(45)]
    tasks = high[::-1] + [task('B', 2), task('A'), task('C'), task('D', requires=['A'])]
    rev = run('plan', revision=0, policy='adaptive', tasks=tasks)['revision']
    for i in range(40):
        if i == 1:
            # Earlier ID, but one fewer eligible round than B.
            rev = run('patch', revision=rev, upsert=[task('AA', 2)])['revision']
        if i == 20:
            rev = run('patch', revision=rev, upsert=[
                task('C', objective='Revised work'), task('E', 5)])['revision']
        if i in (19, 20, 21, 39):
            rows = {row['id']: row for row in replay()}
            assert 'D' not in rows and rows['A']['wait'] == i
            assert rows['A']['score'] < rows['B']['score']
            assert rows['C']['wait'] == (i if i < 20 else i - 20)
            if i == 20:
                capped = rows['A']['score']
            if i > 20:
                assert rows['A']['score'] == capped
        if i == 39:
            assert rows['A']['wait'] == 39
            future = run('simulate', waves=3, limit=1)['waves']
        selected = run('next', revision=rev)['active']['id']
        assert selected == high[i]['id'], (i, selected)
        if i == 38:
            resumed = run('simulate', waves=3, limit=1)['waves']
            assert [w['ids'] for w in resumed] == [['H38'], ['H39'], ['A']]
        assert run('next', revision=rev+1)['revision'] == rev+1
        rev = run('block', revision=rev+1, note='waiting on input')['revision']
    ranking = replay()
    assert [r['id'] for r in ranking[:2]] == ['A', 'B'], ranking[:3]
    assert [wave['ids'] for wave in future] == [['H39'], ['A'], ['B']]
    assert run('batch', limit=2)['ids'] == ['A', 'B']
    for name in ('A', 'B'):
        assert run('next', revision=rev)['active']['id'] == name
        rev = run('block', revision=rev+1, note='waiting')['revision']
        replay()
print('Adaptive score cap, stable promotion, edits, forecasts, resume and replay passed')

# Only adaptive scheduling should promote low-scoring work in long forecasts.
for policy in ('strict', 'global', 'adaptive'):
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        run('plan', revision=0, policy=policy, tasks=high + [task('A')])
        preview = run('simulate', waves=46, limit=1)
        order = [wave['ids'][0] for wave in preview['waves']]
        assert order.index('A') == (40 if policy == 'adaptive' else 45)
        assert all(row['wait'] == 0 for row in run('simulate')['ranking'])
print('46-wave forecasts preserve strict and global order and leave live waits unchanged')
