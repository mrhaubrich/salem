"""Exercise compact CLI output without altering legacy state."""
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

    plan=run('draft',tasks=[dict(objective='edit',acceptance='pass',files=['x'])])['plan']
    run('plan',**plan)
    assert run('next',revision=1,verbosity='full')['states']
    args=dict(revision=2,step=1,note='edited',operation_id='one')
    run('checkpoint',False,**args,verbosity='bad')
    for _ in range(2):
        assert run('checkpoint',**args,verbosity='compact')==dict(ok=True,revision=3)
    assert run('checkpoint',**args,verbosity='full')['revision']==3
    run('checkpoint',False,revision=2,step=2,note='bad',verbosity='compact')
    assert run('checkpoint',revision=3,step=2,note='tested',verbosity='compact')==dict(ok=True,revision=4)
    Path(root,'x').write_text('change')
    result=run('complete',revision=4,evidence='passed',verbosity='compact')
    assert result['ok'] and result['replan']['changes'] and 'states' not in result
    assert run('status')['states']=={'T1':'reported'}
print('Compact replies, retries, diagnostics and legacy state passed')
