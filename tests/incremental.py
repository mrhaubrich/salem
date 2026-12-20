"""Confirm cached declarations agree with journal replay after filesystem changes."""
import json
import os
from pathlib import Path
import subprocess
import tempfile
import time

exe = Path(__file__).resolve().parents[1] / 'target/debug/salem'
with tempfile.TemporaryDirectory() as directory:
    root = Path(directory)
    def run(op, **kwargs):
        return json.loads(subprocess.check_output([exe, op, '--json'], cwd=root,
                          input=json.dumps(kwargs), text=True))

    file = root/'api.py'
    original = 'def answer(x): return x\n'
    file.write_text(original)
    task = dict(id='A', phase='one', objective='edit', acceptance='passes',
                files=['api.py'], steps=['edit'], requires=[], importance=2, difficulty=2)
    run('plan', revision=0, tasks=[task])
    start = time.perf_counter()
    for _ in range(10):
        assert run('changes')['changes'] == []
    print('Mean scan including CLI startup (ms)', round((time.perf_counter()-start)*100, 3))

    def compare(kind):
        result = run('changes')
        assert result['changes'][0]['kind'] == kind, result
        for db in (root/'.salem/cache').glob('*.sqlite*'):
            db.write_bytes(b'broken cache')
        assert run('changes') == result

    before = file.stat()
    file.write_text(original.replace('x','y'))
    os.utime(file, ns=(before.st_atime_ns, before.st_mtime_ns))
    compare('modified')
    file.write_text(original)
    moved = file.rename(root/'other.py')
    compare('deleted')
    if os.name == 'posix':
        assert run('changes')['changes'][0]['destination'] == 'other.py'
    moved.unlink()
    compare('deleted')
    assert run('changes')['changes'][0]['destination'] is None
print('Incremental change checks passed')
