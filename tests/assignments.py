"""Real detached worker, expiring leases and single-use Git submissions."""
from concurrent.futures import ThreadPoolExecutor
import json
from pathlib import Path
import shutil
import subprocess
import tempfile
import time

exe = Path(__file__).resolve().parents[1] / 'target/debug/salem'


def git(directory, *args):
    return subprocess.check_output(
        ['git', '-c', 'user.name=test', '-c', 'user.email=test@example.invalid', *args],
        cwd=directory, text=True).strip()


def invoke(op, **args):
    return subprocess.run([exe, op, '--json'], input=json.dumps(args), cwd=root,
                          text=True, capture_output=True)


def run(op, fail=False, **args):
    result = invoke(op, **args)
    assert (result.returncode != 0) == fail, (op, result.stderr, result.stdout[:200])
    if not fail:
        return json.loads(result.stdout)


with tempfile.TemporaryDirectory() as temp:
    root = Path(temp) / 'repo'
    output = Path(temp) / 'workers'
    root.mkdir()
    output.mkdir()
    git(root, 'init', '-q')
    git(root, 'commit', '--allow-empty', '-qm', 'base')
    task = dict(id='A', phase='main', objective='Work', acceptance='tested',
                importance=3, difficulty=2, steps=['implement'], requires=[], files=['work.rs'])
    run('plan', revision=0, tasks=[task])
    base = run('isolate', revision=1, directory=str(output))['base']
    owner = dict(id='A', worker='one')
    run('claim', True, revision=1, base='wrong', lease_seconds=60, **owner)
    lease = run('claim', revision=1, base=base, lease_seconds=60, **owner)['claims']['A']
    assert lease['assignment'] == dict(base=base, revision=2)
    worker = output / 'A'
    (worker / 'work.rs').write_text('fn work() {}')
    git(worker, 'add', 'work.rs')
    git(worker, 'commit', '-qm', 'result')
    commit = git(worker, 'rev-parse', 'HEAD')
    (worker / 'extra').write_text('out of scope')
    git(worker, 'add', 'extra')
    git(worker, 'commit', '-qm', 'wrong')
    bad = git(worker, 'rev-parse', 'HEAD')
    state = run('checkpoint', revision=2, step=1, note='implemented', **owner)
    shutil.rmtree(root / '.salem/cache')
    assert run('status') == state
    result = dict(revision=3, assignment_revision=2, commit=commit, evidence='tested', **owner)
    run('complete', True, revision=3, evidence='missing return', **owner)
    for field in [dict(commit=bad), dict(commit=base), dict(worker='other'),
                  dict(assignment_revision=1)]:
        run('complete', True, **(result | field))
    git(root, 'commit', '--allow-empty', '-qm', 'base changed')
    run('complete', True, **result)
    assert run('status') == state
    git(root, 'checkout', '--detach', '-q', base)
    with ThreadPoolExecutor(2) as workers:
        replies = list(workers.map(lambda _: invoke('complete', **result), range(2)))
    assert sorted(p.returncode == 0 for p in replies) == [False, True]
    receipt = json.loads(next(p.stdout for p in replies if not p.returncode))
    assert receipt['submission']['commit'] == commit and receipt['submission']['requires_verification']
    assert git(root, 'rev-parse', 'HEAD') == base
    shutil.rmtree(root / '.salem/cache')
    assert run('status')['states']['A'] == 'reported'
    run('complete', True, **(result | dict(revision=4)))
    run('invalidate', id='A', revision=4, note='rework')
    lease = run('claim', revision=5, base=base, lease_seconds=1, **owner)['claims']['A']
    time.sleep(max(0, lease['until'] - time.time() + 0.05))
    taken = run('takeover', revision=6, worker='two', id='A', lease_seconds=60, note='reconciled')
    assert taken['claims']['A']['assignment'] == dict(base=base, revision=7)
    run('checkpoint', revision=7, id='A', worker='two', step=1, note='rechecked')
    result.update(revision=8, assignment_revision=6)
    run('complete', True, **result)
    result.update(worker='two')
    run('complete', True, **result)
    result.update(assignment_revision=7)
    assert run('complete', **result)['revision'] == 9
print('Git assignment base, scoped submission, lease transfer, one winner and replay passed')
