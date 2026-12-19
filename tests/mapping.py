"""Reviewed JSON mappings are data only, with stable IDs and strict source checks."""
import json
from pathlib import Path
import subprocess
import tempfile

binary = Path(__file__).resolve().parents[1] / 'target/debug/salem'


def run(op, fail=False, **args):
    p = subprocess.run([binary, op, '--json'], cwd=root, text=True,
                       input=json.dumps(args), capture_output=True)
    assert (p.returncode != 0) == fail, (op, p.stderr, p.stdout[:200])
    if not fail:
        return json.loads(p.stdout)


with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    rows = [dict(key='A', title='First', deps=[], done=True, test='Check A', extra='ignored'),
            dict(key='B', title='Next', deps=['A'], done=False, test='Check B')]
    path = root / 'board.json'
    fields = dict(version=1, rows='items', id='key', objective='title',
                  requires='deps', completed='done', acceptance='test')
    args = dict(source=path.name, field_map=fields)
    path.write_text(json.dumps(dict(items=rows)))
    run('migrate', True, source=path.name)
    for change in [dict(version=2), dict(requires=None), dict(id='unknown'), dict(rows='missing'),
                   dict(command='touch surprise'), dict(id='title'), dict(completed='test')]:
        run('migrate', True, source=path.name, field_map=fields | change)
    (root / 'alias.json').symlink_to(path)
    for source in ['alias.json', '../board.json', str(path), '.salem/data.json']:
        run('migrate', True, source=source, field_map=fields)
    assert not (root / '.salem').exists() and not (root / 'surprise').exists()
    preview = run('migrate', **args)
    assert preview['adapter'] == 'mapped-json-v1' and preview['count'] == 2
    assert preview['unmapped_fields'] == ['extra']
    assert preview['reported_claims'] == [dict(id='A', key='A', source=path.name)]
    for bad in [args | dict(field_map=fields | dict(objective='test', acceptance='title')),
                args | dict(plan_id='other')]:
        run('import', True, **bad, revision=0, digest=preview['digest'])
    initial = run('import', revision=0, digest=preview['digest'], **args)
    assert initial['revision'] == 1 and initial['ready'] == ['A']
    assert initial['states'] == {'A': 'pending', 'B': 'pending'}
    old = run('merge-preview', **args)
    assert old['unchanged']
    assert run('reimport', **args, revision=1, digest=old['digest'], review=old['review'])['revision'] == 1
    rows[0]['title'] = 'Revised'
    path.write_text(json.dumps(dict(items=rows)))
    run('reimport', True, **args, revision=1, digest=old['digest'], review=old['review'])
    new = run('merge-preview', **args)
    assert not new['unchanged']
    for stale in [None, old['review']]:
        run('reimport', True, **args, revision=1, digest=new['digest'], review=stale)
    assert run('status')['revision'] == 1
    result = run('reimport', **args, revision=1, digest=new['digest'], review=new['review'])
    assert result['revision'] == 2 and run('context', id='A')['objective'] == 'Revised'
    for invalid in [dict(deps=['B']), dict(key='B'), dict(deps=['missing']), dict(title='')]:
        path.write_text(json.dumps(dict(items=[rows[0] | invalid, rows[1]])))
        run('merge-preview', True, **args)
    assert run('status')['revision'] == 2
    path.write_text(json.dumps(rows))
    minimal = dict(version=1, id='key', objective='title')
    assert run('migrate', source=path.name, field_map=minimal)['count'] == 2
print('Custom JSON mapping, digest and review binding, stable reimport and invalid layouts passed')
