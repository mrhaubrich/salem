"""Projected plans, independent copies, and explicit offline reconciliation."""
from pathlib import Path
import json, subprocess, tempfile, shutil

exe=Path(__file__).resolve().parents[1]/'target/debug/salem'
def call(op,fail=False,**kw):
    p=subprocess.run([exe,op,'--json'],input=json.dumps(kw),cwd=root,text=True,capture_output=True)
    assert (p.returncode!=0)==fail,(op,p.stderr,p.stdout[:600])
    if not fail: return json.loads(p.stdout)
def task(id,file,**fields):
    return dict(id=id,objective='Implement '+id,acceptance='passes',phase='one',requires=[],
                steps=['implement'],importance=3,difficulty=2,files=[file]) | fields
def finish(grant):
    return call('finish',revision=call('status')['revision'],id=grant['id'],
                worker=grant['worker'],evidence='tests passed')
projects={'api':{'path':'apps/api'},'web':{'path':'apps/web'}}
tasks=[task('A','apps/api/a.txt'),task('W','apps/web/w.txt',phase='two'),
       task('D','apps/web/d.txt',requires=['A'])]
with tempfile.TemporaryDirectory() as tmp:
    base=Path(tmp).resolve()
    root=repo=base/'repo'
    for name in projects: (repo/'apps'/name).mkdir(parents=True)
    call('plan',revision=0,tasks=tasks,registry=dict(requirements={},decisions={
        'G':dict(scope='architecture',decision='use API',why='one interface')}))
    for path in ['../bad','.salem/dir','/tmp','a\\b']:
        call('preview',True,revision=1,projects={'bad':dict(path=path)})
    r=call('preview',revision=1,projects=projects)
    assert r['projects']['web']['external_requires']=={'D':['A']} and not r['progress_at_risk']
    call('patch',revision=1,projects=projects)
    assert call('export-plan')['projects']==projects
    root=repo/'apps/api'
    assert call('projects')['selected_project']=='api'
    assert call('batch')['ids']==['A']
    a=call('start',worker='work')['assignments'][0]
    assert a['id']=='A' and 'G' in a['task']['registry']['decisions']
    root=repo/'apps/web'
    w=call('start',worker='home',phase='two')['assignments'][0]
    assert w['id']=='W'
    assert call('batch')['ids']==[]
    assert finish(a)['reported'] and finish(w)['reported']
    call('verify',revision=6,id='A',evidence='peer checked')
    assert call('batch')['ids']==['D']
    root=repo
    shutil.rmtree(repo/'.salem/cache',ignore_errors=True)
    assert call('projects')['projects']['api']['verified']==1
    assert call('preview',revision=7,projects=projects)['progress_at_risk']=={}
    call('patch',revision=7,projects=projects)
    assert call('status')['states']['A']=='verified'
    call('start',True,project='unknown')
    call('start',True,phase='unknown')

    # Preserve original named journals and prefix identical task IDs.
    for name in projects:
        call('plan',revision=0,plan_id=name,tasks=[task('X','shared/t.txt')],
             registry=dict(requirements={},decisions={'L':dict(scope='project',decision=name,why='local')}))
    sources={k:dict(path=v['path'],plan=call('export-plan',plan_id=k)) for k,v in projects.items()}
    result=call('combine',sources=sources,plan_id='joined')
    assert call('status',plan_id='joined')['revision']==0
    call('plan',**result)
    assert set(call('decisions',task='api__X',plan_id='joined')['decisions'])=={'api__L'}
    call('start',plan_id='joined',project='api')
    other=call('start',plan_id='joined',project='web')
    assert other['assignments']==[] and 'path_conflict' in str(other),other
    assert call('status',plan_id='api')['revision']==1

    # Simulate two computers with a common clean baseline.
    root=left=base/'work'
    for name in projects:(root/'apps'/name).mkdir(parents=True)
    call('plan',revision=0,tasks=tasks,projects=projects)
    right=base/'home'
    shutil.copytree(left,right)
    a=call('start',project='api',worker='office')['assignments'][0]
    (left/'apps/api/a.txt').write_text('api')
    assert finish(a)['reported']
    report=call('sync-export',id='A',base_revision=1)
    root=right
    w=call('start',project='web',worker='home')['assignments'][0]
    (right/'apps/web/w.txt').write_text('web')
    assert finish(w)['reported']
    assert 'source_mismatch' in str(call('sync-preview',report=report))
    shutil.copy(left/'apps/api/a.txt',right/'apps/api/a.txt')
    call('sync-preview',True,report=report|{'base_digest':'wrong'})
    review=call('sync-preview',report=report)
    assert not review['conflicts'],review
    apply=dict(revision=review['revision'],review=review['review'],report=report)
    call('sync-apply',True,**(apply|{'report':report|{'evidence':'changed'}}))
    s=call('sync-apply',**apply)
    assert s['states']=={'A':'reported','W':'reported','D':'pending'},s
    call('sync-apply',True,**apply)
    shutil.rmtree(right/'.salem/cache',ignore_errors=True)
    assert call('status')['states']==s['states']
    call('verify',id='A',revision=s['revision'],evidence='local review')
    assert 'D' in call('status')['ready']
    root=left
    assert call('sync-preview',report=report)['conflicts']
print('Project routing, shared reservations, migrations, offline exchange and replay passed')

with tempfile.TemporaryDirectory() as tmp:
    base=Path(tmp).resolve()
    root=base/'project'
    (root/'apps/api/v2').mkdir(parents=True)
    nested=projects | {'v2':{'path':'apps/api/v2'}}
    call('plan',revision=0,tasks=tasks+[task('V','apps/api/v2/v.txt')],projects=nested,
         registry=dict(requirements={},decisions={'LOCAL':dict(project='v2',decision='v2 only',scope='project',why='separate interface')}))
    assert 'LOCAL' not in call('context',id='A')['registry']['decisions']
    assert 'LOCAL' in call('context',id='V')['registry']['decisions']
    root=root/'apps/api/v2'
    def mcp(name,**args):
        req=dict(jsonrpc='2.0',id=1,method='tools/call',params=dict(name=name,arguments=args))
        reply=json.loads(subprocess.check_output([exe,'mcp'],input=json.dumps(req)+'\n',text=True,cwd=root,timeout=10))
        assert not reply['result']['isError'],reply
        return json.loads(reply['result']['content'][0]['text'])
    assert mcp('projects')['selected_project']=='v2'
    assert mcp('batch',project='web')['ids']==['W']
    assert mcp('next',revision=1)['active']['id']=='V'
    call('next',True,revision=2,project='api')

with tempfile.TemporaryDirectory() as tmp:
    base=Path(tmp).resolve()
    root=base/'repo'
    root.mkdir()
    plans={'api':dict(path='api',tasks=['A']), 'web':dict(path='web',tasks=['W'])}
    call('plan',revision=0,tasks=[task('A','shared.txt'),task('W','shared.txt')],projects=plans)
    peer=base/'peer'
    shutil.copytree(root,peer)
    finish(call('start',project='api')['assignments'][0])
    report=call('sync-export',id='A',base_revision=1)
    root=peer
    finish(call('start',project='web')['assignments'][0])
    r=call('sync-preview',report=report)
    assert 'overlapping local work' in str(r),r
    call('sync-apply',True,revision=r['revision'],review=r['review'],report=report)
    assert call('status')['states']['A']=='pending'
print('Nested project routing, MCP and offline shared-file conflicts passed')
