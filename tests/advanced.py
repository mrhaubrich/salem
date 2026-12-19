"""Black-box release gates. No external accounts, services or agents required."""
from pathlib import Path
import subprocess, tempfile, json, os
binary=Path(__file__).resolve().parents[1]/'target/debug/salem'
def run(op,fail=False,**args):
    p=subprocess.run([binary,op,'--json'],cwd=root,input=json.dumps(args),text=True,capture_output=True)
    assert (p.returncode!=0)==fail,(op,p.stderr,p.stdout[:500])
    if not fail: return json.loads(p.stdout)
def task(name,**kw):
    return dict(id=name,phase='one',objective='Implement '+name,acceptance='unit tests pass',
        steps=['apply'],importance=3,difficulty=2,requires=[])|kw

with tempfile.TemporaryDirectory() as d:
    root=Path(d)
    files={'api.rs':'pub fn hello() -> i32 { 3 }','app.py':'def hello():\n    return 3','lib.ts':'export function hello(): number {return 3;}'}
    for path,code in files.items(): (root/path).write_text(code)
    tasks=[task('A',files=list(files),requirements=['R1'],decisions=['D1']),task('B',files=['api.rs']),task('C',files=['c.rs'])]
    registry=dict(requirements={'R1':'return 3'},decisions={'D1':'integers'})
    run('validate',True,tasks=tasks,registry={})
    assert not list(root.glob('.salem'))
    run('plan',revision=0,tasks=tasks,registry=registry)
    assert run('batch',limit=3)['ids']==['A','C']
    result=run('context',id='A',symbols=['hello'],budget_tokens=900)
    assert len(result['excerpts'])==3 and result['registry']==registry
    assert run('context',id='A',symbols=['hello'],known=result['fingerprint'])['unchanged']
    run('context',True,id='A',symbols=['hello'],budget_tokens=5)
    (root/'api.rs').write_text('fn hello() {}')
    assert run('context',id='A',symbols=['hello'],known=result['fingerprint'])['fingerprint']!=result['fingerprint']
    run('patch',revision=1,upsert=[task('D',requires=['A'])],remove=['B'])
    assert set(run('status')['states'])==set('ACD')
    run('patch',True,revision=2,remove=['A'])
    run('next',revision=2,worker='w',lease_seconds=300)
    run('takeover',True,revision=3,worker='x',note='busy')
    run('intent',revision=3,worker='w',key='side-effect',note='external ticket')
    run('checkpoint',True,revision=4,worker='w',step=1,note='unsafe')
    assert run('status')['pending_effect']['key']=='side-effect'
    run('reconcile',revision=4,worker='w',key='side-effect',outcome='applied',evidence='ticket exists')
    run('checkpoint',revision=5,worker='w',step=1,note='safe')
    assert run('status')['revision']==6
print('source, tokens, patch, isolation and reconciliation passed')
