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
def finish(grant):
    return call('finish',revision=call('status')['revision'],id=grant['id'],
                worker=grant['worker'],evidence='tests passed')

import os, sys
host={'win32':'windows','darwin':'macos'}.get(sys.platform,'linux')
peer='windows' if host=='linux' else 'linux'
with tempfile.TemporaryDirectory() as tmp:
    root=Path(tmp)
    common=dict(resources=[host],read_files=['common'],shared_resources=['db'])
    call('plan',revision=0,tasks=[task('A','a',**common),task('B','b',**common),
        task('C','common'),task('D','d',resources=['db']),
        task('E','e',execution={'platforms':[peer]}),task('F','f',resources=[peer])])
    assert call('batch')['ids']==['A','B','F']
    assert call('capabilities')['tasks']['F']['state']=='implementable'
    call('claim',True,id='E',revision=1,worker='test',lease_seconds=300)
    call('claim',id='A',revision=1,worker='test',lease_seconds=300)
    finish(dict(id='A',worker='test'))
    call('verify',True,revision=3,id='A',evidence='review')
    copy=root/'peer'
    shutil.copytree(root/'.salem',copy/'.salem')
    call('attest',revision=3,id='A',evidence='native suite')
    proof=call('proof-export',id='A')
    root=copy
    call('proof-import',True,id='A',revision=3,proof=proof)
    call('proof-import',revision=3,id='A',proof=proof,approve=True)
    call('verify',revision=4,id='A',evidence='independent review')
    root=copy.parent
    (root/'a').write_text('different')
    call('verify',True,id='A',revision=4,evidence='stale')

with tempfile.TemporaryDirectory() as tmp:
    root=Path(tmp)
    call('plan',revision=0,tasks=[task('A','a'),task('B','b',requires=['A']),
        task('C','c',dependencies=[dict(id='A',kind='integration')]),
        task('D','d',dependencies=[dict(id='A',kind='conditional',when=False)])])
    p=call('optimize')
    assert len(p['current']['ids'])==3 and p['estimated_parallel']==4,p
    assert call('status')['revision']==1
    call('patch',**p['proposal'])
    for i,id in enumerate('BC'):
        call('claim',revision=2+2*i,id=id,worker=id,lease_seconds=300)
        call('finish',id=='C',revision=3+2*i,id=id,worker=id,evidence='tests')
        if id=='B':call('verify',True,id=id,revision=4,evidence='gate')

with tempfile.TemporaryDirectory() as tmp:
    root=Path(tmp)
    call('plan',revision=0,tasks=[task(i,i,resources=['gpu']) for i in 'AB'])
    os.environ['SALEM_MACHINE_ID']='first'
    call('claim',revision=1,id='A',worker='a',lease_seconds=300)
    call('claim',True,revision=2,id='B',worker='b',lease_seconds=300)
    os.environ['SALEM_MACHINE_ID']='second'
    call('claim',revision=2,id='B',worker='b',lease_seconds=300)
    shutil.rmtree(root/'.salem/cache')
    assert len(call('status')['claims'])==2

with tempfile.TemporaryDirectory() as tmp:
    root=Path(tmp)
    shutil.copytree(Path(__file__).parent/'fixtures/alpha1',root/'.salem/events')
    assert call('migration-preview')['pending']
    assert not list((root/'.salem').glob('before-v5-*'))
    call('checkpoint',revision=3,step=2,note='upgraded')
    report=call('migration-status')
    assert not report['pending']
    call('migration-rollback',True,revision=4,digest='wrong')
    result=call('migration-rollback',revision=4,digest=report['backup']['digest'])
    assert (root/'.salem'/result['archived']/'00000004.json').exists()
    assert call('status')['active']['note']=='legacy checkpoint'
print('Portable scheduling, proof exchange, optimization, host locks and rollback passed')
