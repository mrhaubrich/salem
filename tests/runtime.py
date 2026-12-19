import json, pathlib, tempfile, subprocess, shutil
exe=pathlib.Path(__file__).resolve().parents[1]/'target/debug/salem'
def run(op, fail=False, **args):
    p=subprocess.run([exe,op],input=json.dumps(args),cwd=root,capture_output=True,text=True)
    assert (p.returncode!=0)==fail,(op,p.stdout,p.stderr)
    if not fail: return json.loads(p.stdout)
def task(id,phase='base',**opts):
    return dict(id=id,phase=phase,objective='Implement '+id,acceptance='tests pass',
                steps=['do it'],importance=2,difficulty=2,requires=[])|opts

with tempfile.TemporaryDirectory() as d:
    root=pathlib.Path(d)
    tasks=[task('a',milestones=['ship']),task('b','later',importance=5),task('c','later',requires=['a'])]
    run('validate',True,tasks=[task('a',requires=['b']),task('b','later')],policy='strict')
    assert not list(root.iterdir())
    state=run('plan',revision=0,tasks=tasks,policy='strict')
    assert state['ready']==['a']
    assert run('simulate')['ranking'][0]['id']=='a'
    run('next',revision=1,worker='one')
    run('checkpoint',True,revision=2,worker='two',step=1,note='invalid')
    run('checkpoint',revision=2,worker='one',step=1,note='done')
    run('complete',revision=3,worker='one',evidence='ok')
    assert run('verify',revision=4,id='a',evidence='review')['milestones']['ship']['verified']==1
    assert run('status')['ready'][0]=='b'
    run('revise',revision=5,tasks=[tasks[0],tasks[1],task('c','later',requires=['b'])])
    assert run('status')['states']['a']=='verified'
    run('revise',True,revision=6,tasks=[task('d',requires=['absent'])])
    assert run('status')['revision']==6
    run('revise',revision=6,tasks=[task('a',objective='new'),tasks[1]])
    assert run('status')['states']=={'a':'pending','b':'pending'}
    run('plan',revision=0,plan_id='other',tasks=[task('z')])
    assert run('next',revision=1,plan_id='other')['active']['id']=='z'
    assert run('status')['revision']==7
    run('next',True,revision=7,plan_id='../other')
    run('next',revision=7)
    before=run('status')
    shutil.rmtree(root/'.salem/cache')
    assert run('status')==before
    assert not (root/'.salem/cache').exists()
print('policies, workers, revisions, cache and named plans passed')
