"""Only disposable debug profiles, with no upload provider."""
import json
import os
from pathlib import Path
import subprocess
import tempfile
import time
import uuid

exe=Path(__file__).resolve().parents[1]/'target/debug/salem'
class Profile:
    def __init__(self,root):
        self.root=Path(root).resolve()
        self.env=dict(os.environ,HOME=str(self.root),LOCALAPPDATA=str(self.root),
                      USERPROFILE=str(self.root),SALEM_TELEMETRY_TEST='1')
        for k in 'CI GITHUB_ACTIONS GITLAB_CI JENKINS_URL BUILDKITE TF_BUILD CIRCLECI'.split():
            self.env.pop(k,None)
    def call(self,sub,data=None,ok=True,ci=False):
        args=['mcp'] if sub=='mcp' else ['telemetry',*sub.split()]
        p=subprocess.run([exe,*args],cwd=self.root,env=self.env|({'CI':'1'} if ci else {}),
                         text=True,capture_output=True,input=json.dumps(data or {}),timeout=20)
        assert (p.returncode==0)==ok,(sub,p.stdout[:100],p.stderr[:200])
        if ok:return json.loads(p.stdout)
    def task(self,accepted=True,**fields):
        return dict(receipt=str(uuid.uuid4()),completed_at=int(time.time()),accepted=accepted,
                    attempts=[dict(input_tokens=10,output_tokens=4)],dimensions=dict(
                    model_tier=1,effort='low',provider='local',domain='mobile',pipeline='parallel',
                    review='passed',fidelity='passed'))|fields
    def mcp(self,o):
        rpc=dict(jsonrpc='2.0',id=1,method='tools/call',params=dict(name='execution_observe',
                 arguments=dict(observation=o)))
        return json.loads(self.call('mcp',rpc)['result']['content'][0]['text'])

if __name__=='__main__':
    with tempfile.TemporaryDirectory() as root:
        p=Profile(root)
        assert not p.call('observe',p.task())['recorded'] and not list(p.root.rglob('state.json'))
        assert not p.call('enable')['execution_enabled']
        assert not p.mcp(p.task())['recorded']
        assert p.call('enable-execution')['execution_enabled']
        o=p.task()
        assert not p.call('observe',o,ci=True)['recorded']
        assert p.call('observe',o)['recorded'] and p.mcp(o)['replayed']
        assert p.mcp(p.task(False))['recorded']
        for bad in [dict(receipt='private'),dict(completed_at=0),dict(prompt='private'),
                    dict(dimensions={'provider':'private'}),dict(attempts=[dict(code=123)]),
                    dict(attempts=[]),dict(attempts=[dict(input_tokens=1,cached_input_tokens=2)])]:
            p.call('observe',p.task(**bad),ok=False)
        batch=p.call('inspect')['batch']
        assert len(batch)==2 and all(x['event']=='execution_summary' for x in batch)
        assert o['receipt'] not in str(batch) and 'private' not in str(batch)
        assert batch[0]['properties']['telemetry_schema_version']==2
        assert batch[1]['properties']['failure_count']==1
        assert not p.call('disable')['enabled'] and not list(p.root.rglob('state.json'))
        print('Expanded consent, isolation, replay, allowlists, MCP, CI and erasure passed')
