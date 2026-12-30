"""Advice is local, optional and has no journal effects."""
import json
from pathlib import Path
import subprocess
import tempfile

repo = Path(__file__).resolve().parents[1]
with tempfile.TemporaryDirectory() as root:
    def advise(**args):
        result = subprocess.check_output([repo/'target/debug/salem','advise'],
                                         input=json.dumps(args),cwd=root,text=True)
        reply = json.loads(result)
        assert reply['required'] is False and not reply['paid_escalation']
        return reply

    for case in json.loads((repo/'tests/routing_cases.json').read_text())['cases']:
        result = advise(**case['input'])
        assert case['expected'].items() <= result.items(), (case['id'],result)

    catalog = dict(availability='current', models=[
        dict(id=k, available=True, capabilities=['code'], **{'class': k})
        for k in ['routine','standard','advanced']])
    for difficulty, expected in enumerate(['routine','routine','standard','advanced','advanced'],1):
        assert advise(task=dict(difficulty=difficulty), catalog=catalog)['model']==expected
    assert advise(task=dict(difficulty=1,risk=5),catalog=catalog)['model']=='advanced'
    catalog['models'][2]['paid']=True
    assert advise(task=dict(difficulty=5),catalog=catalog)['model'] is None
    assert advise(task={},catalog=catalog,override=dict(model='missing'))['model'] is None
    assert not list(Path(root).iterdir())
print('Optional routing cases, risk, overrides and paid abstention passed')

with tempfile.TemporaryDirectory() as root:
    models = [dict(id='small',tier=1,available=True,reasoning=['low'],relative_latency=3),
              dict(id='specialist',tier=2,available=True,relative_cost=3,ratings=dict(testing=4),
                   reasoning=['minimal','high'],capabilities=['tools']),
              dict(id='large',tier=5,available=True,reasoning=['high','xhigh'])]
    catalog=dict(availability='current',models=models)
    policy=dict(implementation=dict(tier=1),test_design=dict(tier=4,reasoning='low',capabilities=['tools']))
    task=dict(difficulty=4,routing=policy)
    result=advise(task=task,catalog=catalog)['roles']
    assert len(result)==11
    assert advise(role="review",task=task,catalog=catalog,runtime={"reasoning_control":False})["reasoning"] is None
    assert advise(role="planning",task={"routing":{"planning":{"context_tokens":4000}}},catalog=catalog)["model"] is None
    assert result['implementation']['model']=='small'
    assert result['review']['model']=='large' and result['review']['independent']
    assert result['verification']['mode']=='deterministic'
    assert result['test_design']['model']=='specialist' and result['test_design']['reasoning']=='high'
    assert result['replanning']['activation']=='on_demand'
    changed=advise(task=task,catalog=catalog,failures={'implementation':1})['roles']
    assert changed['implementation']['model']=='specialist'
    assert changed['review']==result['review'] and advise(task=task,catalog=catalog)['roles']==result
    assert advise(role='review',task=task,catalog=catalog,runtime=dict(delegation=False))['model'] is None
    assert advise(role='planning',task=task)['tier']==4
    assert advise(role='implementation',task=task,catalog=catalog,profile='performance')['model']=='specialist'
    assert advise(role='implementation',task=task,catalog=catalog,profile='quality')['model']=='large'
    assert advise(role='review',task=dict(difficulty=1,risk=5),catalog=catalog)['tier']>=4
    for flag in ['paid','requires_approval']:
        restricted=dict(catalog,models=[dict(models[0],**{flag:True})])
        assert advise(role='review',task={'difficulty':1},catalog=restricted,override={'model':'small'})['model'] is None
    single=dict(availability='current',models=[dict(id='local',available=True,tier=5)])
    assert advise(role='planning',task=task,catalog=single)['reasoning'] is None
    assert advise(role='review',task=task,catalog=catalog,refreshed_catalog=single)['model']=='local'
    assert not list(Path(root).iterdir())
    def cli(op, data, error=False):
        run=subprocess.run([repo/'target/debug/salem',op,'--json'],cwd=root,text=True,
                           input=json.dumps(data),capture_output=True)
        assert bool(run.returncode)==error,run.stderr
        if not error: return json.loads(run.stdout)
    contract=dict(task,id='A',phase='one',steps=['test'],objective='test routing',requires=[],
                  acceptance='round trip',importance=2,execution={'platforms':['linux']})
    for bad in [dict(review=dict(tier=0)),dict(review=dict(model='local')),dict(typo={})]:
        cli('plan',dict(revision=0,tasks=[dict(contract,routing=bad)]),True)
    cli('plan',dict(revision=0,tasks=[contract]))
    exported=cli('export-plan',{})['tasks'][0]
    assert exported['routing']==policy and exported['execution']==contract['execution']
    assert cli('context',dict(id='A'))['routing']==policy
print('Role routing, independent effort, escalation and portable contracts passed')
