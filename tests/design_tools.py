"""Tool availability, explicit grants, vision and full MCP parity."""
import json
import subprocess
import tempfile
from design import Demo, exe

with tempfile.TemporaryDirectory() as root:
    d=Demo(root)
    for role in ['ux_research','flows','ui','design_system','prototyping','implementation',
                 'visual_review','accessibility_review','interaction_review']:
        assert d.inspect(role=role)['routing']['mode']=='local_manual'
    tool=dict(provider='figma',available=True,authorized=True,multimodal=True,capabilities=['inspect'])
    request=dict(role='ui',tools=[tool],requires_vision=True)
    for k in ['available','authorized']:
        assert d.inspect(**(request|dict(tools=[tool|{k:False}])))['routing']['mode']=='human_review'
    assert not d.inspect(role='ui',tools=[tool])['routing']['selected']
    assert d.inspect(**request)['routing']['selected']['provider']=='figma'
    for name in ['local','penpot','storybook','appium','playwright','flutter_golden','image_diff']:
        t=tool|dict(provider=name,multimodal=False,capabilities=['interaction'])
        assert d.inspect(role='interaction_review',tools=[t])['routing']['selected']['provider']==name
    req=dict(jsonrpc='2.0',id=1,method='tools/call',params=dict(name='intentions',
             arguments=dict(task='A',key='home',design=request)))
    result=json.loads(subprocess.check_output([exe,'mcp'],input=json.dumps(req)+'\n',text=True,cwd=root))
    assert json.loads(result['result']['content'][0]['text'])==d.inspect(**request)
    (d.root/d.inspect()['references'][0]['path']).write_text('tampered')
    assert d.inspect(**request)['routing']['mode']=='blocked'
    print('Design routing, grants, vision fallback, corruption and MCP passed')
