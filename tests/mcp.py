"""JSON-RPC and cancellation while a real coordinator lock is held."""
import fcntl
import json
import os
from pathlib import Path
import select
import subprocess
import tempfile

exe = Path(__file__).resolve().parents[1]/'target/debug/salem'
with tempfile.TemporaryDirectory() as d:
    root=Path(d)
    with subprocess.Popen([exe,'mcp'],cwd=root,stdin=subprocess.PIPE,stdout=subprocess.PIPE,bufsize=0) as server:
        def send(request):
            text=request if isinstance(request,str) else json.dumps(request)
            server.stdin.write((text+'\n').encode())

        def read():
            assert select.select([server.stdout],[],[],5)[0], 'server stopped responding'
            return json.loads(server.stdout.readline())

        def tool(key,name,**args):
            send(dict(jsonrpc='2.0',id=key,method='tools/call',params=dict(name=name,arguments=args)))

        def result():
            reply=read()['result']
            assert not reply['isError'],reply
            return json.loads(reply['content'][0]['text'])

        server.stdin.write(b'\xff\n')
        malformed = read()
        assert malformed['id'] is None and malformed['error']['code'] == -32700
        assert not (root/'.salem').exists()
        for bad,code in [('{',-32700),([], -32600),({},-32600),
                         (dict(jsonrpc='2.0',id=9,method='missing'),-32601)]:
            send(bad)
            assert read()['error']['code']==code
        tool(1,'plan',revision=0,tasks='bad')
        assert read()['error']['code']==-32602 and not (root/'.salem').exists()
        task=dict(id='A',phase='one',objective='Work',acceptance='check',steps=['do'],
                  requires=[],files=['a.rs'],importance=2,difficulty=1)
        tool(2,'plan',revision=0,tasks=[task])
        assert result()['revision']==1
        tool(3,'next',revision=0)
        assert read()['result']['_meta']['salem/error']=='conflict'
        lock=os.open(root/'.salem',os.O_RDONLY)
        try:
            fcntl.flock(lock,fcntl.LOCK_EX)
            tool('blocked','next',revision=1)
            tool(4,'next',revision=1)
            for key in [4,'blocked']:
                send(dict(jsonrpc='2.0',method='notifications/cancelled',params={'requestId':key}))
            replies=[read(),read()]
            assert {r['id'] for r in replies}=={'blocked',4}
            assert all(r['error']['code']==-32800 for r in replies)
            assert len(list((root/'.salem/events').iterdir()))==1
        finally:
            os.close(lock)
        tool(4,'claim',id='A',worker='agent',lease_seconds=120,revision=1)
        assert result()['claims']['A']['worker']=='agent'
        send(dict(jsonrpc='2.0',method='notifications/cancelled',params={'requestId':4}))
        tool(5,'checkpoint',id='A',worker='agent',revision=2,step=1,note='test')
        ack=result()
        assert ack['revision']==3 and ack['step']==1
        tool(6,'status')
        assert result()['revision']==3
        server.stdin.close()
        assert server.wait(timeout=5)==0
print('Typed errors, queued and lock-wait cancellation, recovery and MCP claims passed')
