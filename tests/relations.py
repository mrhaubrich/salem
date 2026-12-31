"""Portable implementation, evidence, resource contention and automatic migration."""
from pathlib import Path
import json, subprocess, tempfile, shutil

exe=Path(__file__).resolve().parents[1]/'target/debug/salem'
def call(op,fail=False,**kw):
    p=subprocess.run([exe,op,'--json'],input=json.dumps(kw),cwd=root,text=True,capture_output=True)
    assert (p.returncode!=0)==fail,(op,p.stderr,p.stdout[:600])
    if not fail: return json.loads(p.stdout)
def task(id,file,**fields):
    return dict(id=id,objective='Implement '+id,acceptance='passes',phase='one',requires=[],
                steps=['implement'],importance=3,difficulty=2,files=[file]) | fields

import time

def link(id,kind):
    return [dict(id=id,kind=kind)]

with tempfile.TemporaryDirectory() as tmp:
    root=Path(tmp)
    call('plan',True,revision=0,tasks=[task('A','a',dependencies=link('B','blocking')),
                                     task('B','b',requires=['A'])])
    tasks=[task('A','a',dependencies=link('Z','invalidating')),
           task('B','b',dependencies=link('A','blocking')),
           task('Z','z',dependencies=link('A','related'))]
    call('plan',revision=0,tasks=tasks)
    assert set(call('batch')['ids'])=={'A','Z'}
    assert call('impact',id='Z')['affected']==['A','B','Z']
    assert call('impact',id='A')['affected']==['A','B']
    assert set(call('preview',revision=1,upsert=[tasks[2]|dict(objective='changed')])['indirect'])=={'A','B'}

with tempfile.TemporaryDirectory() as tmp:
    root=Path(tmp)
    tasks=[task('A','a',write_symbols=['api.run'],read_files=['shared']),
           task('B','b',read_symbols=['api.run']),
           task('C','c',dependencies=link('A','conflicting')),
           task('D','shared'),task('E','e',files=[])]
    call('plan',revision=0,tasks=tasks)
    assert call('batch')['ids']==['A']
    assert {c['reason'] for c in call('impact',id='A')['same_host_conflicts']}=={
        'symbol_conflict','explicit_conflict','path_conflict','unknown_scope'}
    call('claim',revision=1,id='C',worker='C',lease_seconds=120)
    call('claim',True,revision=2,id='A',worker='A',lease_seconds=120)

with tempfile.TemporaryDirectory() as tmp:
    root=Path(tmp)
    tasks=[task('A','a',resources=['gpu']),task('B','b',resources=['gpu']),
           task('C','c',phase='two',read_symbols=['api.run']),
           task('D','d',phase='two',read_symbols=['api.run']),task('E','e'),task('F','f')]
    call('plan',revision=0,tasks=tasks)
    b=call('batch',profile='portable')
    assert len(b['ids'])==4 and b['ids'][0]=='C',b
    c=call('claim',revision=1,id='C',worker='one',lease_seconds=1)
    call('claim',revision=2,id='A',worker='two',lease_seconds=60)
    time.sleep(max(0,c['claims']['C']['until']-time.time()+0.15))
    assert call('batch',profile='portable')['expired_claims'][0]['id']=='C'
    call('takeover',revision=3,id='C',worker='new',lease_seconds=120,note='reconciled')
    call('checkpoint',True,revision=4,id='C',worker='one',step=1,note='obsolete')

with tempfile.TemporaryDirectory() as tmp:
    root=Path(tmp)
    tasks=[task('A','a')]+[task(str(i),'x'+str(i),dependencies=link('A',kind))
        for i,kind in enumerate(['discovered','duplicate','superseding','shared-context'])]
    call('plan',revision=0,tasks=tasks)
    assert len(call('batch',limit=8)['ids'])==5
    assert call('impact',id='A')['affected']==['A']
print('Typed graph, portable contention, concurrent phases and stale grants passed')

# An older ready task outranks a newly unlocked peer, only in portable mode.
with tempfile.TemporaryDirectory() as tmp:
    root=Path(tmp)
    call('plan',revision=0,tasks=[task('A','a',requires=['X']),task('B','b'),task('X','x')])
    call('claim',revision=1,id='X',worker='one',lease_seconds=120)
    call('finish',revision=2,id='X',worker='one',evidence='tested')
    call('verify',revision=3,id='X',evidence='review')
    for _ in range(2):
        assert call('batch')['ids']==['A','B']
        assert call('batch',profile='portable')['ids']==['B','A']
        shutil.rmtree(root/'.salem/cache',ignore_errors=True)
