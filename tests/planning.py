"""Read-only forecasts, revision impact, and isolation failure recovery."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

binary = Path(__file__).resolve().parents[1]/'target/debug/salem'


def run(op, fail=False, env=None, **args):
    p = subprocess.run([binary, op, '--json'], input=json.dumps(args), cwd=root,
                       env=env, text=True, capture_output=True)
    assert (p.returncode != 0) == fail, (op, p.stdout, p.stderr)
    return p.stderr if fail else json.loads(p.stdout)


def task(name, **changes):
    return dict(id=name, objective='Implement '+name, phase='one', importance=3,
                steps=['apply'], acceptance='verified', difficulty=1,
                requires=[], files=[name+'.rs']) | changes


def snapshot():
    return {p: p.read_bytes() for p in (root/'.salem').rglob('*') if p.is_file()}


def mcp(method, **params):
    req = dict(id=1, jsonrpc='2.0', method=method, params=params)
    out = subprocess.check_output([binary, 'mcp'], cwd=root, text=True, input=json.dumps(req)+'\n')
    return json.loads(out)['result']


def tool(name, args):
    reply = mcp('tools/call', name=name, arguments=args)
    assert not reply['isError'], reply
    return json.loads(reply['content'][0]['text'])


with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    tasks = [task('A'), task('B', requires=['A']), task('C')]
    run('plan', tasks=tasks, revision=0)
    run('next', revision=1)
    run('checkpoint', revision=2, step=1, note='checked')
    run('complete', revision=3, evidence='done')
    run('verify', revision=4, id='A', evidence='review')
    revised = [task('A', objective='Changed'), tasks[1], task('D')]
    args = dict(revision=5, upsert=[revised[0], revised[2]], remove=['C'])
    before = snapshot()
    result = run('preview', **args)
    assert tool('preview', args) == result
    assert result['changed'] == ['A'] and result['indirect'] == ['B']
    assert result['removed'] == ['C'] and result['added'] == ['D']
    assert result['progress_at_risk']['A']['state'] == 'verified'
    assert run('preview', revision=5, tasks=revised) == result | {'operation':'revise'}
    run('preview', True, revision=4, tasks=revised)
    run('preview', True, **args, tasks=revised)
    run('preview', True, revision=5, remove=['A'])
    assert snapshot() == before
    assert tool('patch', args)['ready'] == result['ready']
    assert run('status')['states']['A'] == 'pending'

with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    tasks = [task('A', files=['src'], resources=['db'], effort=3, importance=5),
             task('B', files=['SRC/./main.rs']), task('C', resources=['db']),
             task('D', files=['src2'], difficulty=4), task('E', files=['../outside']),
             task('F', requires=['B','C'], effort=6), task('G', files=[])]
    run('plan', revision=0, tasks=tasks)
    before = snapshot()
    batch = run('batch', limit=8)
    assert batch['ids'] == ['A','D'] and batch['effort'] == 4
    assert batch['tiers'] == {'A':'small','D':'review'}
    assert batch['reasons']['B']['reason'] == 'path_conflict'
    assert batch['reasons']['C']['resource'] == 'db'
    assert batch['reasons']['E']['reason'] == 'unsafe_scope'
    assert batch['reasons']['G']['reason'] == 'missing_files'
    assert run('batch', limit=1, profile='critical')['ids']==['B']
    assert run('batch', limit=1, profile='shortest')['ids']==['B']
    args = dict(waves=5, effort_budget=4)
    result = run('simulate', **args)
    assert tool('simulate', args) == result
    assert [w['ids'] for w in result['waves']] == [['A','D'],['B','C']]
    assert result['stopped']['F']['reason']=='effort_budget'
    capacity = dict(waves=5, workers=1, unavailable_resources=['db'])
    limited = run('simulate', **capacity)
    assert tool('simulate', capacity) == limited
    assert sorted(w['ids'] for w in limited['waves']) == [['B'], ['D']]
    assert limited['stopped']['A'] == dict(reason='unavailable_resource', resource='db')
    assert limited['remaining']['F']['waiting_for'] == ['C']
    assert result['effort'] == 6 and set(result['remaining']) == {'E','F','G'}
    assert run('simulate', waves=1)['remaining']['F']['waiting_for']==['B','C']
    for invalid in [dict(waves=0),dict(waves=101),dict(waves=2,limit=0),
                    dict(waves=1,profile='unknown'),dict(waves=1,effort_budget=-1)]:
        run('simulate',True,**invalid)
    assert snapshot() == before
    run('next',revision=1)
    assert not run('simulate', **capacity)['waves']
    run('intent',revision=2,key='send',note='prepared')
    assert not run('simulate',waves=2)['waves']
    run('reconcile', revision=3,key='send',outcome='absent',evidence='confirmed')
    run('block',revision=4,note='waiting')
    assert run('simulate',waves=4)['remaining']['A']['state']=='blocked'
    shutil.rmtree(root/'.salem/cache')
    assert run('context',id='A')['resources']==['db']

for dirty in [False, True]:
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)/'project'
        root.mkdir()
        output = Path(tmp)/'workers'
        output.mkdir()
        git = shutil.which('git')
        subprocess.run([git,'init','-q'],cwd=root,check=True)
        subprocess.run([git,'-c','user.name=test','-c','user.email=test@example.invalid',
                        'commit','-qm','init','--allow-empty'],cwd=root,check=True)
        run('plan',revision=0,tasks=[task('A'),task('B')])
        wrapper = Path(tmp)/'git'
        wrapper.write_text("""#!/bin/sh
if [ "$1" = worktree ] && [ "$2" = add ] && [ "$4" = "$OUT/B" ]; then
    if [ "$DIRTY" = yes ]; then echo keep > "$OUT/A/work"; fi
    exit 1
fi
exec "$GIT_REAL" "$@"
""")
        wrapper.chmod(0o755)
        env = os.environ | dict(PATH=tmp+os.pathsep+os.environ['PATH'], OUT=str(output),
                                DIRTY='yes' if dirty else 'no', GIT_REAL=git)
        message = run('isolate',True,env=env,revision=1,directory=str(output))
        assert 'retained earlier worktrees' in message, message
        if dirty:
            assert (output/'A/work').read_text().strip()=='keep'
        else:
            assert not list(output.iterdir())
        assert run('status')['revision']==1
print('Revision previews, MCP, parallel forecasts and worktree recovery passed')

with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)/'repo'
    root.mkdir()
    output = Path(tmp)/'workers'
    output.mkdir()

    def git(directory, *args):
        return subprocess.check_output(['git','-c','user.name=test','-c','user.email=t@example.invalid',
                                        *args],cwd=directory,text=True).strip()

    git(root,'init','-q')
    git(root,'commit','--allow-empty','-qm','base')
    run('plan', revision=0, tasks=[task('A',files=['my source.rs','link','sub'])])
    isolated = run('isolate', revision=1, directory=str(output))
    worker = output/'A'
    assignment = isolated['assignments'][0]
    args = dict(base=isolated['base'], revision=1, id='A',
                fingerprint=assignment['contract']['fingerprint'])
    before = snapshot()
    run('review-work',True,commit=args['base'],**args)
    (worker/'my source.rs').write_text('example')
    git(worker,'add','my source.rs')
    git(worker,'commit','-qm','worker')
    commit = git(worker,'rev-parse','HEAD')
    review = run('review-work',commit=commit,**args)
    assert review['changes'] == [{'file':'my source.rs','status':'A'}]
    assert review['requires_verification'] and review['scope_matches']
    for bad in [dict(revision=2),dict(base=commit),dict(fingerprint='wrong'),dict(id='unknown')]:
        run('review-work',True,commit=commit,**(args|bad))
    (root/'pending').write_text('dirty')
    run('review-work',True,commit=commit,**args)
    (root/'pending').unlink()
    (worker/'undeclared').write_text('extra')
    git(worker,'add','undeclared')
    git(worker,'commit','-qm','outside')
    run('review-work',True,commit=git(worker,'rev-parse','HEAD'),**args)
    git(worker,'switch','-q','--detach',commit)
    (worker/'link').symlink_to('my source.rs')
    git(worker,'add','link')
    git(worker,'commit','-qm','link')
    run('review-work',True,commit=git(worker,'rev-parse','HEAD'),**args)
    git(worker,'switch','-q','--detach',commit)
    git(worker,'update-index','--add','--cacheinfo','160000,'+commit+',sub')
    git(worker,'commit','-qm','gitlink')
    run('review-work',True,commit=git(worker,'rev-parse','HEAD'),**args)
    unrelated = git(worker,'commit-tree',git(worker,'rev-parse',commit+'^{tree}'),'-m','unrelated')
    run('review-work',True,commit=unrelated,**args)
    assert snapshot() == before and git(root,'rev-parse','HEAD') == args['base']
print('Worker commit scope and ancestry checks passed')

with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    schemas = {entry['name']:entry['inputSchema'] for entry in mcp('tools/list')['tools']}
    for name,key in [('plan','tasks'),('preview','tasks'),('patch','upsert')]:
        item = schemas[name]['properties'][key]['items']
        assert 'id' in item['required'] and 'resources' in item['properties']
    assert 'tasks' not in schemas['patch']['properties']
    assert 'review-work' not in schemas and 'isolate' not in schemas
    run('plan',revision=0,tasks=[task('A',files=['a\\b']),task('B',files=['A/B']),
                                task('C',files=['a/../unsafe']),task('D',files=['.git/config'])])
    preview = run('batch')
    assert preview['ids'] == ['A']
    assert preview['reasons']['B']['reason'] == 'path_conflict'
    assert all(preview['reasons'][key]['reason']=='unsafe_scope' for key in 'CD')
    run('next',revision=1)
    run('checkpoint',revision=2,step=1,note='done')
    run('complete',revision=3,evidence='review needed')
    assert run('simulate', waves=3)['remaining']['A']['state']=='reported'
print('MCP schemas, unsafe paths and pending review checks passed')

with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    rows = [task('A'),task('B',requires=['A']),task('C',requires=['A']),
            task('D',requires=['B','C']),task('unrelated')]
    run('plan',revision=0,tasks=rows)
    before = snapshot()
    args = dict(revision=1,upsert=[rows[0] | {'acceptance':'new test'}])
    result = run('preview',**args)
    assert result['causes']['A']['fields']=={'acceptance':{'before':'verified','after':'new test'}}
    assert result['causes']['D']['via']==['B','C']
    assert result['causes']['B']['via']==result['causes']['C']['via']==['A']
    assert 'unrelated' not in result['causes']
    assert result==tool('preview',args) and snapshot()==before
print('Diamond reset causes and field-level previews passed')
