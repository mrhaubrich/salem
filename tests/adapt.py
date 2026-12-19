"""Git-independent adaptive planning, deterministic replay and decision recovery."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

binary = Path(__file__).resolve().parents[1]/'target/debug/salem'
env = os.environ | {'PATH': ''}


def call(op, fail=False, **args):
    p = subprocess.run([binary,op,'--json'],input=json.dumps(args),text=True,
                       cwd=root,env=env,capture_output=True)
    assert (p.returncode != 0)==fail, (op,p.stderr,p.stdout[:300])
    if not fail:
        return json.loads(p.stdout)


def task(name, **fields):
    return dict(id=name, phase='main', objective='Work '+name, steps=['implement'],
                requires=[], acceptance='tests pass', importance=3, difficulty=2) | fields


def start():
    result = call('plan',revision=0,tasks=[
        task('A',files=['auth.rs'],importance=5),
        task('B',files=['auth.rs'],objective='Implement MFA in `auth.rs`',requires=['A']),
        task('C',requires=['B']),task('D')])
    assert set(result['versioning']) >= {'local','plan','journal','exclude'}
    assert call('next',revision=1)['active']['id']=='A'
    call('checkpoint',revision=2,step=1,note='done')


def finish():
    return call('complete',revision=3,evidence='implemented',operation_id='finish')


with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    assert not call('versioning')['automatic_vcs_changes'] and not list(root.iterdir())
    source = root/'auth.rs'
    source.write_text('fn authenticate() {}')
    start()
    source.unlink()
    assert call('changes')['affected']==['B','C']
    assert call('status')['revision']==3
    result = finish()
    assert result['replan']['affected']==['B','C']
    assert result['needs_review']['B'][0]['question']
    assert finish()['revision']==4
    call('verify',revision=4,id='A',evidence='reviewed')
    assert call('batch')['ids']==[]  # D has no file scope
    assert call('status')['ready']==['D']
    source.write_text('other data')
    shutil.rmtree(root/'.salem/cache')
    assert call('status')['needs_review']==result['needs_review']
    source.unlink()
    assert call('context',id='B')['needs_review']
    assert call('next',revision=5)['active']['id']=='D'
    call('block',revision=6,note='waiting')
    replacement = task('B',files=['service.rs'],objective='Implement MFA in service.rs',requires=['A'])
    assert call('patch',revision=7,upsert=[replacement])['ready']==['B']
    exported = call('export-plan')
    assert exported['revision']==0 and 'implemented' not in json.dumps(exported)
    root = root/'copy'
    root.mkdir()
    (root/".hg").mkdir()
    assert call('plan',**exported)['ready']==['A','D']

with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    path = root/'auth.rs'
    path.write_text('fn authenticate() {}')
    start()
    path.rename(root/'login.rs')
    result = finish()
    assert result['replan']['moves']==[{'id':'B','from':'auth.rs','to':'login.rs'}]
    shutil.rmtree(root/'.salem/cache')
    assert call('context',id='B')['files']==['login.rs']
    assert call('context',id='B')['objective']=='Implement MFA in `login.rs`'
    assert call('verify',revision=4,id='A',evidence='reviewed')['ready']==['B','D']

for suffix, before, after in [('rs','fn api() {}','fn api(n: u32) {}'),
                             ('py','def api(): pass','def api(n): pass'),
                             ('ts','function api() {}','function api(n: number) {}'),
                             ('tsx','function api() {}','function api(n: number) {}')]:
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        path = root/('code.'+suffix)
        path.write_text(before)
        call('plan',revision=0,tasks=[task('A',files=[path.name],provides=['api']),
                                     task('B',uses=['api']),task('C',requires=['B'])])
        call('next',revision=1)
        path.write_text(after)
        call('checkpoint',revision=2,step=1,note='updated')
        result=finish()
        assert result['needs_review']['B'][0]['symbols']==['api']
        call('resolve',True,id='B',revision=4,evidence='')
        call('resolve',id='B',revision=4,evidence='reviewer confirmed API compatibility')
        assert call('verify',revision=5,id='A',evidence='verified')['ready']==['B']

with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    path = root/'auth.rs'
    path.write_text('fn api() {}')
    start()
    shutil.copyfile(path,root/'other.rs')
    path.unlink()
    assert finish()['needs_review']['B']
    assert not (root/'.git').exists()

with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    path = root/'auth.rs'
    path.write_text('fn api() {}')
    call('plan',revision=0,tasks=[task('A',files=['auth.rs']),task('B',requires=['A'])])
    call('next',revision=1)
    call('checkpoint',revision=2,step=1,note='done')
    finish()
    call('verify',revision=4,id='A',evidence='reviewed')
    path.unlink()
    review=call('next',revision=5,operation_id='external')
    assert review['active'] is None and review['revision']==6
    shutil.rmtree(root/'.salem/cache')
    assert call('next',revision=5,operation_id='external')['revision']==6
    assert review['ready']==[] and review['states']['A']=='pending'
    assert call('status')['needs_review']['A']
print('Git-free storage, export, change tracking, file moves, AST impacts, holds and replay passed')

with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    path = root/'api.py'
    path.write_text('def api(): pass')
    call('plan',revision=0,tasks=[task('A',files=['api.py']),task('B'),task('C',requires=['A'])])
    path.unlink()
    result = call('next',revision=1)
    assert result['active']['id']=='B' and set(result['needs_review'])=={'A'}
    shutil.rmtree(root/'.salem/cache')
    assert call('status')['active']['id']=='B'
    call('block',revision=2,note='pause')
    call('resolve',revision=3,id='A',evidence='Confirmed recreation from scratch')
    assert call('next',revision=4)['active']['id']=='A'

with tempfile.TemporaryDirectory() as tmp:
    root=Path(tmp)
    (root/'src').mkdir()
    path=root/'src/legacy.rs'
    path.write_text('fn service() {}')
    call('plan',revision=0,tasks=[task('A',files=['src/legacy.rs']),
        task('B',objective='Apply to src/legacy.rs.',requires=['A'])])
    call('next',revision=1)
    path.rename(root/'src/current.rs')
    call('checkpoint',revision=2,step=1,note='renamed')
    summary=finish()
    assert summary['linked_tasks']==['B']
    assert call('context',id='B')['objective']=='Apply to src/current.rs.'
    assert call('changes')['changes']==[]
    path=root/'src/current.rs'
    path.write_text('fn service(arg: u8) {}')
    assert call('refresh',revision=4)['needs_review']['B']
    shutil.rmtree(root/'.salem/cache')
    assert call('status')['needs_review']['B']
print('External changes, unrelated claims and literal path references passed')

with tempfile.TemporaryDirectory() as tmp:
    root=Path(tmp)
    path=root/'file.txt'
    path.write_text('original')
    def tool(name, **args):
        request=dict(jsonrpc='2.0',id=1,method='tools/call',params=dict(name=name,arguments=args))
        reply=subprocess.check_output([binary,'mcp'],cwd=root,env=env,text=True,input=json.dumps(request)+'\n')
        result=json.loads(reply)['result']
        assert not result['isError'], result
        return json.loads(result['content'][0]['text'])
    assert tool('versioning')==call('versioning')
    info=tool('plan',revision=0,tasks=[task('A',files=['file.txt']),task('B',files=['file.txt'],requires=['A'])])
    assert info['versioning']==tool('versioning')
    tool('next',revision=1)
    path.unlink()
    tool('checkpoint',revision=2,step=1,note='removed')
    assert tool('changes')['affected']==['B']
    result=tool('complete',revision=3,evidence='checked')
    assert result['needs_review']['B'][0]['kind']=='deleted'
    assert tool('export-plan')['tasks'][1]['id']=='B'
    assert 'needs_review' not in tool('resolve',revision=4,id='B',evidence='Confirmed recreation')
    assert tool('refresh',revision=5)['revision']==6
print('MCP versioning, file impact and decision tools passed')

for ext, definition in [('rs','fn moved() -> i32 { 1 }'),('py','def moved(): return 1'),
                        ('ts','function moved() {return 1;}'),('tsx','function moved() {return 1;}')]:
    for expected in ['exact','edited','ambiguous','missing']:
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp)
            old=root/('old.'+ext)
            old.write_text(definition)
            call('plan',revision=0,tasks=[task('A',files=[old.name],provides=['moved']),
                 task('B',uses=['moved'],files=['consumer.txt'])])
            call('next',revision=1)
            old.write_text('')
            if expected!='missing':
                (root/('new.'+ext)).write_text(definition.replace('1','2') if expected=='edited' else definition)
            if expected=='ambiguous':
                (root/('duplicate.'+ext)).write_text(definition)
            (root/'vendor').mkdir()
            (root/'vendor'/old.name).write_text(definition)
            (root/('alias.'+ext)).symlink_to(root/'vendor'/old.name)
            call('checkpoint',revision=2,step=1,note='moved')
            report=finish()
            entry=report['needs_review']['B'][0]['relocations'][0]
            assert entry['match']==expected,entry
            assert entry['count']=={'exact':1,'edited':1,'ambiguous':2,'missing':0}[expected]
            assert not report['replan']['moves']
            if expected=='exact':
                assert entry['candidates']==['new.'+ext]
            shutil.rmtree(root/'.salem/cache')
            assert call('context',id='B')['needs_review'][0]['relocations']==[entry]
            assert call('context',id='B')['files']==['consumer.txt']
print('Exact, edited, duplicate and missing declarations across four language modes passed')

# A common verb in a step is not a declaration reference.
with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    helper = root/'bench.py'
    helper.write_text('def run(): pass')
    call('plan', revision=0, tasks=[
        task('A', files=['bench.py'], provides=['run']),
        task('B', steps=['Build and run the regression suite']),
        task('C', objective='Update `run` in the harness'),
        task('D', objective='Call run() after setup'),
        task('E', uses=['run']), task('F', objective='Update bench.run()'),
        task('G', objective='Rerun the benchmark...run the suite'),
        task('H', objective='Call run (x)'),
        task('I', objective='from bench import run'),
        task('J', objective='Change obj.run.attr')])
    helper.write_text('def run(path): pass')
    changes = call('changes')
    assert set(changes['changes'][0]['direct']) == {'A','C','D','E','F','H','I','J'}, changes
    assert call('status')['revision'] == 1
print('Common verbs stay independent while explicit symbol references trigger review')
