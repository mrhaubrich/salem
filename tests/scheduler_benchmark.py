"""Compare full CLI simulations against a baseline binary on the same snapshot."""
import json
from pathlib import Path
import statistics
import subprocess
import sys
import tempfile
import time

current = Path(__file__).resolve().parents[1]/'target/debug/salem'
baseline = Path(sys.argv[1]).resolve()
for policy in ['global', 'strict', 'adaptive']:
    size = 1000 if policy == 'adaptive' else 60
    tasks = [dict(id=f'T{i}', phase=str(i // (size//2)), steps=['apply'],
                  objective=f'Implement {i}', importance=i%5+1, difficulty=1,
                  acceptance='checked', requires=[] if i < size//2 else
                  [f'T{i//2}', f'T{i//3}'][:1+i%2]) for i in range(size)]
    with tempfile.TemporaryDirectory() as root:
        subprocess.run([baseline, 'plan'], cwd=root, check=True, text=True,
                       input=json.dumps(dict(revision=0, policy=policy, tasks=tasks)),
                       stdout=subprocess.DEVNULL)
        expected = subprocess.check_output([baseline, 'simulate'], cwd=root)
        samples = {baseline: [], current: []}
        for i in range(110 if policy == 'adaptive' else 1):
            for exe in list(samples)[::1 if i%2 else -1]:
                start = time.perf_counter()
                actual = subprocess.check_output([exe, 'simulate'], cwd=root)
                elapsed = (time.perf_counter()-start)*1000
                assert actual == expected, (policy, exe)
                if i >= 10:
                    samples[exe].append(elapsed)
        print(policy, size, 'identical simulations')
        for exe, values in samples.items():
            if values:
                print(exe.name, 'median / p95 ms', round(statistics.median(values), 2),
                      round(statistics.quantiles(values, n=100, method='inclusive')[94], 2))
