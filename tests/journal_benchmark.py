"""Linux cold and warm status timing and peak RSS on identical journal bytes."""
import argparse
import json
from pathlib import Path
import subprocess
import sys
import tempfile

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('--scale', action='store_true', help='exercise a 1026-event development journal')
parser.add_argument('binaries', nargs='*', type=Path)
args = parser.parse_args()
repo = Path(__file__).resolve().parents[1]
binaries = [p.resolve() for p in args.binaries] or [repo/'target/debug/salem']

# One short-lived Python driver per series keeps child RSS independent of setup.
measure = """
import json, resource, statistics, subprocess, sys, time
expected = json.load(open('expected.json'))
samples = []
for _ in range(int(sys.argv[2])):
    start = time.perf_counter()
    status = subprocess.check_output([sys.argv[1], 'status'])
    samples.append((time.perf_counter() - start) * 1000)
    assert json.loads(status) == expected
if len(samples) > 1:
    samples = samples[10:]
    print('p50/p95 ms', round(statistics.median(samples), 3),
          round(statistics.quantiles(samples, n=100, method='inclusive')[94], 3))
else:
    print('ms', round(samples[0], 3))
print('peak MiB', round(resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss / 1024, 2))
"""

with tempfile.TemporaryDirectory() as d:
    root = Path(d)

    def run(op, **kwargs):
        result = subprocess.check_output([binaries[0], op], cwd=root,
                                         input=json.dumps(kwargs), text=True)
        return json.loads(result)

    count = 1024 if args.scale else 65
    if args.scale:
        plan = json.loads((repo/'development.json').read_text())
        active = next(t for t in plan['tasks'] if t['id'] == 'T18_setup')
        active['steps'] = [f'Inspect module {i}' for i in range(count)]
        run('plan', **plan)
        run('claim', revision=1, id=active['id'], worker='benchmark', lease_seconds=7200)
        owner = dict(id=active['id'], worker='benchmark')
    else:
        task = dict(id='A', phase='one', objective='Exercise replay', acceptance='Checked',
                    steps=[str(i) for i in range(count)], importance=3, difficulty=2, requires=[])
        run('plan', revision=0, tasks=[task])
        run('next', revision=1)
        owner = {}

    for i in range(1, count):
        run('checkpoint', revision=i+1, step=i, note=f'checked {i}', **owner)
    if not args.scale:
        # Stress raw journal bytes separately from logical event count.
        for event in (root/'.salem/events').glob('*.json'):
            with event.open('ab') as output:
                output.write(b' ' * 1024 * 1024)
    run('checkpoint', revision=count+1, step=count, note='last', **owner)
    expected = run('status')
    assert expected['revision'] == count+2
    assert run('context', id=owner.get('id', 'A'))['step'] == count
    (root/'expected.json').write_text(json.dumps(expected))
    cache = root/'.salem/cache/default.sqlite3'
    assert cache.is_file()
    for mode in ['warm', 'cold']:
        if mode == 'cold':
            cache.unlink()
        for binary in binaries:
            print(mode, binary.name, flush=True)
            subprocess.run([sys.executable, '-c', measure, binary, '110' if args.scale else '1'],
                           cwd=root, check=True)
            assert cache.exists() == (mode == 'warm')
