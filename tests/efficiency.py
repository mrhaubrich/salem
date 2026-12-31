"""Quality denominators include failed work, missing metrics stay unknown."""
from execution import Profile
import tempfile

with tempfile.TemporaryDirectory() as root:
    p=Profile(root)
    p.call('enable-execution')
    def summary():return p.call('report')['execution']['summary']
    assert summary()['per_accepted']['model_tokens'] is None
    a=dict(input_tokens=10,output_tokens=4,cached_input_tokens=5,reasoning_tokens=2,
           premium_calls=0,cost_usd_micros=50,request_bytes=301,reply_bytes=401,
           cache_hits=1,cache_lookups=2,provider_calls=1,review_ms=4,orchestration_ms=3,
           escalations=1,duration_ms=20,rework_ms=0)
    p.call('observe',p.task(False,attempts=[a]))
    assert summary()['accepted']==0 and summary()['per_accepted']['duration_ms'] is None
    p.call('observe',p.task(attempts=[a,a],escaped_defects=0))
    s=summary()
    assert s['tasks']==2 and s['accepted']==1 and s['first_pass_rate']==0
    assert s['per_accepted']['model_tokens']==42 and s['per_accepted']['duration_ms']==60
    assert s['per_accepted']['cost_usd_micros']==150 and s['per_accepted']['premium_calls']==0
    assert s['totals']['retries']==1 and s['totals']['escalations']==3
    assert s['totals']['request_bytes']==903 and s['totals']['review_ms']==12
    assert s['context_reuse_rate']==s['rework_rate']==0.5
    assert s['totals']['escaped_defects'] is None and s['measured_tasks']['escaped_defects']==1
    p.call('observe',p.task(attempts=[{}]))
    s=summary()
    assert s['per_accepted']['model_tokens'] is None and s['measured_subtotals']['model_tokens']==42
    assert s['first_pass_rate']==1/3
    p.call('retention 0',ok=False)
    assert p.call('retention 1')['execution']['retention_days']==1
    assert len(p.call('report')['execution']['utc_days'])==1
    print('Failure attribution, coverage, zero, missing, retries and rates passed')
