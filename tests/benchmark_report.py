"""Validate paired benchmark reporting and CLI/MCP parity."""
import json
import os
from pathlib import Path
import subprocess
import tempfile

exe = Path(__file__).resolve().parents[1]/'target/debug'/('salem.exe' if os.name=='nt' else 'salem')
report = dict(revision='abc123', fixture='suite-v1', baseline='plain', trials=[
    dict(case='bugfix', repeat=i, variant=v, accepted=i==0, fidelity=None,
         metrics=dict(elapsed_ms=10+i, input_tokens=20) if i==0 else dict(elapsed_ms=30))
    for v in ('plain','salem') for i in range(2)])
with tempfile.TemporaryDirectory() as root:
    def cli(data, fail=False):
        p=subprocess.run([exe,'benchmark-report','--json'],input=json.dumps(data),text=True,
                         cwd=root,capture_output=True)
        assert bool(p.returncode)==fail, p.stderr
        return json.loads(p.stdout) if not fail else None
    result=cli(report)
    m=result['variants']['plain']['metrics']
    assert m['elapsed_ms']['total']==40 and m['elapsed_ms']['per_accepted']==40
    assert m['input_tokens']['total'] is None and m['input_tokens']['per_accepted'] is None
    assert result['variants']['plain']['fidelity_measured']==0
    cli(report|dict(trials=report['trials'][:-1]),True)
    cli(report|dict(trials=report['trials']+[report['trials'][0]]),True)
    cli(report|dict(baseline='missing'),True)
    req=dict(jsonrpc='2.0',id=1,method='tools/call',
             params=dict(name='benchmark-report',arguments=dict(report=report)))
    out=subprocess.check_output([exe,'mcp'],input=json.dumps(req)+'\n',text=True,cwd=root)
    reply=json.loads(out)['result']
    assert not reply['isError'] and json.loads(reply['content'][0]['text'])==result
print('Paired benchmark reporting and missing measurements passed')
