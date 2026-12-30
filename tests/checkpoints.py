"""Recover without SQLite, preserving only matching evidence."""
import json
import shutil
import subprocess
import tempfile
from pathlib import Path

repo = Path(__file__).resolve().parents[1]
exe = repo/'target/debug/salem'


def call(op, ok=True, **args):
    p = subprocess.run([exe, op, '--json'], input=json.dumps(args), cwd=root,
                       capture_output=True, text=True, timeout=20)
    assert (p.returncode == 0) == ok, (op, p.stderr, p.stdout[:150])
    if ok:
        return json.loads(p.stdout)


def task(key):
    return dict(id=key, objective='Deliver '+key, phase=key, importance=3,
                difficulty=1, steps=['write'], acceptance='check', requires=[])


with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)/'first'
    root.mkdir()
    tasks = [task(k) | dict(files=[k+'.py']) for k in 'AB']
    for k in 'AB':
        (root/(k+'.py')).write_text('original')
    release = dict(id='alpha', objective='Demo', milestones={'all':['A','B']})
    call('plan',revision=0,tasks=tasks,releases=[release])
    for rev in [1,5]:
        key = call('next', revision=rev)['active']['id']
        call('checkpoint', revision=rev+1, step=1, note='saved', durable=True)
        assert call('resume')['checkpoints']['task']['valid']
        call('complete', revision=rev+2, evidence='done')
        if rev==1:
            call('verify', revision=rev+3, id=key, evidence='reviewed')
    other = 'A' if key=='B' else 'B'
    new = Path(tmp)/'second'
    shutil.copytree(root, new, ignore=shutil.ignore_patterns('cache'))
    root = new
    data = call('recovery')
    assert data['project_valid']
    assert data['tasks'][key]['task']['point']['deliveries']['alpha']['milestones']==['all']
    (root/(key+'.py')).write_text('changed')
    data = call('recovery')
    assert data['stale']==[key] and data['tasks'][other]['task']['valid']
    assert key in call('roadmap')['stale']
    call('verify',False,revision=8,id=key,evidence='obsolete')
    assert call('status')['revision']==8
    (root/(key+'.py')).write_text('original')
    call('verify',revision=8,id=key,evidence='fresh')
    call('release-set',revision=9,releases=[release|dict(objective='new')])
    point = call('recovery')['tasks'][key]['task']
    assert point['valid'] and not point['delivery_valid']

with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    call('plan',revision=0,tasks=[task('A')])
    call('next',revision=1)
    call('intent',revision=2,key='send',note='external request')
    shutil.rmtree(root/'.salem/cache',ignore_errors=True)
    assert call('recovery')['pending_effect']['key']=='send'
    call('intent',False,revision=3,key='send',note='duplicate')
    call('reconcile',False,revision=3,key='send',outcome='unknown',evidence='timeout')
    assert call('resume')['pending_effect']['key']=='send'
    call('reconcile',revision=3,key='send',outcome='applied',evidence='receipt')
    call('intent',False,revision=4,key='send',note='duplicate')
print('Portable checkpoints, source and delivery drift, pending effects passed')
