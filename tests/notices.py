"""Build a locked, offline-auditable inventory. Missing notices fail packaging."""
import hashlib
import json
from pathlib import Path
import shutil
import subprocess

root = Path('dist/salem')
notices = root/'third-party'
notices.mkdir(parents=True, exist_ok=True)
fixtures = Path(__file__).parent/'fixtures/notices'
sources = json.loads((fixtures/'sources.json').read_text())
metadata = json.loads(subprocess.check_output(['cargo', 'metadata', '--locked', '--format-version', '1']))
packages = {(p['name'], p['version']): p for p in metadata['packages'] if p['source']}
records = []
for (name, version), package in sorted(packages.items()):
    key = name+'-'+version
    folder = Path(package['manifest_path']).parent
    record = {k: package[k] for k in ('name', 'version', 'license', 'repository')}
    entries = {entry.name: entry for entry in sorted(folder.iterdir())
               if entry.name.upper().startswith(('LICENSE', 'COPYING', 'NOTICE', 'LICENCE'))
               and entry.is_file() and not entry.is_symlink()}
    if not entries and key in {'winapi-i686-pc-windows-gnu-0.4.0', 'winapi-x86_64-pc-windows-gnu-0.4.0'}:
        provider = packages['winapi', '0.3.9']
        if any(package[k] != provider[k] for k in ('license', 'repository', 'authors')):
            raise ValueError(f'Check shared winapi notices for {key}')
        record['notice_source'] = 'winapi-0.3.9'
        entries = {n: Path(provider['manifest_path']).parent/n for n in ('LICENSE-APACHE', 'LICENSE-MIT')}
    if not entries and key in sources:
        revision = json.loads((folder/'.cargo_vcs_info.json').read_text())['git']['sha1']
        url = package['repository'].replace('https://github.com/', 'https://raw.githubusercontent.com/')
        fixture = fixtures/(key+'.txt')
        if (sources[key]['url'] != f'{url}/{revision}/LICENSE'
                or hashlib.sha256(fixture.read_bytes()).hexdigest() != sources[key]['sha256']):
            raise ValueError(f'Check notice source and digest for {key}')
        record['notice_source'] = sources[key]['url']
        entries = {'LICENSE': fixture}
    if not entries or not package['license']:
        raise ValueError(f'No license declaration or notice for {key}')
    target = notices/key
    target.mkdir(exist_ok=True)
    digests = {}
    for filename, entry in entries.items():
        if entry.is_symlink() or not entry.is_file() or not entry.stat().st_size:
            raise ValueError(f'Invalid notice for {key}')
        shutil.copyfile(entry, target/filename)
        digests[filename] = hashlib.sha256(entry.read_bytes()).hexdigest()
    record.update(bundled_notices=list(entries), notice_sha256=digests)
    records.append(record)
if not records:
    raise ValueError('Empty inventory')
(root/'dependencies.json').write_text(json.dumps(records, indent=2)+'\n')
print(f'Dependency inventory: {len(records)} packages with declarations and notices')
