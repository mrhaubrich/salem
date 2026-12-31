"""Check real preview, review holds, evidence handling and replay for each fixture."""
import json
from pathlib import Path
import shutil
import subprocess
import tempfile

repo = Path(__file__).resolve().parents[1]
cases = json.loads((repo/'tests/impact_cases.json').read_text())['cases']
classes = {'body_only_change_reviews_direct_symbol_users':'body_changed',
           'signature_change_requires_review_then_can_invalidate':'signature_changed',
           'symbol_renamed_in_place':'declaration_removed',
           'deleted_without_replacement':'deleted'}


def call(op, **args):
    return json.loads(subprocess.check_output(
        [repo/'target/debug/salem', op, '--json'], input=json.dumps(args),
        text=True, cwd=root))


def mutate(op, **args):
    return call(op, revision=call('status')['revision'], **args)


def write(files):
    for path, text in files.items():
        (root/path).parent.mkdir(parents=True, exist_ok=True)
        (root/path).write_text(text)


def prepare(case):
    before = case['before']
    write(before.get('files', {}))
    tasks = []
    important = set()
    for source in before['tasks']:
        task = dict(phase='one', objective='Implement', acceptance='Test',
                    steps=['check'], requires=[], difficulty=2, importance=1)
        task.update({k:v for k,v in source.items() if k not in ('state','evidence')})
        if source['state']=='verified':
            task['importance'] = 5
            important.add(task['id'])
        # The abbreviated fixtures omit several provider scopes. Salem must
        # receive these contracts explicitly rather than infer them by name.
        paths = {'CALC':'calc.rs', 'PARSER':'lib.py', 'DIRECT':'direct.py'}
        if task['id'] in paths:
            task.setdefault('files', [paths[task['id']]])
        if task['id']=='DIRECT':
            task['provides']=['rows']
        tasks.append(task)
    registry = dict(requirements=before.get('requirements', {}), decisions={})
    call('plan', revision=0, tasks=tasks, registry=registry)
    while important:
        selected = mutate('next')['active']['id']
        important.remove(selected)
        mutate('checkpoint', step=1, note='done')
        mutate('complete', evidence='retained '+selected)
        mutate('verify', id=selected, evidence='fixture review')


for case in cases + [c | {'keep_inode': True} for c in cases if c['id'].startswith('deleted_provider')]:
    key, before, after, expected = (case[k] for k in ('id','before','after','expected'))
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        prepare(case)
        if 'requirements' in after:
            params = dict(revision=call('status')['revision'], upsert=[],
                          registry=dict(requirements=after['requirements'], decisions={}))
            preview = call('preview', **params)
            assert set(preview['progress_at_risk'])==set(expected['invalidate'])
            assert set(preview['changed'])==set(expected['review'])
            state = call('patch', **params)
        else:
            if key.startswith('move_exact'):
                (root/'src/auth.rs').rename(root/'src/login.rs')
            if case.get('keep_inode'):
                # Guarantee that one duplicate retains the original inode.
                (root/'legacy').mkdir(exist_ok=True)
                (root/'auth.py').rename(root/'legacy/auth.py')
            for path in before['files'].keys() - after['files'].keys():
                (root/path).unlink(missing_ok=True)
            write(after['files'])
            preview = call('changes')
            if key in classes:
                change, = preview['changes']
                assert change['classification']==classes[key], change
                if change['classification']=='body_changed':
                    assert change['body_changes']==['total'] and not change['symbols']
            if key.startswith('move_exact'):
                assert preview['moves']==[dict(id='AUTH', **{'from':'src/auth.rs','to':'src/login.rs'})]
            if key.startswith('deleted_provider'):
                matches = preview['changes'][0]['relocations'][0]
                assert matches['match']=='ambiguous' and not preview['moves']
                assert matches['candidates']==expected['file_moves'][0]['candidates']
            if key.startswith('new_file'):
                assert preview['unassigned'][0]['file']=='src/cache.rs'
            if key.startswith('dynamic_call'):
                assert 'dynamic dispatch' in preview['decisions']['REGISTRY'][0]['question']
            assert not set(expected['unaffected']).intersection(preview['affected'])
            assert set(expected['transitive_dependents']) <= set(preview['affected'])
            assert set(expected['review']) <= set(preview['decisions']), (key,preview)
            for task_id, questions in preview['decisions'].items():
                for question in questions:
                    assert task_id in question['question'] and question['file'] in question['question']
            state = mutate('refresh')
            assert state.get('needs_review', {})==preview['decisions']
            if 'resolution' in case:
                resolution = case['resolution']
                state = mutate('invalidate', id=resolution['task'], note=resolution['decision'])
            else:
                assert set(preview.get('invalidate', []))==set(expected['invalidate']), (key,preview)
            if key.startswith('new_file'):
                assert 'unassigned' not in call('changes')
            if key.startswith('move_exact'):
                assert call('context', id='AUTH')['files']==['src/login.rs']
        for name in expected['unaffected']:
            assert state['states'][name]=='verified'
        for name in expected['preserve_evidence']:
            task = call('context', id=name)
            assert task['note']=='retained '+name and task['step']==1, (key,task)
        for name in expected['invalidate']:
            assert state['states'][name]=='pending'
            assert call('context', id=name)['step']==0
        snapshot = call('status')
        shutil.rmtree(root/'.salem/cache', ignore_errors=True)
        assert call('status')==snapshot
        print(key, 'passed')
