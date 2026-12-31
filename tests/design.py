"""Design v1 shared fixture and cold-start approval tests."""
import json
from pathlib import Path
import shutil
import subprocess
import tempfile

exe=Path(__file__).resolve().parents[1]/'target/debug/salem'

class Demo:
    def call(self,op,ok=True,**args):
        p=subprocess.run([exe,op,'--json'],cwd=self.root,text=True,input=json.dumps(args),
                         capture_output=True,timeout=20)
        assert (p.returncode==0)==ok,(op,p.stderr,p.stdout[:250])
        if ok:
            return json.loads(p.stdout)

    def asset(self,name,revision=1,body='screen'):
        (self.root/'asset').write_bytes(body if isinstance(body,bytes) else body.encode())
        m=dict(origin='local',license='fixture',access='project',media_type='image/png' if isinstance(body,bytes) else 'text/plain',links=['task:A'])
        a=self.call('artifacts',action='register',id=name,revision=revision,source='asset',authorized=True,metadata=m)
        return {k:a[k] for k in ['id','revision','blake3']}

    def change(self,action,ok=True,actor='owner',**args):
        rev=self.call('status')['revision']
        self.call('intention',ok,key='home',revision=rev,action=action,actor=actor,reason='review',**args)
        if not ok:
            assert self.call('status')['revision']==rev
        return rev+1

    def inspect(self,**design):
        return self.call('intentions',key='home',task='A',design=design)

    def __init__(self,root,baseline='screen'):
        self.root=Path(root)
        (self.root/'app.py').write_text('pass')
        task=dict(id='A',phase='ui',objective='Home',steps=['build'],requires=[],importance=2,
                  difficulty=2,files=['app.py'],acceptance='approved screen')
        self.call('plan',revision=0,tasks=[task])
        self.pin=self.asset('screen',body=baseline)|dict(kind='baseline')
        env=dict(platform='web',viewport=dict(width=390,height=844),fonts=['Inter'],motion='reduce')
        locked=dict(layout=12,typography='Inter 16',palette='#123456',component='enabled',
                    accessibility='Save button',focus=['name','save'],gesture='tap',
                    flow=['save','success'],motion_ms=120,hierarchy=['title','form'])
        self.design=dict(environment=env,locked=locked,flexible=dict(spacing='8 to 12'),
                         tolerance=dict(layout=2),max_visual_diff=0.01)
        self.content=dict(scope=dict(kind='screen',id='home',tasks=['A']),authority='designer',
                          owner='owner',strength='locked',property='home',value='mobile',
                          objective='Save',rationale='One tap',method='design_v1',
                          artifacts=[self.pin],design=self.design)
        self.target=self.change('propose',content=self.content)
        self.change('approve',target=self.target,authorized=True)
        self.obs=dict(producer='dev',tool='playwright',target=self.target,baseline=self.pin['blake3'],
                      capture=self.asset('actual'),environment=env,observed=locked,visual_diff=0,uncertain=False)

if __name__=='__main__':
    with tempfile.TemporaryDirectory() as root:
        d=Demo(root)
        shutil.rmtree(d.root/'.salem/cache',ignore_errors=True)
        saved=d.inspect()
        assert saved['ready'] and saved['design']==d.design
        assert (d.root/saved['references'][0]['path']).read_text()=='screen'
        d.change('propose',False,content=d.content|dict(design=d.design|dict(flexible=dict(layout=55))))
        replacement=d.asset('screen',2,'replacement')|dict(kind='baseline')
        target=d.change('propose',content=d.content|dict(artifacts=[replacement]))
        assert d.inspect()['target']==d.target
        d.change('approve',False,target=target,authorized=True,actor='other')
        d.change('approve',target=target,authorized=True)
        new=d.inspect()
        assert new['target']==target and new['references'][0]['blake3']==replacement['blake3']
        (d.root/new['references'][0]['path']).unlink()
        assert not d.inspect()['ready']
        print('Pinned offline revisions, owner approval and missing references passed')
