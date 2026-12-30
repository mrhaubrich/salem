"""Offline release lifecycle. Never publish or modify a developer's plan."""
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
    root = Path(tmp)
    tasks = [task(k) for k in 'ABCD']
    tasks[0]['files'] = ['a.py']
    (root/'a.py').write_text('x=1')
    call('plan', revision=0, tasks=tasks)
    assert call('roadmap')['releases'] == []
    first = dict(id='alpha', objective='Demo', milestones={'cross-phase':['A','B']},
                 gates={'tests':'B'}, optional=['C'])
    second = dict(id='beta', objective='Next', milestones={'work':['D']}, requires=['alpha'])
    for bad in [dict(requires=['alpha']), dict(optional=['A']), dict(gates={'test':'Z'}),
                dict(milestones={}),dict(unknown=True)]:
        call('release-set',False,revision=1,releases=[first|bad])
    for _ in range(2):
        assert call('release-set',revision=1,operation_id='seed',releases=[first,second])['revision']==2
    assert call('release-set',revision=2,releases=[first,second])['revision']==2
    call('patch',False,revision=2,remove=['A'])
    exported=call('export-plan')
    assert len(exported['releases'])==2
    assert call('validate',**exported)['states']==dict.fromkeys('ABCD','pending')
    assert call('roadmap')['releases'][1]['waiting_for']==['alpha']
    published=dict(id='alpha',action='published',authorized=True,receipt_verified=True,
                   evidence='manually checked artifact',receipt='fixture-1',operation_id='pub')
    call('release-record',False,revision=2,**published)
    for rev,key in [(2,'A'),(5,'B')]:
        assert call('next',revision=rev)['active']['id']==key
        call('finish',revision=rev+1,id=key,evidence='fixture',steps=[dict(step=1,note='done')])
        assert call('roadmap')['releases'][0]['status']!='ready'
        call('verify',revision=rev+2,id=key,evidence='fixture review')
    report=call('roadmap',id='alpha',compare='beta')['releases'][0]
    assert report['status']=='ready' and report['added']==['A','B','C']
    assert report['changelog']==['Deliver A','Deliver B']
    call('release-record',False,revision=8,**(published|{'authorized':False}))
    (root/'a.py').write_text('x=2')
    assert call('roadmap')['releases'][0]['status']!='ready'
    call('release-record',False,revision=8,**published)
    (root/'a.py').write_text('x=1')
    for _ in range(2):
        call('release-record',revision=8,**published)
    call('release-record',revision=9,id='alpha',action='superseded',evidence='replaced')
    call('release-record',revision=10,id='beta',action='checkpoint',evidence='progress')
    call('release-record',revision=11,id='beta',action='cancelled',evidence='scope changed')
    shutil.rmtree(root/'.salem/cache',ignore_errors=True)
    view=call('roadmap')
    assert len(view['history'])==4 and view['next'] is None
    req=dict(jsonrpc='2.0',id=1,method='tools/call',params=dict(name='roadmap',arguments={}))
    result=subprocess.check_output([exe,'mcp'],cwd=root,text=True,input=json.dumps(req)+'\n')
    assert json.loads(json.loads(result)['result']['content'][0]['text'])==view

with tempfile.TemporaryDirectory() as tmp:
    root=Path(tmp)
    seed=json.loads((repo/'development-roadmap.json').read_text())
    manifest=json.loads((repo/'development-releases.json').read_text())
    call('plan',**seed)
    call('release-set',**(manifest|{'revision':1}))
    r=call('roadmap',plan_id='roadmap')
    assert len(r['releases'])==15 and r['next']=='v0.7.0'
    assert sum(row['total'] for row in r['releases'])==40
print('Release gates, receipts, cold replay, MCP and portable roadmap passed')
