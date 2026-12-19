"""Ship dependency declarations and available notices without copying build paths."""
import json, subprocess, pathlib, shutil
root=pathlib.Path('dist/salem')
notices=root/'third-party'
notices.mkdir(parents=True,exist_ok=True)
metadata=json.loads(subprocess.check_output(['cargo','metadata','--locked','--format-version','1']))
records=[]
for package in sorted(metadata['packages'],key=lambda p:(p['name'],p['version'])):
    if not package['source']: continue
    folder=pathlib.Path(package['manifest_path']).parent
    target=notices/(package['name']+'-'+package['version'])
    record={k:package[k] for k in ('name','version','license','repository')}
    names=[]
    for entry in sorted(folder.iterdir()):
        if not entry.name.upper().startswith(('LICENSE','COPYING','NOTICE','LICENCE')): continue
        if not entry.is_file() or entry.is_symlink():continue
        target.mkdir(exist_ok=True)
        shutil.copyfile(entry,target/entry.name)
        names.append(entry.name)
    record['bundled_notices']=names
    records.append(record)
assert records
(root/'dependencies.json').write_text(json.dumps(records,indent=2)+'\n')
print('Dependency inventory:',len(records),'packages,',sum(not p['bundled_notices'] for p in records),'without top-level notices')
