"""End-to-end everyday commands use isolated named plans and real cold replay."""
import concurrent.futures
import json
from pathlib import Path
import shutil
import subprocess
import tempfile

exe = Path(__file__).resolve().parents[1]/'target/debug/salem'
def task(i):
    return dict(id=str(i),phase='main',objective='Write a test',acceptance='Pass',
                steps=['change','test'],files=[f'{i}.py'],requires=[],importance=3,difficulty=2)

def call(op,ok=True,**kw):
    p=subprocess.run([exe,op,'--json'],input=json.dumps(dict(plan_id='demo',**kw)),
                     cwd=root,capture_output=True,text=True,timeout=15)
    if ok is None:
        return p
    assert (p.returncode==0)==ok,(op,p.stderr,p.stdout)
    if ok:
        return json.loads(p.stdout)

def replay():
    before=call('status')
    shutil.rmtree(Path(root)/'.salem/cache',ignore_errors=True)
    assert call('status')==before
    return before

with tempfile.TemporaryDirectory() as root:
    assert call('health')['health']=='empty'
    assert not (Path(root)/'.salem').exists()
    call('plan',revision=0,tasks=[task(0)])
    assert call('health')['health']=='ready'
    start=dict(revision=1,worker='a',operation_id='begin')
    first=call('start',**start)
    assert first['task']['id']=='0' and call('start',**start)['replayed']
    call('resume',False,worker='b')
    assert call('resume',worker='a')['revision']==2
    call('progress',False,revision=2,worker='a',steps=[dict(step=1,note='ok'),dict(step=3,note='skip')])
    assert replay()['progress']['recorded_steps']==0
    call('progress',False,revision=1,worker='a',step=1,note='old')
    call('finish',False,revision=2,worker='a',steps=[dict(step=1,note='ok')],evidence='early')
    finish=dict(revision=2,worker='a',id='0',operation_id='end',evidence='tested')
    assert call('finish',**finish)['verified'] is False
    assert replay()['progress']['recorded_steps']==2
    assert call('finish',**finish)['replayed']
    call('finish',False,**(finish|{'evidence':'changed'}))
    assert call('health')['health']=='reported'
    call('verify',revision=3,id='0',evidence='fixture review')
    assert call('health')['complete']
    (Path(root)/'0.py').write_text('def f(): pass')
    view=call('health')
    assert not view['complete'] and view['health']=='review_needed' and view['affected']==['0'], view
    assert call('status')['revision']==4
    assert call('start')['health']=='review_needed'
    assert replay()['revision']==5

with tempfile.TemporaryDirectory() as root:
    call('plan',revision=0,tasks=[dict(task(0),check='trusted')])
    call('start')
    call('finish',False,revision=2,evidence='skipped')
    steps=[dict(step=1,note='change'),dict(step=2,note='test')]
    assert call('progress',revision=2,steps=steps)=={'ok':True,'revision':3}
    call('finish',revision=3,evidence='both steps')
    call('verify',False,revision=4,id='0',evidence='bypass')
    assert replay()['states']['0']=='reported'

with tempfile.TemporaryDirectory() as root:
    tasks=[task(i) for i in range(6)]
    tasks[1]['files']=tasks[0]['files']
    call('plan',revision=0,tasks=tasks)
    for n in [0,33]:
        call('start',False,revision=1,parallel=n)
    def race(i):
        return call('start',None,revision=1,parallel=True,worker=f'team{i}',operation_id=f'w{i}')
    with concurrent.futures.ThreadPoolExecutor(2) as pool:
        results=list(pool.map(race, range(2)))
    winner,=[json.loads(p.stdout) for p in results if not p.returncode]
    grants=winner['assignments']
    assert len(grants)==4 and len({g['task']['files'][0] for g in grants})==4
    assert len(replay()['claims'])==4
    call('finish',False,revision=2,id=grants[0]['id'],worker='wrong',evidence='x')
    for rev,row in enumerate(reversed(grants),2):
        key=dict(worker=row['worker'],id=row['id'])
        assert call('resume',**key)['task']['id']==row['id']
        assert call('finish',revision=rev,evidence='tested',**key)['reported']
    assert replay()['reported']==4
    assert len(call('start',parallel=2)['assignments'])==2

print('Everyday cycle, health, retry, gates, atomic progress, parallel races and replay passed')

with tempfile.TemporaryDirectory() as root:
    import time
    call('plan',revision=0,tasks=[task(0)])
    call('start',worker='a',lease_seconds=1)
    time.sleep(1.1)
    assert call('health')['required_action']=='takeover'
    call('resume',False,worker='a')
    call('finish',False,worker='a',revision=2,evidence='expired')
    assert replay()['revision']==2
print('Expired lease requires explicit takeover')

with tempfile.TemporaryDirectory() as root:
    # Reconciliation can reopen the very report being submitted.
    parent = Path(root)/'0.py'
    parent.write_text('def base(): pass')
    call('plan',revision=0,tasks=[task(0),dict(task(1),requires=['0'])])
    call('start')
    call('finish',revision=2,id='0',evidence='tested')
    call('verify',revision=3,id='0',evidence='fixture review')
    call('start')
    parent.unlink()
    result=call('finish',revision=5,id='1',evidence='tested')
    assert result['reported'] is False and result['required_action']
    assert replay()['states']['1']=='pending'
print('Finishing against a deleted prerequisite reopens the dependent')
