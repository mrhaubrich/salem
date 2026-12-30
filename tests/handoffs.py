"""SRM007. Synthetic role evidence never verifies a real task."""
import json
from pathlib import Path
import shutil
import subprocess
import tempfile

exe = Path(__file__).resolve().parents[1] / 'target/debug/salem'


def cli(op, ok=True, **request):
    p = subprocess.run([exe, op, '--json'], cwd=workspace, text=True,
                       input=json.dumps(request), capture_output=True, timeout=10)
    assert (p.returncode == 0) == ok, (op, request, p.stdout[:200], p.stderr)
    if ok:
        return json.loads(p.stdout)


def packet(role, field, text, actor='developer', **extra):
    return dict(version=1, id='A', role=role, contract=contract,
                input=dict(actor=actor, scope=['a.py'], summary='fixture input'),
                output={field:text}, evidence='fixture evidence', **extra)


def reject(op, **request):
    before = cli('status')
    cli(op, False, revision=before['revision'], **request)
    assert cli('status') == before


task = dict(id='A', objective='Deliver A', phase='demo', importance=3, difficulty=2,
            steps=['write'], files=['a.py'], requires=[], acceptance='verified fixture')
roles = dict(research='findings', planning='plan', architecture='decision',
             implementation='changes', test_design='cases', test_implementation='tests',
             debugging='diagnosis', replanning='revision_plan', documentation='docs')

with tempfile.TemporaryDirectory() as workspace:
    (Path(workspace)/'a.py').write_text('fixture')
    cli('plan', revision=0, tasks=[task])
    cli('next', revision=1, worker='lead')
    contract = cli('preflight', id='A')['contract']
    good = packet('implementation', 'changes', 'edited', worker='lead')
    for bad in [dict(id='B'), dict(worker='other'), dict(role='all'),
                dict(contract='old'), dict(version=2), dict(evidence=' '),
                dict(input={}), dict(output={'changes':' '}), dict(output={'plan':'ok'}),
                dict(output={'changes':'text','approved':True}), dict(delegation='true'),
                dict(input=good['input'] | dict(scope=['../a.py'])),
                dict(input=good['input'] | dict(scope=['b.py'])),
                dict(input=good['input'] | dict(scope=[]))]:
        reject('handoff', **(good | bad))
    rev = 2
    for role, field in roles.items():
        cli('handoff', revision=rev, **packet(role,field,'fixture',worker='lead'))
        rev += 1
        if role == 'implementation':
            (Path(workspace)/'a.py').write_text('new source')
            state = cli('recovery')
            assert not state['project_valid'] and state['stale']==['A']
            assert not state['tasks']['A']['implementation']['valid']
    review = packet('review','verdict','passed','reviewer',delegation=True)
    reject('handoff', **review)
    cli('finish', revision=rev, id='A', worker='lead',
        steps=[dict(step=1,note='written')], evidence='reported fixture')
    rev += 1
    assert cli('recovery')['project_valid']
    reject('verify', id='A', evidence='missing both')
    reject('handoff', **packet('review','verdict','passed','developer',delegation=True))
    reject('handoff', **packet('review','verdict','passed','lead',delegation=True))
    reject('handoff', **packet('review','verdict','passed','reviewer',delegation=False))
    reject('handoff', **packet('review','verdict','passed','reviewer'))
    pending = packet('review','verdict','pending','lead',delegation=False)
    cli('handoff', revision=rev, **pending)
    rev += 1
    assert cli('status')['handoffs']['A']['review']['output']['verdict']=='pending'
    reject('verify', id='A', evidence='not independent')
    cli('handoff', revision=rev, **review)
    rev += 1
    reject('verify', id='A', evidence='missing checks')
    cli('handoff', revision=rev, **packet('verification','checks','failed'))
    rev += 1
    reject('verify', id='A', evidence='failed checks')
    req = dict(jsonrpc='2.0',id=1,method='tools/call',params=dict(
        name='handoff', arguments=dict(revision=rev, **packet('verification','checks','passed'))))
    result = subprocess.check_output([exe,'mcp'],cwd=workspace,text=True,
                                     input=json.dumps(req)+'\n',timeout=10)
    assert not json.loads(result)['result']['isError'],result
    rev += 1
    before = cli('status')
    shutil.rmtree(Path(workspace)/'.salem/cache', ignore_errors=True)
    assert cli('status') == before and before['states']['A']=='reported'
    assert set(before['handoffs']['A']) == set(roles)|{'verification','review'}
    assert cli('verify',revision=rev,id='A',evidence='fixture')["states"]["A"]=="verified"

with tempfile.TemporaryDirectory() as workspace:
    (Path(workspace)/'a.py').write_text('fixture')
    cli('plan', revision=0, tasks=[task])
    cli('claim', revision=1, id='A', worker='one', lease_seconds=300)
    contract = cli('preflight', id='A')['contract']
    reject('handoff', **packet('planning','plan','fixture',worker='other'))
    cli('handoff', revision=2, **packet('planning','plan','fixture',worker='one'))
    assert cli('status')['claims']['A']['worker']=='one'
print('All eleven role handoffs, malformed packets, gates, claims, MCP and cold replay passed')
