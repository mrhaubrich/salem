"""Every invocation is a new process sharing a disposable coordinator."""
import concurrent.futures, json, os, subprocess, tempfile, time
from pathlib import Path

exe=Path(__file__).resolve().parents[1]/'target/debug/salem'

def call(action, *, ok=True, mcp=False, **data):
    payload=dict(action=action,**data)
    if mcp:
        payload=dict(jsonrpc='2.0',method='tools/call',id=1,
                     params=dict(name='guard',arguments=dict(report=payload)))
    p=subprocess.run([exe,'mcp' if mcp else 'guard'],cwd=root,input=json.dumps(payload),
                     capture_output=True,text=True,env=dict(os.environ,CI='1'),timeout=15)
    if mcp:
        r=json.loads(p.stdout)['result']
        assert bool(r.get('isError'))!=ok,r
        if ok:return json.loads(r['content'][0]['text'])
    else:
        assert "panicked" not in p.stderr,p.stderr
        assert (p.returncode==0)==ok,p.stderr
        if ok:return json.loads(p.stdout)

with tempfile.TemporaryDirectory() as root:
    window=dict(until=int(time.time())+600,limits=dict(credits=3,concurrency=1))
    call('open',mcp=True,ok=False,**window)
    call('open',**window)
    call('open',ok=False,**window)
    spec=dict(task='T',role='review',estimate=dict(credits=2,usd_micros=0))
    def reserve(i):return call('reserve',id=str(i),**spec)['decision']
    with concurrent.futures.ThreadPoolExecutor(4) as pool:
        results=list(pool.map(reserve,range(8)))
    assert results.count('reserved')==1 and results.count('defer')==7
    i=results.index('reserved')
    assert reserve(i)=='already_reserved'
    call("settle",id=str(i),actual=dict(credits=1,usd_micros=2**64-1),ok=False)
    call("reserve",id="big",task="T",role="test",estimate=dict(credits=0,usd_micros=2**64-1),ok=False)
    s=call('status',mcp=True)
    assert s['available']==dict(credits=1,usd_micros=None,concurrency=0)
    assert str(i) in s['outstanding']
    for _ in range(2):
        s=call('settle',id=str(i),actual=dict(credits=2,usd_micros=1))
        assert s['by_role']['review']['consumed']['credits']==2
    call('settle',id=str(i),actual=dict(credits=0,usd_micros=0),ok=False)
    assert reserve(10)=='defer'
    def failure(n,k='implementation',task='T',**kw):
        return call('failure',id=str(n),task=task,kind=k,**kw)['decision']
    assert failure(1)=='checkpoint'
    assert failure(2,evidence='E1')==failure(2,evidence='E1')=='retry'
    assert failure(3,evidence='E1')=='checkpoint'
    assert failure(4,'context','U')=='retrieve'
    assert failure(5,'capability','V')=='seek_authorization'
    call('failure',id='6',task='V',kind='capability',authorized=True,mcp=True,ok=False)
    assert failure(6,'capability','V',authorized=True)=='request_reservation'
    assert [failure(n,'interrupted','W',transient=True) for n in range(7,11)]==['retry']*3+['checkpoint']
    assert failure(11,'quota','X')=='defer'
with tempfile.TemporaryDirectory() as root:
    assert reserve(1)=='defer'
    call('open',until=int(time.time())+600,limits=dict(usd_micros=1))
    spec['estimate']['usd_micros']=2
    assert reserve(1)=='defer'
print('Atomic budget, restart, replay, failure and authorization checks passed')
if os.name=='posix':
    with tempfile.TemporaryDirectory() as root:
        folder=Path(root)/'.salem'
        folder.symlink_to(root)
        call('status',ok=False)
        folder.unlink()
        folder.mkdir()
        (folder/'guard.sqlite').symlink_to(Path(root)/'other')
        call('status',ok=False)
        assert not (Path(root)/'other').exists()
