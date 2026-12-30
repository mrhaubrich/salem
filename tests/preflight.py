"""On-demand enrichment must not rewrite task contracts or work in progress."""
import json, subprocess, tempfile
from pathlib import Path

binary = Path(__file__).resolve().parents[1]/'target/debug/salem'

def call(op, **args):
    return json.loads(subprocess.check_output([binary, op, '--json'], cwd=root, text=True, input=json.dumps(args)))

with tempfile.TemporaryDirectory() as root:
    a = dict(id='A',phase='core',steps=['edit'],requires=[],objective='edit',acceptance='checked',importance=3,difficulty=2)
    b = dict(a,id='B',requires=['A'],routing={'implementation':{'tier':4}})
    call('plan',revision=0,tasks=[a,b])
    before = call('export-plan')
    first = call('preflight',id='A')
    assert first['eligible'] and len(first['routing']['roles'])==11
    assert call('preflight',id='A',known=first['fingerprint'])['unchanged']
    assert 'unchanged' not in call('preflight',id='A',known=first['fingerprint'],runtime={'delegation':False})
    blocked=call('preflight',id='B')
    assert not blocked['eligible'] and blocked['waiting_for']==['A']
    assert blocked['routing']['roles']['implementation']['tier']==4
    assert call('start',revision=1)['task']['preflight']['contract']==first['contract']
    assert call('resume')['task']['preflight']['contract']==first['contract']
    assert call('export-plan')==before and call('status')['revision']==2
    req=dict(jsonrpc='2.0',id=1,method='tools/call',params=dict(name='preflight',arguments={'id':'A'}))
    result=subprocess.check_output([binary,'mcp'],cwd=root,text=True,input=json.dumps(req)+'\n')
    assert json.loads(json.loads(result)['result']['content'][0]['text'])==call('preflight',id='A')
print('Preflight defaults, overrides, reuse, invalidation and MCP parity passed')
