"""Run python3 tests/overhead.py [--runs 30] [--workflow everyday] with tiktoken.

Each trial seeds the original 22 tasks in an empty temporary directory. Cold
means first use after seeding, not a flushed OS cache. Warm primes status once.
CLI launches per command. MCP keeps one server throughout a trial. Cold MCP
includes startup and discovery. Schema traffic is reported once, separately.
Timing excludes seed, independent status verification, teardown and tokenization.
Counts exclude line endings. Payloads are included in replies, so don't add them
again. The legacy default runs nine calls. Everyday runs start and finish only.
"""
import argparse
import hashlib
import json
import math
import platform
import statistics
import subprocess
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SEED = (ROOT / 'development.json').read_bytes()
LEGACY = [
    ('status', {}), ('changes', {}), ('audit', {}), ('batch', {}),
    ('next', dict(revision=1)), ('context', dict(id='T18_setup')),
    ('checkpoint', dict(revision=2, step=1, note='fixture')),
    ('checkpoint', dict(revision=3, step=2, note='fixture')),
    ('complete', dict(revision=4, evidence='fixture')),
]
EVERYDAY = [
    ('start', dict(revision=1)),
    ('finish', dict(revision=2, id='T18_setup', evidence='fixture')),
]
WORKFLOWS = {'legacy': LEGACY, 'everyday': EVERYDAY}


def encode(value):
    return json.dumps(value, separators=(',', ':'), ensure_ascii=False)


def trial(binary, mode, warm, workflow):
    traffic = {'requests': [], 'replies': [], 'payloads': [], 'discovery': [], 'schema': []}
    with tempfile.TemporaryDirectory() as cwd:
        def cli(op, body):
            return subprocess.check_output([binary, op, '--json'], cwd=cwd,
                input=body, text=True, timeout=30, stderr=subprocess.PIPE).rstrip('\n')

        state = json.loads(cli('plan', SEED.decode()))
        if len(state['states']) != 22 or state['revision'] != 1:
            raise ValueError('expected fresh 22-task plan')
        server = None
        seq = 0

        def rpc(method, params, discovery=False):
            nonlocal seq
            seq += 1
            request = encode(dict(jsonrpc='2.0', id=seq, method=method, params=params))
            server.stdin.write(request + '\n')
            server.stdin.flush()
            reply = server.stdout.readline().rstrip('\n')
            obj = json.loads(reply)
            if obj.get('id') != seq or 'error' in obj:
                raise RuntimeError(reply)
            if discovery:
                traffic['discovery'].append(request)
                traffic['schema' if method == 'tools/list' else 'discovery'].append(reply)
            else:
                traffic['requests'].append(request)
                traffic['replies'].append(reply)
            return obj['result']

        def invoke(op, args):
            if mode == 'cli':
                body = encode(args)
                payload = cli(op, body)
                traffic['requests'].append(body)
                traffic['replies'].append(payload)
            else:
                result = rpc('tools/call', dict(name=op, arguments=args))
                payload = result['content'][0]['text']
                if result['isError']:
                    raise RuntimeError(payload)
            traffic['payloads'].append(payload)
            return json.loads(payload)

        start = time.perf_counter()
        try:
            if mode == 'mcp':
                command = [binary, 'mcp']
                if workflow == 'everyday':
                    command.append('--everyday')
                server = subprocess.Popen(command, cwd=cwd, text=True,
                    stdin=subprocess.PIPE, stdout=subprocess.PIPE)
                rpc('initialize', dict(protocolVersion='2025-06-18', capabilities={},
                    clientInfo=dict(name='baseline', version='1')), True)
                notice = encode(dict(jsonrpc='2.0', method='notifications/initialized'))
                server.stdin.write(notice + '\n')
                traffic['discovery'].append(notice)
                rpc('tools/list', {}, True)
            if warm:
                invoke('status', {})
                for key in ('requests', 'replies', 'payloads'):
                    traffic[key].clear()
                start = time.perf_counter()
            for op, args in WORKFLOWS[workflow]:
                result = invoke(op, args)
                if op == 'next' and result['active']['id'] != 'T18_setup':
                    raise ValueError('unexpected work selected')
                if op == 'start' and result['task']['id'] != 'T18_setup':
                    raise ValueError('unexpected task in start')
            elapsed = (time.perf_counter() - start) * 1000
            revision = 3 if workflow == 'everyday' else 5
            if workflow == 'everyday':
                if result['reported'] is not True or result['revision'] != revision:
                    raise ValueError('finish did not report the task')
            elif result['reported'] != 1 or result['active'] is not None or result['revision'] != revision:
                raise ValueError('incomplete workflow')
            # Query the same journal through a separate CLI process outside the
            # measured exchange. A compact acknowledgement alone proves little.
            state = json.loads(cli('status', '{}'))
            if (state['revision'] != revision or state['active'] is not None
                    or state['states']['T18_setup'] != 'reported' or state['reported'] != 1
                    or state['progress']['recorded_steps'] != 2 or state['progress']['verified_effort'] != 0):
                raise ValueError('workflow did not persist equivalent completion evidence')
            return elapsed, traffic
        finally:
            if server:
                server.stdin.close()
                try:
                    server.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    server.kill()
                    server.wait()
                    raise
                server.stdout.close()
                if server.returncode:
                    raise RuntimeError('MCP server failed')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--runs', type=int, default=30)
    parser.add_argument('--workflow', choices=WORKFLOWS, default='legacy', nargs='?', const='everyday')
    parser.add_argument('--binary', type=Path, default=ROOT/'target/release/salem')
    args = parser.parse_args()
    if args.runs < 1:
        parser.error('runs must be positive')
    binary = args.binary.resolve(strict=True)
    try:
        import tiktoken
        encoder = tiktoken.get_encoding('o200k_base')
    except Exception as error:
        encoder = None
        unavailable = str(error)
    report = dict(runs=args.runs, os=platform.platform(), python=platform.python_version(),
        binary_sha256=hashlib.sha256(binary.read_bytes()).hexdigest(),
        seed_sha256=hashlib.sha256(SEED).hexdigest(), workflow=args.workflow,
        operations=[op for op, _ in WORKFLOWS[args.workflow]],
        tokenizer='o200k_base' if encoder else 'unavailable: ' + unavailable)
    failed = False
    for mode in ('cli', 'mcp'):
        for warm in (False, True):
            times, errors, sizes = [], [], {}
            for _ in range(args.runs):
                try:
                    elapsed, traffic = trial(binary, mode, warm, args.workflow)
                except Exception as error:
                    errors.append(str(error))
                    failed = True
                    continue
                times.append(elapsed)
                for key, messages in traffic.items():
                    sizes.setdefault(key + '_bytes', []).append(sum(len(m.encode()) for m in messages))
                    if encoder:
                        sizes.setdefault(key + '_tokens', []).append(
                            sum(len(encoder.encode_ordinary(m)) for m in messages))
            report[mode + ('_warm' if warm else '_cold')] = dict(
                successes=len(times), failures=errors,
                p50_ms=round(statistics.median(times), 3) if times else None,
                p95_ms=round(sorted(times)[math.ceil(.95*len(times))-1], 3) if times else None,
                median_per_trial={k: statistics.median(v) for k, v in sizes.items()})
    print(json.dumps(report, indent=2))
    return int(failed)


if __name__ == '__main__':
    raise SystemExit(main())
