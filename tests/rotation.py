"""SRM020. Measure serialized response sizes and reconstruct every field."""
import json
import subprocess
import tempfile
from pathlib import Path

exe=Path(__file__).resolve().parents[1]/'target/debug/salem'
def call(op='context',ok=True,**args):
    p=subprocess.run([exe,op,'--json'],input=json.dumps(args),text=True,
                     capture_output=True,cwd=root,timeout=30)
    assert (p.returncode==0)==ok,(p.stderr,p.stdout[:100])
    return json.loads(p.stdout) if ok else p.stderr.removeprefix('Error: ')

with tempfile.TemporaryDirectory() as d:
    root=Path(d)
    src=root/'common.py'
    code='def shared():\n'+''.join(f'    value_{i} = {i}\n' for i in range(180))
    src.write_text(code+'def small(): return 1\n')
    task=dict(phase='p',objective='Use shared',steps=['test'],requires=[],
              importance=2,difficulty=1,acceptance='ok',files=['common.py'])
    call('plan',revision=0,tasks=[dict(task,id=k) for k in 'AB'])
    scope=dict(access='grant1',provider='local',index='v1')
    args=dict(id='A',session='s',role='implementation',reuse=scope,symbols=['shared','small'])
    first=call(**args)
    cache={r['receipt']:r['code'] for r in first['excerpts']}
    other=args|dict(id='B',role='review')
    warm=other|dict(retained=list(cache))
    full=call(**other)
    compact=call(**warm)
    assert all('code' not in x for x in compact['excerpts'])
    for r in compact['excerpts']:
        r['code']=cache[r['receipt']]
    assert compact['excerpts']==full['excerpts']
    assert compact|dict(fingerprint=full['fingerprint'])==full
    def size(request):
        return json.loads(call(ok=False,**request,budget_tokens=1))['required']['budget_tokens']
    cold_tokens,warm_tokens=size(other),size(warm)
    assert warm_tokens<cold_tokens
    print('o200k response tokens full vs retained:',cold_tokens,warm_tokens)
    for change in [dict(session='new')]+[dict(reuse=scope|{k:'changed'}) for k in scope]:
        assert all('code' in r for r in call(**(warm|change))['excerpts'])
    for bad in [dict(session=''),dict(reuse={}),dict(retained=['bad'])]:
        call(ok=False,**(warm|bad))
    src.write_text(code+'def small(): return 2\n')
    rows={r['symbol']:r for r in call(**warm)['excerpts']}
    assert 'code' not in rows['shared'] and 'return 2' in rows['small']['code']
    rpc=dict(jsonrpc='2.0',id=1,method='tools/call',params=dict(name='context',arguments=warm))
    response=subprocess.check_output([exe,'mcp'],input=json.dumps(rpc)+'\n',text=True,cwd=root)
    assert json.loads(json.loads(response)['result']['content'][0]['text'])==call(**warm)
    assert call('status')['revision']==1
