"""Run an installed Linux package in an isolated worktree against the public backlog."""
from pathlib import Path
import tempfile, subprocess, json, shutil
with tempfile.TemporaryDirectory() as tmp:
    subprocess.run(['tar','-xzf','salem-linux-x86_64.tar.gz','-C',tmp],check=True)
    binary=Path(tmp)/'salem/salem'
    project=Path(tmp)/'project'
    project.mkdir()
    shutil.copyfile('backlog.json',project/'backlog.json')
    def run(op,**data):
        out=subprocess.check_output([binary,op],cwd=project,text=True,input=json.dumps(data))
        return json.loads(out)
    assert run('status')['revision']==0
    preview=run('migrate',source='backlog.json')
    assert len(preview['tasks'])==28
    assert not (project/'.salem').exists()
    for _ in range(2):
        state=run('import',revision=0,source='backlog.json',digest=preview['digest'])
        assert state['revision']==1
        assert state['ready']==['T1'] and state['reported']==0
    assert run('next',revision=1)['active']['id']=='T1'
    assert run('checkpoint',revision=2,step=1,note='smoke test')['revision']==3
    shutil.rmtree(project/'.salem/cache')
    assert run('next',revision=3)['active']['note']=='smoke test'
    print('Linux installation, self-import and replay passed')
