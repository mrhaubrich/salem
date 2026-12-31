"""Run only with isolated homes and a debug binary without production transport."""
import concurrent.futures
import json
import os
from pathlib import Path
import statistics
import subprocess
import tempfile
import time

exe = Path(__file__).resolve().parents[1]/'target/debug/salem'
with tempfile.TemporaryDirectory() as folder:
    base = Path(folder).resolve()
    root = base/'private-repo'
    root.mkdir()
    home = base/'user'
    home.mkdir()
    secret = 'PRIVATE-CONTENT-git@repo.example:project/secret.txt sk-test-secret user@example.com print("prompt")'
    env = dict(os.environ, HOME=str(home), LOCALAPPDATA=str(home), USERPROFILE=str(home),
               SALEM_TELEMETRY_TEST='1', PRIVATE_VALUE=secret)
    for k in 'CI GITHUB_ACTIONS GITLAB_CI JENKINS_URL BUILDKITE TF_BUILD CIRCLECI'.split():
        env.pop(k, None)

    def call(*args, ok=True, data=None, environment=env, cwd=root):
        p = subprocess.run([exe, *args], input=json.dumps(data or {}), text=True,
                           capture_output=True, cwd=cwd, env=environment, timeout=15)
        assert (p.returncode==0)==ok, (args,p.stderr[:250])
        if ok:
            return json.loads(p.stdout)

    def telemetry(action, **kw):
        return call('telemetry',action,**kw)

    def mcp():
        req=dict(id=1,jsonrpc='2.0',method='tools/call',params=dict(name='status',arguments={}))
        assert not call('mcp',data=req)['result']['isError']

    def bench():
        durations=[]
        for _ in range(25):
            start=time.perf_counter()
            call('status')
            durations.append((time.perf_counter()-start)*1000)
        return statistics.median(durations)

    assert not telemetry('status')['enabled']
    task=dict(id='SensitiveTaskName',objective=secret,steps=[secret],phase='private',importance=2,
              difficulty=1,requires=[],files=['sensitive.py'],acceptance=secret)
    call('plan',data=dict(revision=0,tasks=[task]))
    call('migration','status')
    mcp()
    disabled=bench()
    assert not list(home.rglob('state.json'))
    assert not telemetry('inspect')['batch']
    state=telemetry('enable')
    assert state['enabled'] and not state['upload_available']
    assert telemetry('status',cwd=base)['enabled']
    assert telemetry('inspect')['batch']==[]
    call('status',environment=env|{'CI':'1'})
    assert not telemetry('inspect')['batch']
    enabled=bench()
    mcp()
    call('next',data=dict(revision=1))
    contract=call('preflight',data=dict(id=task['id']))['contract']
    packet=dict(version=1,revision=2,id=task['id'],role='implementation',contract=contract,
                input=dict(actor='owner',scope=task['files'],summary=secret),
                output=dict(changes=secret),evidence=secret)
    for bad in [dict(input_tokens=-1),dict(output_tokens=secret),dict(actual_model_tier=6),
                dict(input_tokens=1,source=secret),dict(actual_reasoning_effort=secret)]:
        call('handoff',data=packet|dict(measurements=bad),ok=False)
    call('handoff',data=packet|dict(measurements=dict(actual_model_tier=1,input_tokens=13,
                                                       duration_ms=140,retry_count=1)))
    assert 'measurements' not in (root/'.salem/events/00000003.json').read_text()
    events=telemetry('inspect')['batch']
    assert events==telemetry('inspect')['batch']
    assert any(e['properties']['transport']=='mcp' for e in events)
    assert any(e['properties']['execution_count']==25 for e in events)
    stage=next(e['properties'] for e in events if e['event']=='stage_completed')
    assert stage['input_tokens']==13 and 'output_tokens' not in stage
    assert all(e['properties']['$geoip_disable'] and not e['properties']['$process_person_profile'] for e in events)
    for word in ['PRIVATE-CONTENT','git@repo','project/secret','sk-test','user@example','prompt',
                 'sensitive.py','SensitiveTaskName','private-repo',str(home)]:
        assert word not in json.dumps(events)
    with concurrent.futures.ThreadPoolExecutor(max_workers=6) as pool:
        list(pool.map(lambda _:call('status'), range(24)))
    assert telemetry('status')['enabled']
    statefile,=home.rglob('state.json')
    old_id=events[0]['distinct_id']
    assert not telemetry('disable')['enabled'] and not statefile.exists()
    mcp()
    assert not statefile.exists()
    telemetry('enable')
    call('status')
    assert old_id!=telemetry('inspect')['batch'][0]['distinct_id']
    damaged=json.loads(statefile.read_text())
    damaged['queue'][0]['dimensions']['unknown']=secret
    statefile.write_text(json.dumps(damaged))
    call('status')
    telemetry('inspect',ok=False)
    statefile.write_text('{')
    call('status')
    telemetry('disable')
    assert not statefile.exists()
    print('Debug status median incl. startup (25 runs, ms): disabled %.3f enabled %.3f'%(disabled,enabled))
    print('Consent, concurrency, MCP, aggregation, strict schema, revocation, corrupted state passed')
