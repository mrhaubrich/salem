"""Small deterministic smoke measurements. No paid APIs. Byte counts are not tokens."""
import json,pathlib,subprocess,tempfile,time,statistics
exe=pathlib.Path(__file__).resolve().parents[1]/'target/debug/salem'
with tempfile.TemporaryDirectory() as root:
    def call(op,**kw):
        return subprocess.check_output([exe,op],cwd=root,input=json.dumps(kw),text=True)
    rows=[dict(id=f'T{i}',phase='bench',steps=['apply'],objective=f'Implement {i}',
            importance=2,difficulty=1,acceptance='checked',requires=[]) for i in range(1000)]
    call('plan',tasks=rows,revision=0)
    times=[]
    for i in range(11):
        start=time.perf_counter()
        reply=call('queue',limit=100)
        if i:times.append(1000*(time.perf_counter()-start))
    full=call('queue',limit=100,format='json')
    assert len(full)>len(reply)
    print('QUEUE_100',json.dumps(dict(auto_bytes=len(reply.encode()),json_bytes=len(full.encode()),median_ms=round(statistics.median(times),2))))
