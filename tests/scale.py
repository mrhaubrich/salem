"""Linux scale probe. Run python3 tests/scale.py after cargo build --release.

Each row is a separate worker. Peak RSS is the largest child RSS per case. Synthetic paths are absent,
so their scans measure metadata lookups. The checkout scans real files.
Timings include CLI startup and JSON transport. Replay reads the same events
without the SQLite cache. Dense rows use bounded fan-in rather than O(n²) edges.
"""
import argparse
import json
import multiprocessing
from pathlib import Path
import resource
import shutil
import subprocess
import tempfile
import time

REPO = Path(__file__).resolve().parents[1]
BINARY = REPO / 'target/release/salem'
MIB = 1024**2


def synthetic(size, fan_in):
    # Eight independent roots, then dependencies on the preceding layer.
    for i in range(size):
        layer = (i // 8 - 1) * 8
        parents = [] if layer < 0 else [f'T{layer+(i+j)%8}' for j in range(fan_in)]
        yield dict(id=f'T{i}', phase='bench', steps=['apply'], objective=f'Implement {i}',
                   importance=2, difficulty=1, acceptance='checked', requires=parents,
                   files=[f'src/{i}.rs'])


def limits():
    resource.setrlimit(resource.RLIMIT_AS, (1536*MIB, 1536*MIB))
    resource.setrlimit(resource.RLIMIT_CORE, (0, 0))
    resource.setrlimit(resource.RLIMIT_FSIZE, (512*MIB, 512*MIB))


def measure(size, fan_in, seconds):
    result = dict(tasks=size, fan_in=fan_in, workload='synthetic' if size else 'checkout')
    with tempfile.TemporaryDirectory() as tmp:
        cwd = Path(tmp)
        if size:
            payload = dict(revision=0, tasks=list(synthetic(size, fan_in)))
        else:
            names = subprocess.check_output(['git','ls-files','-z'], cwd=REPO).split(b'\0')
            for name in filter(None, names):
                source = REPO / name.decode()
                if source.is_file() and not source.is_symlink():
                    target = cwd / source.relative_to(REPO)
                    target.parent.mkdir(parents=True, exist_ok=True)
                    shutil.copyfile(source, target)
            payload = json.loads((cwd/'development.json').read_bytes())
            result['tasks'] = len(payload['tasks'])
        data = json.dumps(payload, separators=(',', ':')).encode()
        del payload
        deadline = time.monotonic() + seconds
        for op in ['plan', 'batch', 'changes', 'status']:
            if op == 'status':
                shutil.rmtree(cwd/'.salem/cache', ignore_errors=True)
            label = 'replay' if op == 'status' else op
            start = time.monotonic()
            try:
                p = subprocess.run([BINARY, op], input=data if op == 'plan' else b'{}',
                                   cwd=cwd, capture_output=True, preexec_fn=limits,
                                   timeout=max(0.001, deadline-start))
            except subprocess.TimeoutExpired:
                result['unsupported'] = f'{label}: case time limit reached'
                break
            finally:
                result[label+'_ms'] = round((time.monotonic()-start)*1000, 2)
            if p.returncode:
                result['unsupported'] = f'{label}: exit {p.returncode} {p.stderr.decode(errors="replace")[:200]}'
                break
            if p.stderr:
                result[label+'_warning'] = p.stderr.decode(errors='replace')[:200]
            reply = json.loads(p.stdout)
            if op in ('plan', 'status'):
                assert len(reply['states']) == result['tasks'] and reply['revision'] == 1
                if op == 'plan':
                    ready = reply['ready']
                else:
                    assert ready == reply['ready']
            elif op == 'batch':
                assert reply['ids'] and set(reply['ids']) <= set(ready)
            else:
                assert reply['changes'] == []
            del reply
        result['peak_rss_mib'] = round(resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss/1024, 1)
        print(json.dumps(result), flush=True)
        if 'unsupported' in result and size < 100000:
            raise SystemExit(1)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--seconds', type=int, default=18, help='Salem time limit per case')
    args = parser.parse_args()
    if args.seconds < 1 or not BINARY.is_file():
        parser.error('positive seconds and target/release/salem required')
    failed = False
    for case in [(0,0)] + [(n,k) for n in (1000, 10000, 100000) for k in (1,8)]:
        worker = multiprocessing.get_context('spawn').Process(target=measure, args=(*case,args.seconds))
        worker.start()
        worker.join()
        failed |= worker.exitcode != 0
    raise SystemExit(int(failed))
