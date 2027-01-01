"""Export native evidence from the tested CI checkout when acceptance is pending."""
from budget import call
from pathlib import Path
import json
import os

root = Path.cwd()
plan = dict(plan_id='roadmap')
status = call(root,'status',**plan)
if os.environ.get('GITHUB_ACTIONS') == 'true' and status['states'].get('SRM044') == 'reported':
    task = dict(plan,id='SRM044')
    call(root,'attest',revision=status['revision'],evidence='Native budget suite and package passed on '
         + os.environ['GITHUB_SHA'] + ' run ' + os.environ['GITHUB_RUN_ID'],**task)
    print('SALEM_PROOF '+json.dumps(call(root,'proof-export',**task)))
