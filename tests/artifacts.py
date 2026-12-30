"""SRM009: portable, append-only artifact metadata and explicit offline verification."""
import concurrent.futures
import json
from pathlib import Path
import shutil
import subprocess
import tempfile

exe = Path(__file__).resolve().parents[1] / 'target/debug/salem'


def call(root, action, ok=True, **args):
    result = subprocess.run([exe, 'artifacts', '--json'], cwd=root, capture_output=True,
                            text=True, input=json.dumps(dict(args, action=action)), timeout=20)
    assert (result.returncode == 0) == ok, (action, result.stderr, result.stdout)
    if ok:
        return json.loads(result.stdout)


def metadata(media):
    return dict(origin='fixture', access='project', media_type=media,
                license='CC0-1.0', links=['task:SRM009', 'intent:demo'])


with tempfile.TemporaryDirectory() as temp:
    base = Path(temp)
    src, dst = base/'original', base/'restored'
    src.mkdir()
    assert call(src, 'list')['artifacts'] == [] and not (src/'.salem').exists()
    request = dict(id='preview', revision=1, metadata=metadata('text/html'), source='sample')
    sample = src/'sample'
    sample.write_bytes(b'<script>untrusted()</script>')
    call(src, 'register', False, **request)
    request['authorized'] = True
    for bad in ['../elsewhere', '.git/config', '.salem/cache', str(sample), './sample']:
        call(src, 'register', False, **(request | dict(source=bad)))
    call(src, 'register', False, **(request | dict(revision=2)))
    call(src, 'register', False, **(request | dict(metadata={})))
    call(src, 'register', False, **(request | dict(id='../oops')))
    first = call(src, 'register', **request)
    assert first['availability'] == 'available' and len(first['blake3']) == 64
    assert first == call(src, 'register', **request)
    sample.write_bytes(b'new content')
    call(src, 'register', False, **request)
    with concurrent.futures.ThreadPoolExecutor(max_workers=4) as pool:
        replies = list(pool.map(lambda _: call(src, 'register', **(request | dict(revision=2))), range(4)))
    assert all(r == replies[0] for r in replies)
    assert call(src, 'verify', id='preview')['revision'] == 2
    assert call(src, 'verify', id='preview', revision=1) == first
    assert len(call(src, 'list', id='preview')['artifacts']) == 2
    assert not call(src, 'list', plan_id='different')['artifacts']
    link = metadata('text/html') | dict(origin='https://example.invalid/artifact')
    assert call(src, 'register', id='remote', revision=1, metadata=link)['availability']=='external_unavailable'
    formats = ['image/png','image/svg+xml','text/html','video/mp4','audio/wav','model/gltf-binary',
               'text/x-rust','application/json','application/octet-stream','text/vnd.mermaid','application/pdf']
    for i, mime in enumerate(formats):
        sample.write_bytes(bytes([i, 0, 255]))
        call(src,'register',id=f'asset-{i}',revision=1,metadata=metadata(mime),source='sample',authorized=True)
    sample.unlink()
    shutil.copytree(src/'.salem/artifacts', dst/'.salem/artifacts')
    assert not (dst/'.salem/cache').exists()
    for i, mime in enumerate(formats):
        item = call(dst, 'verify', id=f'asset-{i}')
        assert item['availability'] == 'available' and item['metadata']==metadata(mime)
    assert call(dst,'verify',id='remote')['availability']=='external_unavailable'
    blob = dst / first['path']
    blob.write_bytes(b'corrupt')
    assert call(dst,'verify',id='preview',revision=1)['availability']=='corrupt'
    blob.unlink()
    assert call(dst,'verify',id='preview',revision=1)['availability']=='missing'
    if hasattr(Path,'symlink_to'):
        try:
            blob.symlink_to(exe)
        except OSError:
            pass
        else:
            call(dst,'verify',False,id='preview',revision=1)
            call(dst,'register',False,**(request|dict(source=str(blob.relative_to(dst)))))
            alias=dst/'alias'
            alias.symlink_to(exe)
            call(dst,'register',False,**(request|dict(source='alias',id='outside')))
    rpc = dict(jsonrpc='2.0',id=1,method='tools/call',
               params=dict(name='artifacts',arguments=dict(action='verify',id='preview',revision=1)))
    reply = subprocess.check_output([exe,'mcp'],input=json.dumps(rpc)+'\n',cwd=src,text=True)
    assert json.loads(json.loads(reply)['result']['content'][0]['text'])==first

print('Artifact revisions, concurrent retries, portability, corruption and MCP checks passed')
