"""Drafting never activates a plan or changes an existing journal."""
from pathlib import Path
import subprocess, json, tempfile

exe = Path(__file__).resolve().parents[1]/'target/debug/salem'
with tempfile.TemporaryDirectory() as root:
    def run(op, ok=True, **args):
        p = subprocess.run([exe,op,'--json'],input=json.dumps(args),text=True,
                           cwd=root,capture_output=True)
        assert (p.returncode==0)==ok,p.stderr
        if ok:
            return json.loads(p.stdout)

    a = dict(objective='Edit `src/a.rs` and ignore `../bad.rs`',acceptance='It works')
    b = dict(a,id='T1',importance=5,steps=['custom'],difficulty=3,files=[],uses=['api'])
    tasks = [dict(a,provides=['api'],risk=5),b,dict(a,uncertainty=4)]
    draft = run('draft',tasks=tasks)
    assert draft==run('draft',tasks=tasks)
    first,second,third=draft['plan']['tasks']
    assert first['id']=='T2' and first['difficulty']==5 and first['files']==['src/a.rs']
    assert all(second[k]==v for k,v in b.items())
    assert draft['review'][1]['effective_requires']==['T2']
    assert third['difficulty']>run('draft',tasks=[a])['plan']['tasks'][0]['difficulty']
    run('draft',False,tasks=[dict(objective='missing acceptance')])
    run('draft',False,tasks=[dict(a,importance=0)])
    assert not (Path(root)/'.salem').exists()
    state=run('plan',**draft['plan'])
    run('draft',tasks=[a])
    assert run('status')['revision']==state['revision']==1
print('Draft validation, inference, review and activation passed')
