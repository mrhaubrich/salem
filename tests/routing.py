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
