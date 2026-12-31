"""Optional integration test. Needs Python Playwright and a local Chromium."""
import os
import shutil
import tempfile
from playwright.sync_api import sync_playwright
from design import Demo

with sync_playwright() as pw, tempfile.TemporaryDirectory() as root:
    browser=pw.chromium.launch(executable_path=os.getenv("SALEM_TEST_CHROME") or shutil.which("google-chrome") or shutil.which("chromium"))
    page=browser.new_page(viewport={'width':390,'height':844},reduced_motion='reduce')
    page.set_content('<button>Save</button><output></output>')
    button=page.get_by_role('button',name='Save')
    baseline=page.screenshot()
    d=Demo(root,baseline)
    env=d.design['environment']|dict(fonts=[button.evaluate('(e)=>getComputedStyle(e).fontFamily')])
    locked=dict(flow=['save','success'],width=button.bounding_box()['width'])
    target=d.change('propose',content=d.content|dict(design=dict(environment=env,
                    locked=locked,max_visual_diff=0)))
    d.change('approve',target=target,authorized=True)
    for rev,works in enumerate([False,True],1):
        if works:
            page.set_content('<button onclick="document.querySelector(\'output\').value=\'success\'">Save</button><output></output>')
        page.mouse.move(350,700)
        capture=page.screenshot()
        assert capture==baseline
        width=button.bounding_box()['width']
        button.click()
        flow=['save',page.locator('output').inner_text()]
        obs=d.obs|dict(target=target,environment=env,observed=dict(flow=flow,width=width),
                       capture=d.asset('browser',rev,capture),visual_diff=0)
        report=d.inspect(observation=obs)['comparison']
        assert report['passed']==works and report['failures']==([] if works else ['flow'])
    browser.close()
    print('Chromium: identical PNGs, broken action rejected and working action accepted')
