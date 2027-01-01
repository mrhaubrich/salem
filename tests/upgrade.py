"""Exercise both binaries on a disposable project and restore a pre-upgrade backup."""
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

if len(sys.argv)==1:
    old=new=Path(__file__).resolve().parents[1]/'target/debug/salem'
else:
    old, new = [Path(arg).resolve() for arg in sys.argv[1:]]
with tempfile.TemporaryDirectory() as tmp:
    project = Path(tmp)/'project'
    project.mkdir()
    journal = project/'.salem'
    backup = Path(tmp)/'backup'

    def call(binary, op, **args):
        return json.loads(subprocess.check_output(
            [binary, op], cwd=project, text=True, input=json.dumps(args)))

    task = dict(id='A', phase='test', objective='Test upgrade', steps=['one', 'two'],
                acceptance='Checked', importance=2, difficulty=1, requires=[])
    call(old, 'plan', revision=0, tasks=[task])
    call(old, 'next', revision=1)
    call(old, 'checkpoint', revision=2, step=1, note='before upgrade')
    before = call(old, 'status')
    shutil.copytree(journal, backup)
    assert call(new, 'status') == before
    shutil.rmtree(journal/'cache')
    assert call(new, 'status') == before
    call(new, 'checkpoint', revision=3, step=2, note='after upgrade')
    after = call(new, 'status')
    assert after['revision'] == 4 and after['active']['step'] == 2
    if old != new:
        # Ordinary schema 8 checkpoints remain readable on both peers.
        if subprocess.run([old,'--version'],capture_output=True,text=True).stdout.strip() == 'salem 0.7.0':
            assert call(old,'status') == after
            call(new,'complete',revision=4,durable=True,evidence='schema 10')
            for cold in [False, True]:
                if cold:
                    shutil.rmtree(journal/'cache',ignore_errors=True)
                assert subprocess.run([old,'status'],cwd=project,capture_output=True).returncode != 0
            assert call(new,'recovery')['project_valid']
            journal.rename(Path(tmp)/'schema10')
            shutil.copytree(backup,journal)
            call(new,'checkpoint',revision=3,step=2,note='after upgrade')
        elif subprocess.run([old,'--version'],capture_output=True,text=True).stdout.strip() == 'salem 0.6.0':
            assert call(old,'status') == after
            with tempfile.TemporaryDirectory() as clone:
                release = dict(id='R',objective='upgrade',milestones={'one':['A']})
                req = dict(revision=0,tasks=[task],releases=[release])
                subprocess.run([new,'plan'],input=json.dumps(req),text=True,cwd=clone,check=True,capture_output=True)
                for cold in [False,True]:
                    if cold:
                        shutil.rmtree(Path(clone)/'.salem/cache',ignore_errors=True)
                    assert subprocess.run([old,'status'],cwd=clone,capture_output=True).returncode != 0
        elif subprocess.check_output([old,'--version'],text=True).strip() in ('salem 0.8.0','salem 0.9.0','salem 0.10.0','salem 0.11.0','salem 0.12.0','salem 0.13.0','salem 0.14.0','salem 0.15.0','salem 0.16.0','salem 0.17.0','salem 0.18.0','salem 0.19.0','salem 0.20.0','salem 1.0.0'):
            assert call(old,'status') == after
        else:
            assert subprocess.run([old,'status'],cwd=project,capture_output=True).returncode != 0
    shutil.rmtree(journal/'cache')
    assert call(new, 'status') == after
    journal.rename(Path(tmp)/'post-upgrade')
    shutil.copytree(backup, journal)
    assert call(old, 'status') == before == call(new, 'status')
    print('Upgrade, downgrade, cold replay and backup restoration passed')

# Mixed 1/2/3/4 history. Force a real OS write failure before publication,
# then leave scratch files like a terminated previous process with a reused PID.
with tempfile.TemporaryDirectory() as tmp:
    project=Path(tmp)/'mixed'
    project.mkdir()
    journal=project/'.salem'
    events=journal/'events'
    fixture=Path(__file__).resolve().parent/'fixtures/alpha1'
    shutil.copytree(fixture,events)
    backup=Path(tmp)/'original'
    shutil.copytree(journal,backup)
    original={f.name:f.read_bytes() for f in (backup/'events').glob('*.json')}
    before=call(new,'status')
    assert before['revision']==3 and before['active']['step']==1
    payload=json.dumps(dict(revision=3,step=2,note='mixed upgrade',operation_id='first-new'))
    failure="""import os, resource, signal, sys
signal.signal(signal.SIGXFSZ,signal.SIG_IGN)
resource.setrlimit(resource.RLIMIT_FSIZE,(32,32))
os.execv(sys.argv[1],sys.argv[1:])
"""
    p=subprocess.run([sys.executable,'-c',failure,new,'checkpoint'],input=payload,
                     cwd=project,text=True,capture_output=True)
    assert p.returncode!=0 and call(new,'status')==before
    assert {f.name:f.read_bytes() for f in events.iterdir()}==original
    # A failed backup must not be promoted to the recovery point.
    assert not (journal/'before-v5-default').exists()
    assert list(journal.glob('.saving-default-*'))
    interrupted="""import os, pathlib, sys
for suffix in ['.tmp','.0.tmp']:
    path=pathlib.Path('.salem/events')/('.'+str(os.getpid())+suffix)
    path.write_bytes(b'partial')
os.execv(sys.argv[1],sys.argv[1:])
"""
    out=subprocess.check_output([sys.executable,'-c',interrupted,new,'checkpoint'],
                                input=payload,cwd=project,text=True)
    assert json.loads(out)['revision']==4
    saved=journal/'before-v5-default'/'events'
    assert {f.name:f.read_bytes() for f in saved.glob('*.json')}==original
    assert [f.read_bytes() for f in events.glob('*.tmp')]==[b'partial']*2
    # Model a kill after linking the final event but before scratch cleanup.
    (events/'.unlinked.tmp').hardlink_to(events/'00000004.json')
    shutil.rmtree(journal/'cache')
    assert call(new,'checkpoint',**json.loads(payload))['revision']==4
    call(new,'complete',revision=4,evidence='tested')
    call(new,'verify',revision=5,id='A',evidence='reviewed')
    call(new,'patch',revision=6,upsert=[task | dict(id='B',files=['future.rs'])])
    latest=call(new,'claim',revision=7,id='B',worker='worker',lease_seconds=600)
    assert {body.get('format',body['schema']) for f in events.glob('*.json') for body in [json.loads(f.read_text())['body']]}=={1,2,3,4}
    shutil.rmtree(journal/'cache')
    assert call(new,'status')==latest
    assert all((events/name).read_bytes()==data for name,data in original.items())
    # Simulate restoring an incomplete newer backup. Preserve the failed tree.
    last=events/'00000008.json'
    last.write_bytes(last.read_bytes()[:80])
    p=subprocess.run([new,'status'],cwd=project,capture_output=True)
    assert p.returncode!=0
    journal.rename(Path(tmp)/'quarantine')
    shutil.copytree(backup,journal)
    assert {f.name:f.read_bytes() for f in events.iterdir()}==original
    assert call(new,'status')==before==call(old,'status')
    print('Failed writes, stale scratch recovery, mixed schema replay and rollback passed')
