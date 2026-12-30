"""Intent lifecycle, inheritance, evidence and cold replay."""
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


def change(action, key='layout', ok=True, actor='owner', **kw):
    rev = call('status')['revision']
    result = call('intention',ok,revision=rev,key=key,action=action,
                  actor=actor,reason='test decision',**kw)
    if ok:
        return result['revision']
    assert call('status')['revision']==rev


def approve(key, content):
    rev=change('propose',key,content=content)
    change('approve',key,target=rev,authorized=True)
    return rev


def report():
    rev=call('status')['revision']
    key=call('next',revision=rev)['active']['id']
    call('finish',revision=rev+1,steps=[dict(step=1,note='done')],evidence='report',durable=True)
    return key


def verify(key,ok=True):
    call('verify',ok,revision=call('status')['revision'],id=key,evidence='review')


content=dict(scope=dict(kind='screen',id='settings',tasks=['A']),owner='owner',
             objective='Preserve layout',rationale='Readability',authority='designer',
             strength='required',property='columns',value='two',method='human',
             alternatives=['one'],rejections=['too tall'],tradeoffs=['width'],
             assumptions=['tablet'],negative_examples=['collapsed'],questions=['mobile?'])
with tempfile.TemporaryDirectory() as tmp:
    root=Path(tmp)
    release=dict(id='R',objective='demo',milestones={'layout':['A','B']})
    call('plan',revision=0,tasks=[task('A'),task('B')],releases=[release])
    a=change('propose',content=content)
    for action in ['discuss','clarify']:
        change(action)
    assert not call('intentions')['records']['approved']
    change('approve',ok=False,target=a)
    change('approve',ok=False,target=a,authorized=True,actor='someone')
    change('approve',target=a,authorized=True)
    change('conflict')
    assert call('status')['ready']==['B']
    draft=change('propose',actor='other',content=content|dict(owner='other'))
    change('resolve',actor='other',ok=False)
    change('conflict',ok=False)
    change('reject',target=draft)
    verify(report())
    change('resolve')
    assert report()=='A'
    verify('A',False)
    evidence=dict(task='A',target=a,method='human',evidence='screen inspection')
    change('validate',**evidence,outcome='failed')
    verify('A',False)
    change('validate',**evidence,outcome='passed')
    verify('A')
    assert call('roadmap')['releases'][0]['status']=='ready'
    b=change('propose',content=content|dict(value='three'))
    assert call('preflight',id='A')['fidelity']['requirements']['layout']['revision']==a
    assert call('intentions',key='layout',compare={'from':a,'to':b})['diff']=={'value':{'from':'two','to':'three'}}
    change('approve',authorized=True,target=b)
    assert call('status')['states']=={'A':'pending','B':'verified'}
    shutil.rmtree(root/'.salem/cache',ignore_errors=True)
    archive=call('intentions',key='layout')['records']['history'][-1]['impact']
    assert archive['A']['checkpoint']['task'] and 'B' not in archive
    c=change('propose',content=content)
    change('reject',target=c)
    assert call('intentions')['records']['approved']['layout']['revision']==b
    change('invalidate',target=b,authorized=True)
    assert not call('intentions')['records']['approved']

with tempfile.TemporaryDirectory() as tmp:
    root=Path(tmp)
    call('plan',revision=0,tasks=[task('A'),task('B')])
    approve('base',content|dict(scope=dict(kind='project'),strength='immutable'))
    approve('hint',content|dict(value='one',strength='preferred'))
    assert call('preflight',id='A')['eligible']
    rev=approve('layout',content|dict(value='three'))
    assert call('status')['ready']==['B']
    change('except',target=rev,task='A',evidence='permission',authorized=True,expires=rev+4)
    assert call('preflight',id='A')['eligible']
    change('discuss')
    change('discuss')
    assert not call('preflight',id='A')['eligible']

with tempfile.TemporaryDirectory() as tmp:
    root=Path(tmp)
    call('plan',revision=0,tasks=[task('A')])
    a=approve('layout',content|dict(artifacts=[dict(id='mock',revision=1)]))
    report()
    change('validate',task='A',target=a,method='human',outcome='passed',evidence='aggregate')
    verify('A',False)
    assert call('intentions',task='A')['resolved']['requirements']['layout']['missing']
    req=dict(jsonrpc='2.0',id=1,method='tools/call',params=dict(name='intentions',arguments=dict(task='A')))
    result=subprocess.check_output([exe,'mcp'],cwd=root,text=True,input=json.dumps(req)+'\n')
    assert json.loads(json.loads(result)['result']['content'][0]['text'])==call('intentions',task='A')
print('Intent history, conflicts, baseline impact, fidelity and MCP passed')

with tempfile.TemporaryDirectory() as tmp:
    root=Path(tmp)
    call('plan',revision=0,tasks=[task('A')])
    a=approve('layout',content)
    report()
    rev=call('status')['revision']
    change('except',target=a,task='A',authorized=True,evidence='waiver',expires=rev+2)
    verify('A',False)
