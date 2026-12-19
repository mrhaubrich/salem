"""Black-box regression checks for Salem. Uses an isolated Git repo and MCP process."""
import json, pathlib, tempfile, subprocess, concurrent.futures
exe = pathlib.Path(__file__).resolve().parents[1]/'target/debug/salem'

def run(op, ok=True, **args):
    p = subprocess.run([exe,op], cwd=wd, input=json.dumps(args), text=True, capture_output=True)
    assert (p.returncode==0)==ok,(op,p.stderr,p.stdout)
    if ok: return json.loads(p.stdout)

def task(name, **kw):
    return dict(id=name, phase='core', steps=['inspect'], requires=[], importance=3,
                objective='Deliver '+name, acceptance='Check '+name, difficulty=2)|kw

with tempfile.TemporaryDirectory() as tmp:
    root=wd=pathlib.Path(tmp)
    run('validate',False,tasks=[task('p'),task('a', parent='p', requires=['p'])])
    run('validate',False,tasks=[task('a',uses=['unknown'])])
    assert not list(root.iterdir())
    tasks=[task('group'),task('a',parent='group',provides=['api'],effort=3),
           task('b',parent='group',uses=['api']),task('c',requires=['group'])]
    assert run('validate',tasks=tasks)['ready']==['a']
    assert not list(root.iterdir())
    run('plan',tasks=tasks,revision=0)
    wd=root/'src'
    wd.mkdir()
    assert run('simulate')['order']==['a','b','group','c']
    assert run('context',id='a')['ancestors'][0]['id']=='group'
    run('context',False,id='a',budget_bytes=3)
    assert run('status')['revision']==1
    with concurrent.futures.ThreadPoolExecutor(2) as pool:
        def claim(i):
            return subprocess.run([exe,'next'],cwd=wd,input=json.dumps(dict(revision=1,operation_id=str(i))),text=True,capture_output=True)
        results=list(pool.map(claim,range(2)))
    assert sorted(r.returncode==0 for r in results)==[False,True]
    args=dict(revision=2,step=1,note='ok',operation_id='check-a')
    run('checkpoint',**args)
    assert run('checkpoint',**args)['revision']==3
    run('checkpoint',False,**(args|dict(note='conflicting retry')))
    run('complete',revision=3,evidence='seen')
    assert run('verify',revision=4,id='a',evidence='accepted')['progress']['verified_effort']==3
    assert run('status')['progress']['total_effort']==5
    assert run('status')['ready']==['b']
    old=run('status')
    assert run('impact',id='a')['affected']==['a','b','c','group']
    assert run('status')==old
    run('invalidate',revision=5,id='a',note='interface changed')
    assert run('status')['ready']==['a']
    assert not (wd/'.salem').exists()
    assert run('context',id='a')['note']=='interface changed'
print('graph, concurrency, replay and inspection checks passed')
with tempfile.TemporaryDirectory() as tmp:
    root=wd=pathlib.Path(tmp)
    (root/'TODO.md').write_text('- [x] existing\n- [ ] $(touch bad)\n')
    (root/'PLAN.md').symlink_to(root/'TODO.md')
    assert run('detect')['sources']==['TODO.md']
    preview=run('migrate',source='TODO.md')
    assert len(preview['tasks'])==2 and not (root/'.salem').exists()
    assert preview['tasks'][0]['origin']['reported_complete']
    assert run('validate',tasks=preview['tasks'])['reported']==0
    run('migrate',False,source='PLAN.md')
    run('migrate',False,source='../TODO.md')
    run('plan',revision=0,tasks=preview['tasks'],operation_id=preview['digest'])
    assert run('plan',revision=0,tasks=preview['tasks'],operation_id=preview['digest'])['revision']==1
    assert not (root/'bad').exists()
print('migration safety passed')
with tempfile.TemporaryDirectory() as tmp:
    directory=pathlib.Path(tmp)/'skills'
    target=directory/'salem/SKILL.md'
    def skill(op,ok=True):
        p=subprocess.run([exe,op+'-skill',directory],text=True,capture_output=True)
        assert (p.returncode==0)==ok,p.stderr
        if ok:return json.loads(p.stdout)['action']
    assert skill('install')=='installed'
    assert skill('install')=='unchanged'
    assert skill('remove')=='removed'
    assert not target.parent.exists()
    target.parent.mkdir()
    source=pathlib.Path(__file__).resolve().parents[1]/'skills/salem'
    target.write_bytes((source/'SKILL.md').read_bytes())
    assert skill('install')=='installed'
    for rel in ('assets/icon.png','agents/openai.yaml'):
        assert (target.parent/rel).read_bytes()==(source/rel).read_bytes()
    icon=target.parent/'assets/icon.png'
    icon.write_bytes(b'custom')
    skill('remove',False)
    skill('install',False)
    assert target.exists() and icon.read_bytes()==b'custom'
    icon.unlink()
    skill('install')
    target.write_text('user data')
    skill('remove',False)
    skill('install',False)
    assert target.read_text()=='user data'
print('skill install checks passed')
