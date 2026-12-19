"""Compare forced misses and warm MCP lookups, optionally over a project-scale corpus."""
import argparse
import json
from pathlib import Path
import statistics
import subprocess
import tempfile
import time

repo = Path(__file__).resolve().parents[1]
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('--scale', action='store_true', help='include Salem sources and 10,000 Python declarations')
parser.add_argument('binary', nargs='?', type=Path, default=repo/'target/debug/salem')
options = parser.parse_args()
binary = options.binary.resolve()

with tempfile.TemporaryDirectory() as d:
    root = Path(d)
    files = {}
    if options.scale:
        for source in sorted((repo/'src').glob('*.rs')):
            files[source.name] = source.read_text()
    for module in range(10 if options.scale else 1):
        files[f'sample{module}.py'] = ''.join(f'def f{i}(): return {module*1000+i}\n'
                                                for i in range(1000))

    def write_sources(version):
        for name, body in files.items():
            suffix = f'// {version:03}\n' if name.endswith('.rs') else ''
            if options.scale and name.endswith('.py'):
                # A changed return value exposes stale excerpt bodies, not just timing.
                body = body.replace('def f999(): return ', f'def f999(): return {version} + ')
            elif name.endswith('.py'):
                suffix = f'# {version:03}\n'
            (root/name).write_text(body + suffix)

    write_sources(0)
    task = dict(id='A', phase='one', objective='Inspect sample', acceptance='Checked',
                steps=['inspect'], importance=3, difficulty=2, requires=[], files=list(files))
    subprocess.run([binary, 'plan'], cwd=d, text=True, check=True, capture_output=True,
                   input=json.dumps(dict(revision=0, tasks=[task])))
    for mode in ['miss', 'hit']:
        with subprocess.Popen([binary, 'mcp'], cwd=d, text=True, stdin=subprocess.PIPE,
                              stdout=subprocess.PIPE) as server:
            samples = []
            for i in range(110):
                version = i if mode == 'miss' else 109
                if mode == 'miss':
                    write_sources(version)
                symbols = ['f999', 'tokens'] if options.scale else ['f999']
                args = dict(name='context', arguments=dict(id='A', symbols=symbols))
                req = json.dumps(dict(jsonrpc='2.0', id=i+1, method='tools/call', params=args))
                start = time.perf_counter()
                print(req, file=server.stdin, flush=True)
                response = server.stdout.readline()
                samples.append((time.perf_counter()-start)*1000)
                reply = json.loads(response)
                assert reply['id'] == i+1 and not reply['result']['isError'], reply
                rows = json.loads(reply['result']['content'][0]['text'])['excerpts']
                if options.scale:
                    assert len(rows) == 11
                    for j, row in enumerate(rows[:10]):
                        assert row['file'] == f'sample{j}.py' and row['line'] == 1000
                        assert row['code'] == f'def f999(): return {version} + {j*1000+999}'
                    assert rows[-1]['file'] == 'source.rs' and rows[-1]['symbol'] == 'tokens'
                    assert rows[-1]['code'].startswith('pub fn tokens(')
                else:
                    assert rows[0]['code'] == 'def f999(): return 999'
            measured = samples[10:]
            print(mode, 'p50/p95 ms', round(statistics.median(measured), 3),
                  round(statistics.quantiles(measured, n=100, method='inclusive')[94], 3))
            status = Path(f'/proc/{server.pid}/status')
            if status.is_file():
                peak = next(line for line in status.read_text().splitlines() if line.startswith('VmHWM:'))
                print('peak MiB', round(int(peak.split()[1])/1024, 2))
            server.stdin.close()
            assert server.wait(timeout=5) == 0
