"""Opt-in wire accounting. Install tiktoken with o200k_base cached for cross-checks."""
import json
import os
from pathlib import Path
import subprocess
import tempfile

exe = Path(__file__).resolve().parents[1] / 'target/debug/salem'
try:
    import tiktoken
except ImportError:
    encoding = None
else:
    encoding = tiktoken.get_encoding('o200k_base')


def request(index, name, **args):
    return dict(jsonrpc='2.0',id=index,method='tools/call',
                params=dict(name=name,arguments=args))


def invoke(root, profile, messages, enabled):
    env = dict(os.environ, SALEM_USAGE='1' if enabled else '0')
    lines = [json.dumps(x,ensure_ascii=False) for x in messages]
    p = subprocess.run([exe,'mcp',*profile],cwd=root,text=True,input='\n'.join(lines)+'\n',
                       env=env,capture_output=True,timeout=30,check=True)
    responses = p.stdout.splitlines()
    assert len(responses)==len(lines)
    if not enabled:
        assert p.stderr=='',p.stderr
        return responses
    records = [json.loads(line) for line in p.stderr.splitlines()]
    assert len(records)==len(lines)
    for wire_request, wire_reply, record in zip(lines,responses,records):
        assert record['transport']=='mcp' and record['encoding']=='o200k_base'
        assert not record['estimated']
        assert record['request_tokens']>0 and record['reply_tokens']>0
        if encoding:
            for key,wire in [('request_tokens',wire_request),('reply_tokens',wire_reply)]:
                assert record[key]==len(encoding.encode_ordinary(wire)),record
    assert 'NEVER_LOG' not in p.stderr and 'sensitive-op' not in p.stderr
    return responses, records


with tempfile.TemporaryDirectory() as root:
    discovery = dict(id=1,jsonrpc='2.0',method='tools/list')
    plain = invoke(root,[],[discovery],False)
    old, legacy = invoke(root,[],[discovery],True)
    assert plain==old
    task = dict(id='A',phase='one',objective='NEVER_LOG 🐈',acceptance='ok',steps=['test'],
                requires=[],files=['x.py'],importance=1,difficulty=1)
    calls = [discovery,request(2,'plan',revision=0,tasks=[task]),
             request(3,'start',revision=1,operation_id='sensitive-op'),
             request(4,'start',revision=1,operation_id='sensitive-op'),
             request(5,'finish',revision=2,id='A',evidence='NEVER_LOG á')]
    responses, records = invoke(root,['--everyday'],calls,True)
    assert all(not json.loads(x)['result']['isError'] for x in responses[1:]),responses
    assert records[0]['kind']=='schema' and records[0]['reply_tokens']<legacy[0]['reply_tokens']
    assert [r['retry'] for r in records]==[False,False,False,True,False]
    assert records[2]['task_id']==records[4]['task_id']=='A'
    assert records[2]['kind']=='tool' and records[2]['operation']=='start'
    replay, durable = invoke(root,['--everyday'],[calls[2]],True)
    assert durable[0]['retry'] and json.loads(json.loads(replay[0])['result']['content'][0]['text'])['replayed']
    print('Discovery reply tokens, legacy / everyday:',
          legacy[0]['reply_tokens'],records[0]['reply_tokens'])
    print('Independent token comparison:', 'passed' if encoding else 'skipped (no tiktoken)')
print('Opt-in discovery, retry, non-disclosure and per-task metering passed')

with tempfile.TemporaryDirectory() as root:
    def cli(op, retry=False, **args):
        wire = json.dumps(args,ensure_ascii=False)
        p = subprocess.run([exe,op,'--json'],cwd=root,text=True,input=wire+'\n',
                           env=dict(os.environ,SALEM_USAGE='1'),capture_output=True,timeout=30,check=True)
        row = json.loads(p.stderr)
        assert row['transport']=='cli' and row['operation']==op
        assert row['retry']==retry and row['estimated'] is False
        assert 'NEVER_LOG' not in p.stderr and 'sensitive-op' not in p.stderr
        if encoding:
            assert row['request_tokens']==len(encoding.encode_ordinary(wire))
            assert row['reply_tokens']==len(encoding.encode_ordinary(p.stdout.rstrip('\n')))
        if op in ('start','finish'):
            assert row['task_id']=='A',row
        return json.loads(p.stdout)

    assert cli('plan',revision=0,tasks=[task])['revision']==1
    start = dict(revision=1,operation_id='sensitive-op')
    assert cli('start',**start)['task']['id']=='A'
    assert cli('start',retry=True,**start)['replayed']
    assert cli('finish',id='A',revision=2,evidence='NEVER_LOG á')['reported'] is True
print('CLI usage and durable retry accounting passed')

with tempfile.TemporaryDirectory() as root:
    for op in ('progress','NEVER_LOG'):
        p = subprocess.run([exe,op,'--json'],cwd=root,text=True,
                           input='{"revision":4,"id":{"secret":"NEVER_LOG"}}',
                           env=dict(os.environ,SALEM_USAGE='1'),capture_output=True)
        assert p.returncode
        row=json.loads(p.stderr.splitlines()[0])
        assert row['task_id'] is None and row['operation'] in ('progress','other')
        assert 'NEVER_LOG' not in json.dumps(row)
