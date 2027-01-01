"""Paired cold-process rehearsal, no model dispatch and no inferred token costs."""
from budget import call, parity, catalog
from pathlib import Path
import json
import tempfile
import shutil
import time

trials = []
for variant in ('legacy','guided'):
    for case in ('algorithm','routine','blocked_review'):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            src = root/'x.py'
            src.write_text('def clamp(n): pass')
            hard = case == 'algorithm'
            if not hard:
                src.write_text('# helo')
            task = dict(id='A',phase='demo',importance=3,difficulty=4 if hard else 1,
                        objective='Clamp to [0,9]' if hard else 'Fix typo', acceptance='Fixture passes',
                        requires=[],files=['x.py'],steps=['implement'])
            call(root,'plan',revision=0,tasks=[task])
            opts = dict(id='A',catalog=catalog)
            if variant=='guided':
                opts['budget']='guided'
            if case=='blocked_review':
                opts['runtime']=dict(delegation=False)
            start=time.monotonic()
            first=parity(root,'preflight',**opts)
            bulk=parity(root,'recalculate',**{k:v for k,v in opts.items() if k!='id'})
            assert bulk['tasks']['A']['roles']['implementation']==first['routing']['roles']['implementation']
            if variant=='guided':
                assert not bulk['patch']['upsert']
            call(root,'next',revision=1)
            if hard:
                packet=call(root,'context',id='A',role='planning')
                recipe=dict(symbols='x.py clamp',fixtures='-1,5,11',pin=packet['recipe_pin'],interfaces='x.py clamp(n: int) -> int',
                            algorithm='return min(9, max(n, 0))',edge_cases='both bounds',
                            checks='clamp(-1), clamp(5), clamp(11)',expected='0,5,9',
                            rollback='restore x.py',stop='bounds changed',rationale='inclusive limits')
                def send(data, fail=False):
                    call(root,'handoff',fail,revision=2,id='A',role='planning',version=1,
                         contract=packet['contract'],input=dict(actor='fixture',scope=['x.py'],summary='clamp'),
                         output=dict(plan='recipe/v1 '+json.dumps(data)),evidence='fixture')
                if variant=='guided':
                    assert first['routing']['roles']['implementation']['reason']=='current_recipe_required'
                    for replacement in [dict(pin='wrong'),dict(stop=''),dict(extra=True),
                                        dict(algorithm='x'*8200),dict(checks='rm -rf /')]:
                        send(recipe|replacement,True)
                send(recipe)
                shutil.rmtree(root/'.salem/cache',ignore_errors=True)
                assert call(root,'context',id='A',role='implementation')['recipe']==recipe
                assert call(root,'context',id='A',role='test_implementation')['recipe']==recipe
            planning=time.monotonic()-start
            reply=parity(root,'preflight',**opts)
            roles=reply['routing']['roles']
            assert roles['verification']['mode']=='deterministic' and roles['review']['independent']
            if variant=='guided':
                assert roles['implementation']['model']=='small'
            if case=='blocked_review':
                assert roles['review']['model'] is None
            passed = (roles['review']['independent'] and roles['verification']['mode']=='deterministic')
            if hard:
                # Independently defined oracle. Never execute text supplied by a packet.
                def clamp(n):
                    return min(9,max(n,0))
                passed = passed and [clamp(i) for i in (-1,5,11)] == [0,5,9]
                assert passed
                src.write_text('changed')
                assert 'recipe' not in call(root,'context',id='A',role='implementation')
                src.write_text('def clamp(n): pass')
                call(root,'handoff',revision=3,id='A',role='research',version=1,
                     contract=packet['contract'],input=dict(actor='fixture',scope=['x.py'],summary='new constraint'),
                     output=dict(findings='recheck bounds'),evidence='fixture')
                assert 'recipe' not in call(root,'context',id='A',role='implementation')
                src.write_text('changed')
                changed=call(root,'preflight',known=reply['fingerprint'],**opts)
                if variant=='guided':
                    assert not changed['recipe']['ready'] and not changed['routing']['roles']['implementation']['model']
                assert 'recipe' not in call(root,'context',id='A',role='implementation')
            if case=='routine':
                src.write_text(src.read_text().replace('helo','hello'))
                passed = passed and src.read_text()=='# hello'
                assert passed
            duration=time.monotonic()-start
            trials.append(dict(variant=variant,case=case,planning_ms=round(planning*1000,2),
                               total_ms=round(duration*1000,2),attempts=1,
                               execution_ms=round((duration-planning)*1000,2),
                               review_deferred=roles['review']['model'] is None,
                               fixture_passed=passed,model_tokens=None,rework=None,model_quality=None))
print(json.dumps(trials))

with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    call(root,'plan',revision=0,tasks=[dict(task,difficulty=4,objective='Add clamp')])
    call(root,'next',revision=1)
    packet=call(root,'context',id='A',role='planning')
    send(dict(recipe,pin=packet['recipe_pin']))
    assert call(root,'preflight',id='A',budget='guided')['recipe']['ready']
    (root/'x.py').write_text('created by another writer')
    assert not call(root,'preflight',id='A',budget='guided')['recipe']['ready']
