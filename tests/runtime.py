import json, pathlib, tempfile, subprocess, shutil
exe=pathlib.Path(__file__).resolve().parents[1]/'target/debug/salem'
def run(op, fail=False, **args):
    p=subprocess.run([exe,op,'--json'],input=json.dumps(args),cwd=root,capture_output=True,text=True)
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
    run('complete',revision=3,evidence='review')
    assert git('write-tree')==staged and git('rev-parse','HEAD')==head
    assert not git('branch','--list','salem/*')
    assert not (root/'.gitignore').exists()
    assert (root/'README').read_text()=='separate edits'
print('dirty Git workspace and staging area preserved')
with tempfile.TemporaryDirectory() as d:
    root=pathlib.Path(d)
    for client in ['codex','claude','copilot','vscode','opencode']:
        config=root/client
        original='other = "KEEP_PRIVATE"\n' if client=='codex' else '{"other":"KEEP_PRIVATE"}'
        config.write_text(original)
        def configure(action,fail=False):
            p=subprocess.run([exe,'client',client,action,config],env=dict(os.environ,HOME=str(root)),capture_output=True,text=True)
            assert (p.returncode!=0)==fail,p.stderr
            assert 'KEEP_PRIVATE' not in p.stdout
        configure('preview')
        assert config.read_text()==original
        configure('install')
        updated=config.read_text()
        assert 'salem' in updated and 'KEEP_PRIVATE' in updated
        configure('install',True)
        config.write_text('manual edit')
        configure('remove',True)
        assert config.read_text()=='manual edit'
        config.write_text(updated)
        configure('remove')
        assert config.read_text()==original
print('five client profile fixtures passed')
with tempfile.TemporaryDirectory() as d:
    root=pathlib.Path(d)
    run('plan',revision=0,tasks=[task('t'+str(i)) for i in range(120)])
    first=run('queue',limit=10)
    assert first['format']=='toon' and first['rows'].startswith('tasks[10]{id,state,importance,difficulty}:')
    assert first['next_offset']==10
    assert len(run('queue',offset=110,limit=20,format='json')['rows'])==10
    run('queue',True,limit=201)
    req={'jsonrpc':'2.0','id':3,'method':'tools/call','params':{'name':'next','arguments':{'revision':1}}}
    res=subprocess.check_output([exe,'mcp'],input=json.dumps(req)+'\n',text=True,cwd=root)
    compact=json.loads(json.loads(res)['result']['content'][0]['text'])
    assert 'states' not in compact and compact['ready_count']==119 and compact['active']['id']=='t0'
print('paged queue and compact MCP delivery passed')
with tempfile.TemporaryDirectory() as d:
    root=pathlib.Path(d)
    for path in ['specs/001-demo/tasks.md','openspec/changes/demo/tasks.md','.planning/ROADMAP.md']:
        src=root/path
        src.parent.mkdir(parents=True)
        src.write_text('- [ ] Example\n')
        assert path in run('detect')['sources']
        assert run('migrate',source=path)['tasks'][0]['origin']['source']==path
    (root/'TODO.md').write_text('- [ ] A\n')
    prev=run('migrate',source='TODO.md')
    args=dict(source='TODO.md',digest=prev['digest'],revision=0,plan_id='legacy')
    (root/'TODO.md').write_text('- [ ] B\n')
    run('import',True,**args)
    assert not (root/'.salem').exists()
    (root/'TODO.md').write_text('- [ ] A\n')
    assert run('import',**args)['revision']==1
    assert run('import',**args)['revision']==1
    run('rollback',True,revision=0,plan_id='legacy',digest=prev['digest'])
    run('rollback',revision=1,plan_id='legacy',digest=prev['digest'])
    assert run('status',plan_id='legacy')['states']=={}
    run('plan',plan_id='legacy',revision=2,tasks=[task('new')])
    assert run('status',plan_id='legacy')['ready']==['new']
print('discovery, digest-checked import, rollback and reuse passed')
with tempfile.TemporaryDirectory() as d:
    root=pathlib.Path(d)
    (root/'.salem').mkdir()
    (root/'.salem/config.toml').write_text('policy = "adaptive"\n')
    tasks=[task('a'), task('b','later',importance=5), task('c','later',requires=['b'])]
    assert run('plan',revision=0,tasks=tasks)['ready']==['b','a']
    assert run('simulate')['ranking'][0]['path_effort']==2
    run('next',revision=1,worker='first')
    run('takeover',revision=2,worker='second',note='first worker offline')
    run('checkpoint',True,revision=3,step=1,note='late',worker='first')
    shutil.rmtree(root/'.salem/cache')
    (root/'.salem/config.toml').write_text('policy = "strict"\n')
    state=run('status')
    assert state['policy']=='adaptive' and state['worker']=='second'
print('adaptive cross-phase ranking, worker takeover and policy replay passed')

with tempfile.TemporaryDirectory() as d:
    import os, sys
    root=pathlib.Path(d)/'workspace'
    root.mkdir()
    (root/'source').write_text('task')
    config=root/'config'
    config.write_text('a')
    external=pathlib.Path(d)/'toolchain'
    external.write_text('bc')
    trust=pathlib.Path(d)/'profile'
    os.environ['SALEM_TRUST']=str(trust)
    def check_profile(inputs,command='pass'):
        profile=dict(workspace=str(root),checks={'unit':dict(
            argv=[sys.executable,'-c',command],timeout_seconds=5,inputs=inputs)})
        trust.write_text(json.dumps(profile))
    run('plan',revision=0,tasks=[task('A',files=['source'],check='unit'),task('B',requires=['A'])])
    run('next',revision=1)
    run('checkpoint',revision=2,step=1,note='tested')
    run('complete',revision=3,evidence='done')
    alias=pathlib.Path(d)/'link'
    alias.symlink_to(external)
    for invalid in ['../toolchain',str(alias),'missing',str(root)]:
        check_profile([invalid])
        run('check',True,revision=4,id='A')
    inputs=['config',str(external)]
    check_profile(inputs,"open('config','w').write('changed')")
    assert run('check',revision=4,id='A')['states']['A']=='reported'
    assert not run('context',id='A')['last_check']['unchanged']
    config.write_text('a')
    check_profile(inputs)
    assert run('check',revision=5,id='A')['states']['A']=='verified'
    shutil.rmtree(root/'.salem/cache')
    assert run('audit')['stale']==[]
    assert all(str(external) not in p.read_text() for p in (root/'.salem/events').glob('*.json'))
    external.write_text('c')
    assert run('audit')['stale']==['A','B']
    config.write_text('ab')
    assert run('audit')['stale']==['A','B']
    run('next',True,revision=6)
    config.write_text('a')
    external.write_text('bc')
    assert run('audit')['stale']==[]
    external.unlink()
    assert run('audit')['stale']==['A','B']
    del os.environ['SALEM_TRUST']
print('Trusted configuration and toolchain fingerprints, cold replay and stale evidence passed')
