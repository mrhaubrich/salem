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

with tempfile.TemporaryDirectory() as d:
    import os
    root=pathlib.Path(d)/'project'
    root.mkdir()
    (root/'source.txt').write_text('ready')
    trust=pathlib.Path(d)/'trusted.json'
    os.environ['SALEM_TRUST']=str(trust)
    run('plan',revision=0,tasks=[task('a',check='check-file',files=['source.txt'])])
    run('next',revision=1)
    run('checkpoint',revision=2,step=1,note='done')
    run('complete',revision=3,evidence='observed')
    run('verify',True,revision=4,id='a',evidence='manual bypass')
    run('check',True,id='a',revision=4)
    def setup(binary):
        trust.write_text(json.dumps({'workspace':str(root.resolve()),'checks':{'check-file':{'argv':[shutil.which(binary)],'timeout_seconds':5}}}))
    setup('false')
    assert run('check',id='a',revision=4)['states']['a']=='reported'
    assert run('context',id='a')['last_check']['passed']==False
    setup('true')
    assert run('check',id='a',revision=5)['complete']
    (root/'source.txt').write_text('modified')
    assert run('audit')['stale']==['a']
    assert run('status')['revision']==6
    del os.environ['SALEM_TRUST']
print('trusted checks and evidence audit passed')
with tempfile.TemporaryDirectory() as d:
    root=pathlib.Path(d)/'repo'
    root.mkdir()
    def git(*args):
        return subprocess.check_output(['git',*args],cwd=root,text=True).strip()
    git('init','-q','-b','main')
    git('config','user.name','Salem Test')
    git('config','user.email','test@example.invalid')
    (root/'README').write_text('base')
    git('add','README')
    git('commit','-qm','initial')
    run('plan',revision=0,tasks=[task('a',files=['file.txt'])])
    run('next',revision=1)
    (root/'file.txt').write_text('unfinished')
    run('checkpoint',step=1,note='resume this',revision=2)
    (root/'README').write_text('separate edits')
    git('add','README')
    staged=git('write-tree')
    head=git('rev-parse','HEAD')
    run('handoff',True,revision=3,files=['README'])
    result=run('handoff',revision=3,files=['file.txt'])
    assert result['remote_confirmed']==False
    assert git('write-tree')==staged and git('rev-parse','HEAD')==head
    assert git('show',result['commit']+':README')=='base'
    clone=pathlib.Path(d)/'clone'
    git('clone','-q','--no-local','-b','salem/default',str(root),str(clone))
    root=clone
    assert run('next',revision=3)['active']['note']=='resume this'
    assert (clone/'file.txt').read_text()=='unfinished'
    assert not (clone/'.salem/cache').exists() or not git('ls-files','.salem/cache')
print('clean Git handoff passed')
