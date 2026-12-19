"""Verify the portable development seed and recovery without touching the active plan."""
import json
from pathlib import Path
import shutil
import subprocess
import tempfile

repo = Path(__file__).resolve().parents[1]
binary = repo/'target/debug/salem'
seed = json.loads((repo/'development.json').read_text())


def call(op, **kwargs):
    return json.loads(subprocess.check_output(
        [binary, op, '--json'], input=json.dumps(kwargs), cwd=root, text=True))


with tempfile.TemporaryDirectory() as temp:
    root = Path(temp)/'initial'
    root.mkdir()
    shutil.copy(repo/'backlog.json', root)
    digest = call('migrate', source='backlog.json')['digest']
    for _ in range(2):
        state = call('import', revision=0, source='backlog.json', digest=digest)
        assert len(state['states']) == 28 and state['revision'] == 1
    expected = call('validate', **seed)
    assert expected['ready'][0] == 'T18_setup'
    proposed = seed | {'revision':1}
    assert not call('preview', **proposed)['progress_at_risk']
    state = call('revise', **proposed)
    assert state['states'] == expected['states']
    assert set(state['states'].values()) == {'pending'}
    assert call('next', revision=2)['active']['id'] == 'T18_setup'
    call('checkpoint', revision=3, step=1, note='reconciled')
    before = call('status')
    second = Path(temp)/'recovered'
    shutil.copytree(root/'.salem/events', second/'.salem/events')
    shutil.copy(root/'backlog.json', second)
    root = second
    assert call('status') == before
    call('checkpoint',revision=4,step=2,note='fixture checked')
    result = call('complete',revision=5,evidence='fixture only')
    assert result['states']['T18_setup'] == 'reported'
    batch = call('batch')['ids']
    assert len(batch) == 4 and call('batch',limit=2)['ids'] == batch[:2]
    assert len(call('batch',limit=32)['ids']) > 4
    reserved = set()
    for key in batch:
        paths = set(call('context',id=key)['files'])
        assert paths and reserved.isdisjoint(paths)
        reserved.update(paths)
    assert call('status')['revision'] == 6
print('Self-host import, remaining plan, journal recovery and four-task preview passed')
