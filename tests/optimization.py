"""Portable role optimization and minimum sufficient pipelines."""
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
    root=Path(tmp)
    tasks=[task(k)|dict(objective=o,phase='one') for k,o in zip('ABCD',[
        'Correct a typo','Implement an API endpoint','Change authentication','Explore options'])]
    tasks[1]['routing']={'review':{'tier':4}}
    call('plan',revision=0,tasks=tasks)
    original=call('status')
    catalog=dict(provider='openai',availability='current',models=[
        dict(id='Luna',tier=1,available=True,capabilities={'reasoning':2}),
        dict(id='Terra',tier=3,available=True),dict(id='paid',tier=5,available=True,paid=True)])
    def gap(c):
        return call('preflight',id='D',catalog=c)['classification']['lightweight']['model']
    assert gap(catalog)=='Luna'
    assert gap(catalog|dict(models=catalog['models'][1:])) is None
    assert gap(dict(availability='current',models=[dict(id='other',tier=2,available=True),
        dict(id='cheap',tier=1,available=True)]))=='cheap'
    runtime=dict(delegation=True,parallel=2,disjoint_outputs=True)
    out=call('recalculate',catalog=catalog,runtime=runtime)
    assert out['dry_run'] and not out['dispatch'] and call('status')==original
    a,b,c=[out['tasks'][k]['pipeline']['waves'] for k in 'ABC']
    assert a==[['implementation'],['verification'],['review']]
    assert ['implementation','test_implementation'] in b and ['architecture'] not in b
    assert ['architecture'] in c and ['research'] in c
    assert all(w[-2:]==a[-2:] for w in [a,b,c])
    assert 'debugging' in call('preflight',id='A',failures=dict(implementation=1))['pipeline']['waves'][0]
    patch=out['patch']
    assert all(m['id'] not in json.dumps(patch) for m in catalog['models'])
    assert out['preview']['progress_at_risk']=={}
    assert list(call('recalculate',ids=['A'],phase='one',**{'class':'routine'})['tasks'])==['A']
    req=dict(jsonrpc='2.0',id=1,method='tools/call',params=dict(name='recalculate',arguments=dict(ids=['A'])))
    reply=subprocess.check_output([exe,'mcp'],cwd=root,text=True,input=json.dumps(req)+'\n')
    assert json.loads(json.loads(reply)['result']['content'][0]['text'])==call('recalculate',ids=['A'])
    call('patch',**patch)
    assert call('context',id='B')['routing']['review']=={'tier':4}
    assert call('recalculate',catalog=catalog,runtime=runtime)['patch']['upsert']==[]
    active=call('next',revision=2)['active']['id']
    assert active in call('recalculate')['skipped']
    call('finish',revision=3,steps=[dict(step=1,note='test')],evidence='done')
    call('verify',revision=4,id=active,evidence='review')
    assert active in call('recalculate')['skipped']

with tempfile.TemporaryDirectory() as tmp:
    root=Path(tmp)
    call('plan',revision=0,tasks=[task('A'),task('B')],policy='strict')
    assert call('recalculate',ids=['B'])['patch']['upsert'][0]['requires']==[]
    answer=call('advise',task=dict(difficulty=1),role='review',
                runtime=dict(current_model='one',cross_model_review=True),catalog=dict(
                availability='current',models=[dict(id=k,tier=1,available=True) for k in ['one','two']]))
    assert answer['model']=='two' and answer['rejected']['one']=='same_model'
print('Classification, role pipelines, filtered MCP previews and idempotent patches passed')
