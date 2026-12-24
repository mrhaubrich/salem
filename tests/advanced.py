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
    (root/"api.rs").write_text(files["api.rs"])  # restore temporary context fixture before claiming work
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
    duplicate=subprocess.run([binary,'status','--json'],input='{"plan_id":"a","plan_id":"b"}',cwd=root,text=True,capture_output=True)
    assert duplicate.returncode!=0
print('duplicate rejection passed')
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
    assert json.loads((events/'00000004.json').read_text())['body']['schema']==8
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
    before = (root/'.git/index').read_bytes()
    run('handoff',True,revision=2,files=files)
    run('sync',True,remote='origin',commit='wrong')
    assert (root/'.git/index').read_bytes()==before
    assert not git('branch','--list','salem/*')
    changes = run('git-changes')['files']
    assert {row['path'] for row in changes}=={'old.txt','new.txt','other'}
    assert before == (root/'.git/index').read_bytes()
print('prefix replay and read-only Git changes passed')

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
    transfer=Path(d)/'transfer'
    shutil.copytree(root/'.salem/events',transfer/'.salem/events')
    root=transfer
    assert run('status')['active']['step']==255
print('257 events resumed from journal without Git')

with tempfile.TemporaryDirectory() as d:
    root = Path(d)
    files = ['a.py', 'b.py']
    for name in files:
        (root/name).write_text('def one(): return 1\ndef two(): return 2\n')
    run('plan', revision=0, tasks=[task('A', files=files)])
    with subprocess.Popen([binary, 'mcp'], cwd=root, text=True, stdin=subprocess.PIPE,
                          stdout=subprocess.PIPE) as server:
        def lookup(seq, symbol):
            params = dict(name='context', arguments=dict(id='A', symbols=[symbol]))
            print(json.dumps(dict(jsonrpc='2.0', id=seq, method='tools/call', params=params)),
                  file=server.stdin, flush=True)
            reply = json.loads(server.stdout.readline())['result']
            return json.loads(reply['content'][0]['text'])['excerpts']
        assert [v['file'] for v in lookup(1, 'one')] == files
        assert [v['line'] for v in lookup(2, 'two')] == [2, 2]
        (root/'a.py').write_text('def one(): return 1\ndef six(): return 6\n')
        assert [v['file'] for v in lookup(3, 'two')] == ['b.py']
        assert lookup(4, 'six')[0]['code'] == 'def six(): return 6'
        server.stdin.close()
        assert server.wait(timeout=5) == 0

with tempfile.TemporaryDirectory() as d:
    root = Path(d)
    run('plan', revision=0, tasks=[task('A')])
    events = root/'.salem/events'
    cache = root/'.salem/cache/default.sqlite3'
    first, second = [events/f'{i:08}.json' for i in (1, 2)]
    prefix = cache.read_bytes()
    initial = run('status')
    run('next', revision=1)
    full = run('status')
    tail = second.read_bytes()
    second.unlink()
    assert run('status') == initial  # snapshot ahead of journal
    second.write_bytes(tail)
    cache.write_bytes(prefix)
    second.write_bytes(tail.replace(b'"next"', b'"oops"'))
    run('status', True)
    second.write_bytes(tail)
    saved = root/'saved'
    first.rename(saved)
    run('status', True)
    first.symlink_to(saved)
    run('status', True)
    first.unlink()
    saved.rename(first)
    assert run('status') == full
    first.write_bytes(first.read_bytes() + b'\n')
    assert run('status') == full  # valid reserialization invalidates prefix
    run('checkpoint', revision=2, step=1, note='done')
    warm = run('status')
    cache.unlink()
    assert run('status') == warm
print('streamed journal recovery and integrity checks passed')
