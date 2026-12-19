"""Versioned Salem adapter fixtures and reviewed checklist reconciliation."""
import json
from pathlib import Path
import shutil
import subprocess
import tempfile

tests = Path(__file__).resolve().parent
binary = tests.parent/'target/debug/salem'


def run(op, fail=False, **args):
    proc = subprocess.run([binary, op, '--json'], cwd=root, input=json.dumps(args),
                          capture_output=True, text=True)
    assert (proc.returncode != 0) == fail, (op, proc.stderr, proc.stdout[:250])
    if not fail:
        return json.loads(proc.stdout)


for case in json.loads((tests/'fixtures/migration-v1.json').read_text()):
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        source = case['path']
        path = root/source
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(case['input'])
        preview = run('migrate', source=source)
        assert preview['count'] == 1 and preview['adapter'] == case['adapter']
        for _ in range(2):
            result = run('import', source=source, digest=preview['digest'], revision=0)
            assert result['revision'] == 1 and result['ready'] == [case['id']]
        path.write_text(case['input'].replace('First', 'Second'))
        args = dict(source=source)
        if source.endswith('.md'):
            args.update(mapping={'L1': 'L1'}, removed=[])
        for revision in [1, 2]:
            review = run('merge-preview', **args)
            assert review['unchanged'] == (revision == 2)
            assert run('reimport', revision=revision, digest=review['digest'],
                       review=review.get('review'), **args)['revision'] == 2
        assert run('context', id=case['id'])['objective'] == 'Second'

with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    source = 'TODO.md'
    path = root/source
    path.write_text('- [ ] Keep\n- [ ] Rename\n- [ ] Remove\n')
    initial = run('migrate', source=source)
    run('import', revision=0, source=source, digest=initial['digest'])
    local = initial['tasks'][0] | dict(importance=5)
    run('patch', revision=1, upsert=[local])
    path.write_text('# Changed\n- [x] Renamed\n- [ ] Keep\n- [ ] Added\n')
    catalog = run('merge-preview', source=source)
    assert catalog['mapping_required'] and len(catalog['previous']) == 3
    mapping = {'L2':'L2', 'L3':'L1', 'L4':'New'}
    args = dict(source=source, mapping=mapping, removed=['L3'])
    for invalid in [dict(mapping={}), dict(removed=[]), dict(removed=['L1']),
                    dict(mapping=mapping | {'L4':'L2'}), dict(removed=['L3','L3'])]:
        run('merge-preview', True, **(args | invalid))
    result = run('merge-preview', **args)
    assert not result['conflicts']
    update = args | dict(digest=result['digest'], revision=2, review=result['review'])
    run('reimport', True, **(update | dict(review=None)))
    run('reimport', True, **(update | dict(mapping=mapping | {'L4':'Other'})))
    original = path.read_text()
    path.write_text(original + 'changed')
    run('reimport', True, **update)
    path.write_text(original)
    assert run('status')['revision'] == 2
    assert run('reimport', **update)['ready'][0] == 'L1'
    shutil.rmtree(root/'.salem/cache')
    assert run('context', id='L2')['objective'] == 'Renamed'
    assert set(run('status')['ready']) == {'L1','L2','New'}
    path.write_text(original.replace('Keep', 'Upstream'))
    args['removed'] = []
    run('patch', revision=3, upsert=[local | dict(objective='Local')])
    result = run('merge-preview', **args)
    assert result['conflicts'] == [{'id':'L1','field':'objective'}]
    run('reimport', True, revision=4, digest=result['digest'], review=result['review'], **args)
    assert run('status')['revision'] == 4
    beads = root/'.beads/issues.jsonl'
    beads.parent.mkdir()
    beads.write_text('{"id":"dup","title":"First"}\n' * 2)
    run('migrate', True, source='.beads/issues.jsonl')
print('Migration fixtures, explicit identities, conflict and atomicity checks passed')

with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    source = 'tasks.md'
    path = root/source
    path.write_text('- [ ] Keep verified work\n- [ ] Other\n')
    preview = run('migrate', source=source)
    run('import', source=source, digest=preview['digest'], revision=0)
    run('next', revision=1)
    for step in range(1, 4):
        run('checkpoint', revision=step+1, step=step, note='tested')
    run('complete', revision=5, evidence='tested')
    run('verify', revision=6, id='L1', evidence='reviewed')
    path.write_text('# Reordered\n- [ ] Other\n- [ ] Keep verified work\n')
    args = dict(source=source, mapping={'L2':'L2','L3':'L1'}, removed=[])
    preview = run('merge-preview', **args)
    state = run('reimport', revision=7, digest=preview['digest'], review=preview['review'], **args)
    assert state['states']['L1'] == 'verified'
    path.write_text('- [ ] Other\n')
    args = dict(source=source, mapping={'L1':'L2'}, removed=['L1'])
    preview = run('merge-preview', **args)
    assert preview['conflicts'] == [{'id':'L1','field':'existence'}]
    run('reimport', True, revision=8, digest=preview['digest'], review=preview['review'], **args)
    assert run('status') == state
print('Verified evidence retained across reorder and protected from removal')

with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    path = root/'TODO.md'
    path.write_text('- [x] Add API tests!\n- [ ] add   api tests\n- [ ] Fix build\n')
    preview = run('migrate',source=path.name)
    group, = preview['duplicate_candidates']
    assert [row['id'] for row in group]==['L1','L2']
    assert [row['key'] for row in group]==[1,2]
    assert all(row['source']==path.name for row in group)
    assert preview['reported_claims']==[group[0]]
    result=run('import',source=path.name,revision=0,digest=preview['digest'])
    assert list(result['states'].values())==['pending']*3
    run('verify',True,revision=1,id='L1',evidence='checked box')
    run('patch',revision=1,upsert=[preview['tasks'][2] | {'id':'local','objective':'Add API tests','origin':None}])
    merged=run('merge-preview',source=path.name,mapping={'L1':'L1','L2':'L2','L3':'L3'},removed=[])
    assert {r['id'] for r in merged['duplicate_candidates'][0]}=={'L1','L2','local'}
    assert run('status')['revision']==2
print('Advisory duplicate candidates and completion claims passed')
