"""Size advice must be accurate for the actual serialized context."""
import json
from pathlib import Path
import subprocess
import tempfile

binary = Path(__file__).resolve().parents[1]/'target/debug/salem'


def invoke(op, fail=False, **args):
    p = subprocess.run([binary,op,'--json'],cwd=root,text=True,input=json.dumps(args),capture_output=True)
    if fail:
        assert p.returncode, p.stdout
        return json.loads(p.stderr.removeprefix('Error: '))
    assert not p.returncode, p.stderr
    return json.loads(p.stdout), len(p.stdout.rstrip('\n').encode())


with tempfile.TemporaryDirectory() as tmp:
    root=Path(tmp)
    (root/'api.py').write_text('def alpha(): return "Olá"\ndef beta(): return 42\n')
    parent=dict(id='P',phase='one',steps=['apply'],requires=[],objective='Integrate',
                importance=3,difficulty=2,acceptance='ok',constraints=['never truncate'])
    child=parent | dict(id='A',parent='P',files=['api.py'],constraints=['obrigatório'])
    invoke('plan',revision=0,tasks=[parent,child])
    base,base_len=invoke('context',id='A')
    hint=invoke('context',True,id='A',budget_bytes=10)
    assert hint['required']['budget_bytes']==base_len
    assert hint['action']=='increase_budget_or_split_task'
    assert invoke('context',id='A',**hint['required'])[0]==base
    args=dict(id='A',symbols=['beta','alpha'])
    full,size=invoke('context',**args)
    hint=invoke('context',True,**args,budget_bytes=size-1)
    assert hint==invoke('context',True,**args,budget_bytes=size-1)
    assert hint['action']=='request_symbols_separately' and hint['mandatory']['budget_bytes']==base_len
    assert hint['required']['budget_bytes']==size
    assert invoke('context',**args,**hint['required'])[0]==full
    assert invoke('context',True,**args,budget_tokens=hint['required']['budget_tokens']-1)['error']=='context_overflow'
    assert [p['symbols'] for p in hint['parts']]==[['alpha'],['beta']]
    for p in hint['parts']:
        part,n=invoke('context',id='A',symbols=p['symbols'],**p['required'])
        assert n==p['required']['budget_bytes'] and p['fits']
        assert part['constraints']==child['constraints']
        assert part['ancestors'][0]['constraints']==parent['constraints']
    assert invoke('context',**args,known=full['fingerprint'])[0]['unchanged']
    assert invoke('status')[0]['revision']==1
print('Exact UTF-8 and token recovery, deterministic split guidance and inherited constraints passed')
