"""A visually identical broken interaction must still fail."""
import tempfile
from design import Demo

with tempfile.TemporaryDirectory() as root:
    d=Demo(root)
    def compare(**changes):
        return d.inspect(observation=d.obs|changes)['comparison']
    def validate(ok=True,actor='reviewer',**changes):
        return d.change('validate',ok,actor=actor,method='design_v1',target=d.target,
                        task='A',evidence='capture checked',outcome='passed',observation=d.obs|changes)
    assert compare()['passed']
    for k in d.obs['observed']:
        r=compare(observed=d.obs['observed']|{k:'broken'})
        assert not r['passed'] and k in r['failures']
    for step in (1,2,3):
        r=compare(observed=d.obs['observed']|dict(layout=12+step,spacing=10))
        assert r['drift']['layout']['distance']==step and r['passed']==(step<=2)
    assert not compare(visual_diff=.02)['passed']
    assert not compare(environment=d.obs['environment']|dict(fonts=['Other']))['passed']
    assert compare(uncertain=True)['needs_human_review']
    d.call('next',revision=3)
    d.call('finish',revision=4,steps=[dict(step=1,note='done')],evidence='implemented',durable=True)
    validate(False,actor='dev')
    validate(False,actor=" author ")
    validate(False,producer="dev\n")
    validate(False,uncertain=True)
    validate(False,observed=d.obs['observed']|dict(flow=['save','error']))
    validate(False,target=1)
    d.call('verify',False,id='A',revision=5,evidence='missing')
    rev=validate()
    path=d.root/compare()['capture']['path']
    path.write_text('tamper')
    d.call('verify',False,id='A',revision=rev,evidence='tampered')
    path.write_text('screen')
    d.call('verify',id='A',revision=rev,evidence='independent checks')
    assert d.call('intentions',task='A')['resolved']['passed']
    (d.root/'app.py').write_text('changed')
    assert not d.call('intentions',task='A')['resolved']['passed']
    print('Drift, interaction, environment, independent review and live evidence gates passed')
