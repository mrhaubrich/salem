"""Kill a disposable coordinator before and after an external marker is written."""
import json
from pathlib import Path
import shutil
import subprocess
import tempfile

binary=Path(__file__).resolve().parents[1]/'target/debug/salem'


def call(op, fail=False, **args):
    p=subprocess.run([binary,op,'--json'],cwd=root,input=json.dumps(args),text=True,capture_output=True)
    assert (p.returncode!=0)==fail,(op,p.stderr,p.stdout)
    if not fail:
        return json.loads(p.stdout)


def crash(method,**args):
    with subprocess.Popen([binary,'mcp'],cwd=root,stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True) as proc:
        req=dict(jsonrpc='2.0',id=1,method='tools/call',params=dict(name=method,arguments=args))
        print(json.dumps(req),file=proc.stdin,flush=True)
        reply=json.loads(proc.stdout.readline())['result']
        assert not reply['isError'],reply
        data=json.loads(reply['content'][0]['text'])
        if method=='intent':
            assert data['effect']['may_start']
            if point!='before':
                with marker.open('x') as f:
                    f.write('one')
        proc.kill()
        proc.wait(timeout=5)
    shutil.rmtree(root/'.salem/cache')


for point in ['before','after','confirmed']:
    with tempfile.TemporaryDirectory() as tmp:
        root=Path(tmp)
        marker=root/'receipt'
        task=dict(id='A',phase='test',steps=['send'],objective='Send',acceptance='Receipt',
                  importance=3,difficulty=2,requires=[])
        call('plan',revision=0,tasks=[task])
        call('next',revision=1)
        intent=dict(revision=2,key='send-1',note='once',operation_id='intent-1')
        crash('intent',**intent)
        replay=call('intent',**intent)
        assert replay['pending_effect']['key']=='send-1' and not replay['effect']['may_start']
        assert call('next',revision=3)['revision']==3
        call('checkpoint',True,revision=3,step=1,note='unsafe')
        call('reconcile',True,revision=3,key='send-1',outcome='unknown',evidence='ambiguous')
        call('reconcile',True,revision=3,key='other',outcome='applied',evidence='wrong')
        call('intent',True,revision=3,key='send-1',note='retry')
        assert marker.exists()==(point!='before')
        if not marker.exists():
            call('reconcile',revision=3,key='send-1',outcome='absent',evidence='No receipt')
            assert not call('intent',**intent)['effect']['may_start']
            assert call('intent',revision=4,key='send-1',note='authorized retry')['effect']['may_start']
            with marker.open('x') as f:
                f.write('one')
        rev=call('status')['revision']
        reconciliation=dict(revision=rev,key='send-1',outcome='applied',evidence='Receipt inspected',operation_id='confirm')
        if point=='confirmed':
            crash('reconcile',**reconciliation)
        result=call('reconcile',**reconciliation)
        assert result['revision']==rev+1 and result['pending_effect'] is None
        assert call('intent',**intent)['effect']=={'key':'send-1','state':'applied','may_start':False}
        call('intent',True,revision=rev+1,key='send-1',note='duplicate')
        assert marker.read_text()=='one'
print('Process termination before, after and following confirmation of an effect passed')
