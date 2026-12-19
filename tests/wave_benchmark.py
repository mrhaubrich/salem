"""Time an end-to-end forecast with 25 layers, 20 shared resources and 1,000 tasks."""
import json
from pathlib import Path
import statistics
import subprocess
import tempfile
import time

binary = Path(__file__).resolve().parents[1]/'target/release/salem'
with tempfile.TemporaryDirectory() as root:
    tasks = [dict(id=f'T{i:04}', phase='bench', steps=['apply'], objective=f'Work {i}',
                  importance=3, difficulty=1, acceptance='checked', files=[f'f{i}.rs'],
                  resources=[f'db{i%20}'], requires=[] if i<40 else [f'T{i-40:04}'])
             for i in range(1000)]
    subprocess.run([binary,'plan'],input=json.dumps(dict(revision=0,tasks=tasks)),text=True,
                   cwd=root,stdout=subprocess.DEVNULL,check=True)
    samples = []
    request = json.dumps(dict(waves=60,limit=32,effort_budget=20))
    for i in range(12):
        start = time.perf_counter()
        response = subprocess.check_output([binary,'simulate','--json'],cwd=root,
                                           input=request,text=True)
        samples.append((time.perf_counter()-start)*1000)
        result = json.loads(response)
        assert not result['remaining'] and len(result['waves']) == 50
        done = set()
        for wave in result['waves']:
            ids = [int(key[1:]) for key in wave['ids']]
            assert len(ids) == len({n%20 for n in ids}) == 20
            assert all(n not in done and (n < 40 or n-40 in done) for n in ids)
            done.update(ids)
        assert len(done) == 1000
    print('1000 tasks, 50 waves, median ms',round(statistics.median(samples[2:]),2))

    def simulate(**options):
        return subprocess.run([binary, 'simulate', '--json'], cwd=root, text=True,
                              input=json.dumps(dict(waves=100, limit=32, **options)),
                              capture_output=True, check=False)

    events = Path(root)/'.salem/events'
    before = {p.name: p.read_bytes() for p in events.iterdir()}
    constrained = json.loads(simulate(workers=10, unavailable_resources=['db0']).stdout)
    scheduled = [int(k[1:]) for w in constrained['waves'] for k in w['ids']]
    assert all(1 <= len(w['ids']) <= 10 for w in constrained['waves'])
    assert len(scheduled) == len(set(scheduled)) == 950
    assert all(n % 20 for n in scheduled)
    assert len(constrained['remaining']) == 50
    assert constrained['stopped']['T0000'] == dict(reason='unavailable_resource', resource='db0')
    assert constrained['remaining']['T0040']['waiting_for'] == ['T0000']
    for bad in (dict(workers=0), dict(workers=33), dict(workers=True),
                dict(unavailable_resources='db0'), dict(unavailable_resources=['a','a']),
                dict(unavailable_resources=[' '])):
        assert simulate(**bad).returncode != 0
    assert before == {p.name: p.read_bytes() for p in events.iterdir()}
    print('Capacity, unavailable resources, dependency holds and immutable journal passed')
