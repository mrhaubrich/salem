"""Concurrent writers, disjoint reservations, ownership, expiry and replay."""
from concurrent.futures import ThreadPoolExecutor
import json
from pathlib import Path
import shutil
import subprocess
import tempfile
import time

exe = Path(__file__).resolve().parents[1]/'target/debug/salem'


def invoke(op, **kw):
    return subprocess.run([exe, op, '--json'], input=json.dumps(kw), cwd=root,
                          text=True, capture_output=True)


def run(op, fail=False, **kw):
    p = invoke(op, **kw)
    assert (p.returncode != 0) == fail, (op, p.stderr, p.stdout[:300])
    if not fail:
        return json.loads(p.stdout)


def task(name, path, **overrides):
    return dict(id=name, phase='main', objective='Implement '+name, acceptance='checked',
                steps=['implement'], importance=3, difficulty=2, requires=[], files=[path]) | overrides


with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    run('plan', revision=0, tasks=[task('A','src',resources=['db']),task('B','other'),
        task('C','src/module'),task('D','lib',resources=['db']),task('E','later',requires=['A'])])
    with ThreadPoolExecutor(2) as pool:
        replies = list(pool.map(lambda w: invoke('claim', id='A', worker=w, revision=1,
                                                  lease_seconds=600), ['one','two']))
    assert sorted(r.returncode==0 for r in replies)==[False, True]
    owner=run('status')['claims']['A']['worker']
    assert run('batch')['ids']==['B']
    for name in 'CDE':
        run('claim',True,id=name,worker='other',revision=2,lease_seconds=60)
    b=dict(id='B',worker='third')
    run('claim',revision=2,lease_seconds=600,operation_id='b',**b)
    assert run('claim',revision=2,lease_seconds=600,operation_id='b',**b)['revision']==3
    run('patch',True,revision=3,remove=['A'])
    run('next',True,revision=3)
    run('block',True,revision=3,id='A',worker='third',note='no')
    run('takeover',True,revision=3,id='A',worker='third',note='no',lease_seconds=30)
    run('checkpoint',True,revision=3,id='A',worker='third',step=1,note='no')
    run('complete',True,revision=3,id='A',worker='third',evidence='no')
    run('checkpoint',revision=3,id='A',worker=owner,step=1,note='a')
    run('checkpoint',revision=4,step=1,note='b',lease_seconds=300,**b)
    state=run('status')
    shutil.rmtree(root/'.salem/cache')
    assert state==run('status') and set(state['claims'])=={'A','B'}
    run('complete',revision=5,evidence='done',**b)
    run('complete',revision=6,evidence='done',id='A',worker=owner)
    assert run('verify',revision=7,id='A',evidence='review')['states']['B']=='reported'
    shutil.rmtree(root/'.salem/cache')
    assert 'claims' not in run('status')

with tempfile.TemporaryDirectory() as tmp:
    root=Path(tmp)
    run('plan',revision=0,tasks=[task('A','f')])
    old=run('claim',revision=1,id='A',worker='one',lease_seconds=1)
    time.sleep(max(0,old['claims']['A']['until']-time.time()+0.05))
    run('block',True,id='A',worker='one',revision=2,note='late')
    run('takeover',id='A',worker='two',revision=2,note='reconciled',lease_seconds=60)
    shutil.rmtree(root/'.salem/cache')
    assert run('context',id='A')['claim']['worker']=='two'
    run('block',id='A',worker='two',revision=3,note='waiting')
print('Reservation contention, progress, conflicts, expiry and replay passed')

with tempfile.TemporaryDirectory() as tmp:
    root=Path(tmp)
    run('plan',revision=0,tasks=[task('A','a.rs'),task('B','b.rs')])
    for i,key in enumerate('AB'):
        run('claim',id=key,worker=key,lease_seconds=120,revision=i+1)
        run_path=root/(key.lower()+'.rs')
        run_path.write_text('fn work() {}')
    for i,key in enumerate('AB'):
        run('checkpoint',revision=3+i,step=1,id=key,worker=key,note='done')
    for i,key in enumerate('AB'):
        state=run('complete',revision=5+i,id=key,worker=key,evidence='test')
        assert 'needs_review' not in state
    shutil.rmtree(root/'.salem/cache')
    assert run('status')['states']=={'A':'reported','B':'reported'}
print('Concurrent edits retain independent checkpoints and replay')
