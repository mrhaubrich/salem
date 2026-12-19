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
with tempfile.TemporaryDirectory() as d:
    root=Path(d)/'repo'
    root.mkdir()
    def git(*a):
        return subprocess.check_output(['git',*a],cwd=root,text=True).strip()
    git('init','-q','-b','main')
    git('config','user.name','Test')
    git('config','user.email','test@example.invalid')
    git('commit','--allow-empty','-qm','first')
    remote=Path(d)/'remote.git'
    git('init','-q','--bare',str(remote))
    git('remote','add','origin',str(remote))
    run('plan',revision=0,tasks=[task('A',files=['a.txt'])])
    run('next',revision=1)
    (root/'a.txt').write_text('v1')
    a=run('handoff',revision=2,files=['a.txt'])
    run('sync',True,remote='origin',commit='wrong')
    assert not git('ls-remote','origin')
    for _ in range(2):
        assert run('sync',remote='origin',commit=a['commit'])['remote_confirmed']
    assert git('ls-remote','origin').split()[0]==a['commit']
    (root/'a.txt').write_text('v2')
    b=run('handoff',revision=2,files=['a.txt'])
    git('push','-q','origin','HEAD:refs/heads/other')
    assert run('sync',remote='origin',commit=b['commit'])['remote_confirmed']
    assert git('show',b['commit']+':a.txt')=='v2'
    duplicate=subprocess.run([binary,'status','--json'],input='{"plan_id":"a","plan_id":"b"}',cwd=root,text=True,capture_output=True)
    assert duplicate.returncode!=0
print('remote confirmation and duplicate rejection passed')
with tempfile.TemporaryDirectory() as d:
    root=Path(d)
    src=root/'.beads/issues.jsonl'
    src.parent.mkdir()
    def rewrite(title):
        src.write_text(json.dumps(dict(id='bd-a',title=title,status='closed'))+'\n')
        return run('migrate',source='.beads/issues.jsonl')
    first=rewrite('one')
    run('import',source='.beads/issues.jsonl',revision=0,digest=first['digest'])
    local=first['tasks'][0]|dict(importance=5)
    run('patch',revision=1,upsert=[local])
    second=rewrite('two')
    params=dict(source='.beads/issues.jsonl',revision=2,digest=second['digest'])
    result=run('merge-preview',**params)
    assert not result['conflicts'] and result['tasks'][0]['importance']==5
    run('reimport',**params)
    assert run('context',id='bd-a')['objective']=='two'
    run('patch',revision=3,upsert=[local|dict(objective='conflict')])
    third=rewrite('three')
    run('reimport',True,source='.beads/issues.jsonl',revision=4,digest=third['digest'])
    assert run('status')['revision']==4
    tm=root/'.taskmaster/tasks/tasks.json'
    tm.parent.mkdir(parents=True)
    tm.write_text('{"master":{"tasks":[{"id":1,"title":"first"},{"id":2,"title":"next","dependencies":[1]}]}}')
    assert run('migrate',source='.taskmaster/tasks/tasks.json')['tasks'][1]['requires']==['T1']
print('external migration, preservation and conflict handling passed')
with tempfile.TemporaryDirectory() as d:
    root=Path(d)/'project'
    root.mkdir()
    git('init','-q','-b','main')
    git('-c','user.name=example','-c','user.email=test@example.invalid','commit','--allow-empty','-qm','base')
    assert run('hook',hook_event_name='SessionStart')=={}
    run('plan',revision=0,tasks=[task('A',files=['a'],objective='DO_NOT_INJECT'),task('B',files=['b']),task('C',files=['b'])])
    assert 'DO_NOT_INJECT' not in json.dumps(run('hook',hook_event_name='SessionStart'))
    dest=Path(d)/'workers'
    dest.mkdir()
    result=run('isolate',revision=1,directory=str(dest))
    assert len(result['assignments'])==2
    assert (dest/'A/.git').exists() and (dest/'B/.git').exists()
    assert run('status')['revision']==1
    for name in ['A','B']:git('worktree','remove',str(dest/name))
    p=subprocess.run([binary,'mcp'],cwd=root,input='{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25"}}\n',capture_output=True,text=True,check=True)
    assert json.loads(p.stdout)['result']['protocolVersion']=='2025-11-25'
print('isolation, lifecycle hints and negotiation passed')
with tempfile.TemporaryDirectory() as d:
    root=Path(d)/'proj'
    root.mkdir()
    src=root/'file'
    src.write_text('v1')
    import shutil
    trust=Path(d)/'profile'
    os.environ['SALEM_TRUST']=str(trust)
    def profile(name):
        trust.write_text(json.dumps({'workspace':str(root.resolve()),'checks':{'test':{'argv':[shutil.which(name)],'timeout_seconds':3}}}))
    profile('false')
    run('plan',revision=0,tasks=[task('A',check='test',files=['file'])])
    run('next',revision=1)
    run('checkpoint',revision=2,step=1,note='ok')
    run('complete',revision=3,evidence='done')
    for rev in (4,5):run('check',revision=rev,id='A')
    run('check',True,revision=6,id='A')
    assert run('context',id='A')['tier']=='review'
    profile('true')
    assert run('check',revision=6,id='A')['complete']
    assert not run('audit')['stale']
    profile('false')
    assert run('audit')['stale']==['A']
    del os.environ['SALEM_TRUST']
print('failure escalation and stale environment passed')
with tempfile.TemporaryDirectory() as d:
    root=Path(d)
    source=root/'layer.py'
    source.write_text('import prohibited\n')
    run('plan',revision=0,tasks=[task('a',files=['layer.py'],forbid_imports=['prohibited'])])
    run('next',revision=1)
    run('checkpoint',revision=2,step=1,note='implementation done')
    run('complete',True,revision=3,evidence='invalid')
    source.write_text('# import prohibited\nimport os\n')
    run('complete',revision=3,evidence='review')
    source.write_text('from prohibited import thing\n')
    run('verify',True,id='a',revision=4,evidence='changed')
    q=run('queue',format='tokens')
    assert q['row_tokens']>0
print('architecture policy and token-aware queue passed')
with tempfile.TemporaryDirectory() as d:
    import shutil
    root=Path(d)
    source=Path(__file__).resolve().parent/'fixtures/alpha1'
    events=root/'.salem/events'
    shutil.copytree(source,events)
    assert run('status')['active']['note']=='legacy checkpoint'
    run('checkpoint',revision=3,step=2,note='verified upgrade')
    shutil.rmtree(root/'.salem/cache')
    assert run('status')['active']['step']==2
    assert all(p.read_bytes()==(events/p.name).read_bytes() for p in source.iterdir())
    assert json.loads((events/'00000004.json').read_text())['body']['schema']==2
    first=events/'00000001.json'
    first.write_text(first.read_text().replace('"schema":1','"schema":1,"schema":1'))
    run('status',True)
print('alpha 1 replay, append and integrity checks passed')

with tempfile.TemporaryDirectory() as d:
    root=Path(d)
    git('init','-q','-b','main')
    git('config','user.name','Test')
    git('config','user.email','test@example.invalid')
    old=root/'old.txt'
    old.write_text('tracked')
    git('add','old.txt')
    git('commit','-qm','base')
    files=['old.txt','new.txt']
    run('plan',revision=0,tasks=[task('A',files=files)])
    cache=root/'.salem/cache/default.sqlite3'
    prefix=cache.read_bytes()
    run('next',revision=1)
    cache.write_bytes(prefix)
    assert run('status')['active']['id']=='A'
    first=root/'.salem/events/00000001.json'
    original=first.read_bytes()
    first.write_bytes(original.replace(b'Implement A',b'Implement B'))
    run('status',True)
    first.write_bytes(original)
    old.unlink()
    (root/'new.txt').write_text('new')
    (root/'other').write_text('staged')
    git('add','other')
    index=git('write-tree')
    args=dict(revision=2,files=files)
    run('handoff',True,**args)
    for invalid in [['other'],['new.txt'],['old.txt','old.txt']]:
        run('handoff',True,delete=invalid,**args)
    args['delete']=['old.txt']
    a=run('handoff',**args)
    assert not git('ls-tree',a['commit'],'old.txt')
    assert git('show',a['commit']+':new.txt')=='new'
    assert git('write-tree')==index and git('show','HEAD:old.txt')=='tracked'
    assert run('handoff',**args)['commit']==a['commit']
    run('checkpoint',revision=2,step=1,note='saved')
    b=run('handoff',**(args|dict(revision=3)))
    last=root/'.salem/events/00000003.json'
    last.unlink()
    run('handoff',True,**args)
    run('checkpoint',revision=2,step=1,note='diverged')
    run('handoff',True,**(args|dict(revision=3)))
    assert git('rev-parse',a['reference'])==b['commit']
print('prefix replay, scoped deletion, stale and divergent handoff checks passed')

with tempfile.TemporaryDirectory() as d:
    root=Path(d)
    git('init','-q','-b','main')
    git('config','user.name','Test')
    git('config','user.email','test@example.invalid')
    git('commit','--allow-empty','-qm','base')
    (root/'out.txt').write_text('done')
    steps=[f'apply {n}' for n in range(255)]
    run('plan',revision=0,tasks=[task('A',files=['out.txt'],steps=steps)])
    run('next',revision=1)
    for n in range(1,256):
        run('checkpoint',revision=n+1,step=n,note=f'done {n}')
    trace=root/'trace'
    from unittest.mock import patch
    with patch.dict(os.environ, GIT_TRACE2_EVENT=str(trace)):
        snap=run('handoff',revision=257,files=['out.txt'])
    starts=[row['argv'] for row in map(json.loads,trace.read_text().splitlines())
            if row['event']=='start' and row['argv'][1:3]==['add','--']]
    assert [len(a)-3 for a in starts if a[3].startswith('.salem/events/')]==[256,1]
    assert len(git('ls-tree','-r',snap['commit'],'.salem/events').splitlines())==257
    clone=root/'clone'
    git('clone','-q','--branch','salem/default','.',str(clone))
    root=clone
    assert run('status')['active']['step']==255
print('257 events staged in two batches and resumed from clone')
