"""Compare profiles, cancellation and CLI/MCP wire semantics in disposable plans."""
import json
import os
from pathlib import Path
import subprocess
import tempfile

exe = Path(__file__).resolve().parents[1] / 'target/debug/salem'
task = dict(id='A', phase='one', objective='Work', acceptance='checked',
            steps=['implement', 'test'], files=['x.py'], requires=[], importance=2, difficulty=1)


def rpc(i, name, **args):
    return dict(jsonrpc='2.0', id=i, method='tools/call', params=dict(name=name, arguments=args))


def run(root, requests, everyday=True):
    server = [exe, 'mcp'] + (['--everyday'] if everyday else [])
    text = ''.join(json.dumps(x)+'\n' for x in requests)
    out = subprocess.check_output(server, cwd=root, text=True, input=text, timeout=15)
    return [json.loads(line) for line in out.splitlines()]


def payload(response):
    assert 'error' not in response and not response['result']['isError'], response
    return json.loads(response['result']['content'][0]['text'])


with tempfile.TemporaryDirectory() as d:
    root = Path(d)
    discover = dict(id=1, jsonrpc='2.0', method='tools/list')
    catalog = run(root, [discover])[0]['result']['tools']
    legacy = run(root, [discover], False)[0]['result']['tools']
    assert {x['name'] for x in catalog} == {'advise','plan','status','start','resume','progress','finish','revise'}
    assert {'claim','batch','context','next','checkpoint'} <= {x['name'] for x in legacy}
    assert len(json.dumps(catalog)) < len(json.dumps(legacy))
    for bad in [rpc(1,'next',revision=1), rpc(2,'start',parallel=False),
                rpc(3,'start',parallel=33),rpc(4,'start',limit=0),rpc(5,'start',unknown=1),
                rpc(6,'progress',revision=2,steps=[{'step':1}]),
                rpc(7,'finish',revision=3,evidence='ok',steps=[{'step':0,'note':'bad'}])]:
        assert run(root, [bad])[0]['error']['code']==-32602
    assert not (root/'.salem').exists()
    plan = dict(revision=0, tasks=[task])
    assert payload(run(root, [rpc(1,'plan',**plan)])[0])['revision']==1
    if os.name=='posix':
        import fcntl
        with_lock = os.open(root/'.salem', os.O_RDONLY)
        try:
            fcntl.flock(with_lock, fcntl.LOCK_EX)
            replies = run(root, [rpc(1,'start', revision=1), dict(jsonrpc='2.0',
                method='notifications/cancelled',params=dict(requestId=1))])
            assert replies[0]['error']['code']==-32800, replies
            assert len(list((root/'.salem/events').iterdir()))==1
        finally:
            os.close(with_lock)
    # Make sure ancestor discovery cannot accidentally select the MCP plan.
    with tempfile.TemporaryDirectory() as other:
        def cli(command, **args):
            return json.loads(subprocess.check_output([exe,command,'--json'],
                              cwd=other,input=json.dumps(args),text=True))
        cli('plan', **plan)
        for name,args in [('start',dict(revision=1)),('status',dict()),
                          ('progress',dict(step=1,note='implemented',id='A',revision=2)),
                          ('finish',dict(evidence='tested',task_id='A',revision=3))]:
            via_mcp = payload(run(root,[rpc(2,name,**args)])[0])
            if name!='status':
                assert via_mcp == cli(name,**args), via_mcp
            else:
                assert via_mcp['revision']==2
        assert via_mcp['reported'] is True
print('Everyday discovery, validation, cancellation, legacy profile and CLI parity passed')

with tempfile.TemporaryDirectory() as d:
    args=dict(task=task,role='review',catalog=dict(availability='current',
              models=[dict(id='example',tier=1,available=True)]))
    expected=json.loads(subprocess.check_output([exe,'advise'],input=json.dumps(args),text=True,cwd=d))
    for everyday in (False,True):
        assert payload(run(d,[rpc(1,'advise',**args)],everyday)[0])==expected
    assert not list(Path(d).iterdir())
