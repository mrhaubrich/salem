"""Host catalog fixtures only. No live dispatch or configuration changes."""
import json
import os
from pathlib import Path
import subprocess
import tempfile

exe = Path(__file__).resolve().parents[1] / 'target/debug' / ('salem.exe' if os.name == 'nt' else 'salem')
env = {k:v for k,v in os.environ.items() if k != 'SALEM_MODEL_BUDGET'}
cheap = dict(id='small', cost_band='lowest', tier=1, available=True, reasoning=['low'])
large = dict(id='large', cost_band='higher', tier=5, available=True, relative_cost=5, reasoning=['xhigh'])
catalog = dict(availability='current', models=[large, cheap])


def call(root, op, fail=False, environment=env, **a):
    p = subprocess.run([exe, op, '--json'], cwd=root, text=True, input=json.dumps(a),
                       capture_output=True, env=environment, timeout=20)
    if fail:
        assert p.returncode and 'panicked' not in p.stderr, p
        return
    assert not p.returncode, (op, p.stderr)
    return json.loads(p.stdout)


def parity(root, op, **a):
    expected = call(root, op, **a)
    req = dict(jsonrpc='2.0', id=1, method='tools/call', params=dict(name=op, arguments=a))
    p = subprocess.check_output([exe, 'mcp'], cwd=root, text=True, env=env,
                                input=json.dumps(req)+'\n', timeout=20)
    reply = json.loads(p)['result']
    assert not reply['isError'] and json.loads(reply['content'][0]['text']) == expected, reply
    return expected


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as root:
        basic = dict(role='implementation', task=dict(difficulty=1), catalog=catalog)
        def choose(**kwargs):
            return parity(root, 'advise', **(basic | dict(budget='strict') | kwargs))['model']
        assert choose() == 'small'
        for bad in ('invalid', 1, None):
            call(root, 'advise', True, **basic, budget=bad)
        assert choose(catalog=dict(catalog,availability='stale')) is None
        assert choose(override=dict(model='large')) is None
        assert choose(failures={'implementation':1}) is None
        assert choose(catalog=dict(catalog,models=[large])) is None
        assert choose(catalog=dict(catalog,models=[dict(cheap,paid=True)])) is None
        assert choose(catalog=dict(catalog,models=[dict(cheap,cost_band=None)])) is None
        assert choose(catalog=dict(catalog,models=[dict(cheap,id='z'),cheap])) == 'small'
        assert choose(task=dict(difficulty=4,prepared=True)) is None
        grant = dict(authorized_models=dict(planning='large',implementation='large',review='large'))
        assert choose(role='planning',task=dict(difficulty=4),budget='guided',runtime=grant)=='large'
        assert choose(role='planning',task=dict(difficulty=4),budget='guided') is None
        assert choose(role='review',task=dict(risk=5),budget='guided',runtime=grant)=='large'
        assert choose(role='review',task=dict(risk=5),budget='guided',runtime=dict(grant,delegation=False)) is None
        assert choose(budget='flexible',runtime=grant,profile='quality',preferences=dict(model='large'))=='small'
        assert choose(budget='flexible',runtime=dict(grant,budget_limits=dict(session='strict',project='guided')),override=dict(model='large')) is None
        assert call(root,'advise',environment=dict(env,SALEM_MODEL_BUDGET='strict'),
                    **basic,budget='flexible',runtime=grant,override=dict(model='large'))['model'] is None
        assert 'budget' not in parity(root,'advise',**basic)
        assert not list(Path(root).iterdir())
        print('Budget intersection, host permissions, capability gaps and parity passed')
    with tempfile.TemporaryDirectory() as root:
        task = dict(id='B',phase='legacy',objective='Explore options',acceptance='test',
                    importance=3,difficulty=1,steps=['edit'],requires=[])
        call(root,'plan',revision=0,tasks=[task])
        for model in [large,dict(cheap,cost_band=None),dict(cheap,id='gpt-6.1-terra')]:
            c = dict(availability='current',models=[model])
            f = parity(root,'preflight',id='B',budget='strict',catalog=c)
            assert f['classification']['lightweight']['model'] is None
            assert f['routing']['roles']['implementation']['model'] is None
        for runtime in ({'reasoning_control':False},{}):
            c=dict(availability='current',models=[dict(cheap,reasoning=['minimal'])])
            assert parity(root,'advise',role='implementation',task=task,catalog=c,budget='strict',runtime=runtime)['model'] is None
        assert parity(root,'advise',role='planning',task=task,catalog=catalog,budget='guided',
                      override={'model':'large'},runtime=grant)['model'] is None
        luna = dict(cheap,id='gpt-6.1-luna')
        for model,runtime,expected in [(luna,{},luna['id']), (dict(luna,reasoning=[]),{},None),
                                       (luna,dict(reasoning_control=False),None)]:
            c = dict(provider='openai',availability='current',models=[model])
            f = parity(root,'preflight',id='B',budget='strict',catalog=c,runtime=runtime)
            assert f['classification']['lightweight']['model']==expected
            assert f['routing']['roles']['implementation']['model']==expected
