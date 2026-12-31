"""SRM019 role projection, protected intent and live handoff checks."""
import json
import subprocess
import tempfile
from pathlib import Path

exe = Path(__file__).resolve().parents[1]/'target/debug/salem'
task = dict(id='A', phase='one', objective='Work', acceptance='checked',
            steps=['implement', 'test'], files=['x.py'], requires=[], importance=2,
            difficulty=1, requirements=['proof'], decisions=['locked'], constraints=['always preserve this'])
def call(op, ok=True, **args):
    p = subprocess.run([exe,op,'--json'],cwd=root,input=json.dumps(args),
                       text=True,capture_output=True,timeout=20)
    assert (p.returncode==0)==ok, (op,p.stderr,p.stdout[:100])
    if ok:
        return json.loads(p.stdout)
    return p.stderr.removeprefix('Error: ')

with tempfile.TemporaryDirectory() as d:
    root=Path(d)
    src=root/'x.py'
    src.write_text('def example(): return 1')
    call('plan',revision=0,tasks=[task])
    content=dict(scope=dict(kind='screen',id='settings',tasks=['A']),owner='owner',
                 objective='Preserve layout',rationale='Readability',authority='designer',
                 strength='required',property='columns',value='two',method='human')
    call('intention',revision=1,key='layout',action='propose',actor='owner',reason='demo',content=content)
    call('intention',revision=2,key='layout',action='approve',actor='owner',reason='demo',target=2,authorized=True)
    call('next',revision=3,worker='lead')
    opts=dict(id='A',role='implementation')
    packet=call('context',**opts)
    assert packet['intent']['requirements']['layout']['content']['value']=='two'
    assert packet['constraints']==task['constraints']
    assert packet['requirements']==['proof'] and packet['decisions']==['locked']
    call('handoff',revision=4,version=1,worker='lead',contract=packet['contract'],
         input=dict(actor='dev',scope=['x.py'],summary='change'),
         output=dict(changes='fresh implementation'),evidence='proof',**opts)
    review=dict(id='A',role='review')
    cold=call('context',**review)
    assert cold['working']['handoffs']['implementation']['changes']=='fresh implementation'
    assert cold['output_field']=='verdict' and cold['evidence']['implementation']=='proof'
    assert 'handoffs' not in call('context',id='A',role='research')['working']
    hint=json.loads(call('context',False,budget_tokens=1,**review))
    assert 'intent' in hint['protected'] and hint['mandatory']==hint['required']
    assert call('context',**review,**hint['required'])==cold
    call('context',False,id='A',role='bogus')
    src.write_text('def example(): return 2')
    changed=call('context',**review)
    assert 'implementation' in changed['stale_handoffs'] and not changed['evidence']
    assert 'fresh implementation' not in str(changed)
    assert call('status')['revision']==5
print('Role views, protected intent, cold handoffs, stale source and overflow passed')
