"""Build a normalized archive and exercise it in an isolated workspace."""
import argparse
import gzip
import hashlib
import json
from pathlib import Path
import platform
import shutil
import subprocess
import sys
import tarfile
import tempfile
import tomllib
import zipfile
import os

if not __debug__:
    raise SystemExit('Package checks require Python assertions')

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('--build', action='store_true')
parser.add_argument('--previous', type=Path)
options = parser.parse_args()
windows = platform.system() == 'Windows'
system = {'Darwin': 'macos', 'Linux': 'linux', 'Windows': 'windows'}[platform.system()]
cpu = {'AMD64': 'x86_64', 'aarch64': 'arm64'}.get(platform.machine(), platform.machine())
target = f'{system}-{cpu}'
exe = 'salem.exe' if windows else 'salem'
archive = Path(f'salem-{target}' + ('.zip' if windows else '.tar.gz'))
checksums = Path('SHA256SUMS')


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def pack(path):
    root = Path('dist/salem')
    assert (root/exe).is_file() and (root/'dependencies.json').is_file()
    if windows:
        with zipfile.ZipFile(path, 'w') as out:
            for item in sorted(root.rglob('*')):
                if item.is_symlink() or not (item.is_file() or item.is_dir()):
                    raise ValueError(f'unexpected archive entry {item}')
                if item.is_file():
                    info = zipfile.ZipInfo(item.relative_to(root.parent).as_posix())
                    out.writestr(info, item.read_bytes(), compress_type=zipfile.ZIP_DEFLATED)
        return
    with path.open('wb') as raw, gzip.GzipFile(filename='', fileobj=raw, mode='wb', mtime=0) as stream:
        with tarfile.open(fileobj=stream, mode='w', format=tarfile.GNU_FORMAT) as tar:
            for item in sorted(root.rglob('*')):
                if item.is_symlink() or not (item.is_file() or item.is_dir()):
                    raise ValueError(f'unexpected archive entry {item}')
                if item.is_dir():
                    continue
                info = tarfile.TarInfo(item.relative_to(root.parent).as_posix())
                info.size = item.stat().st_size
                info.mode = 0o755 if item == root/'salem' else 0o644
                with item.open('rb') as src:
                    tar.addfile(info, src)


if options.build:
    with tempfile.TemporaryDirectory() as staging:
        first = Path(staging)/'first.tar.gz'
        pack(first)
        pack(archive)
        assert digest(first) == digest(archive)
    checksums.write_text(f'{digest(archive)}  {archive.name}\n')

if checksums.read_text() != f'{digest(archive)}  {archive.name}\n':
    raise SystemExit('Package checksum mismatch')
with tempfile.TemporaryDirectory() as tmp:
    if windows:
        with zipfile.ZipFile(archive) as zp:
            zp.extractall(tmp)
    else:
        subprocess.run(['tar','-xzf',archive,'-C',tmp],check=True)
    binary=Path(tmp)/'salem'/exe
    version = tomllib.loads(Path('Cargo.toml').read_text())['package']['version']
    assert version == '1.2.0'
    lock = tomllib.loads(Path('Cargo.lock').read_text())
    assert next(package['version'] for package in lock['package'] if package['name'] == 'salem') == version
    assert f'version={version}' in Path('scripts/install.sh').read_text()
    assert f"$version = '{version}'" in Path('scripts/install.ps1').read_text()
    assert subprocess.check_output([binary, '--version'], cwd=tmp, text=True).strip() == 'salem ' + version
    init = json.dumps(dict(jsonrpc='2.0', id=1, method='initialize', params={}))
    reply = subprocess.check_output([binary, 'mcp'], cwd=tmp, input=init+'\n', text=True)
    assert json.loads(reply)['result']['serverInfo']['version'] == version
    for name in ['BENCHMARKS.md', 'CHANGELOG.md', 'GUIDE.md', 'MONOREPO.md', 'TELEMETRY.md', 'LICENSE', 'SECURITY.md', 'README.md']:
        assert (binary.parent/name).read_bytes() == Path(name).read_bytes()
    for name in ['daemon.md', 'daemon-readiness.md']:
        assert (binary.parent/'docs'/name).read_bytes() == (Path('docs')/name).read_bytes()
    records = json.loads((binary.parent/'dependencies.json').read_text())
    locked = tomllib.loads(Path('Cargo.lock').read_text())['package']
    expected = {(p['name'], p['version']) for p in locked if 'source' in p}
    assert expected and len(records) == len(expected)
    assert {(r['name'], r['version']) for r in records} == expected
    paths = [str(p).encode() for p in (Path.cwd(), Path.home()) if p != Path('/')]
    for item in binary.parent.rglob('*'):
        if item.is_file() and any(prefix + b'/' in item.read_bytes() for prefix in paths):
            raise SystemExit(f'Build path in package: {item.relative_to(binary.parent)}')
    for row in records:
        assert row['license'] and row['bundled_notices']
        for name in row['bundled_notices']:
            assert digest(binary.parent/'third-party'/(row['name']+'-'+row['version'])/name) == row['notice_sha256'][name]
    profile = Path(tmp)/'profile'
    subprocess.check_output([binary, 'install-skill', profile], cwd=tmp)
    skill = profile/'salem/SKILL.md'
    assert skill.read_bytes() == (binary.parent/'skills/salem/SKILL.md').read_bytes()
    subprocess.check_output([binary, 'remove-skill', profile], cwd=tmp)
    assert not skill.exists()
    project=Path(tmp)/'project'
    project.mkdir()
    shutil.copyfile('backlog.json',project/'backlog.json')
    def run(op,**data):
        out=subprocess.check_output([binary,op],cwd=project,text=True,input=json.dumps(data))
        return json.loads(out)
    assert run('status')['revision']==0
    preview=run('migrate',source='backlog.json')
    assert len(preview['tasks'])==28
    assert not (project/'.salem').exists()
    for _ in range(2):
        state=run('import',revision=0,source='backlog.json',digest=preview['digest'])
        assert state['revision']==1
        assert state['ready']==['T1'] and state['reported']==0
    assert run('next',revision=1)['active']['id']=='T1'
    assert run('checkpoint',revision=2,step=1,note='smoke test')['revision']==3
    shutil.rmtree(project/'.salem/cache')
    assert run('next',revision=3)['active']['note']=='smoke test'
    # The Alpha 1 journal is portable even on systems without an older executable.
    legacy = Path(tmp)/'legacy'
    shutil.copytree(Path(__file__).parent/'fixtures/alpha1', legacy/'.salem/events')
    def legacy_call(op, **args):
        return json.loads(subprocess.check_output([binary, op], cwd=legacy, text=True,
                                                  input=json.dumps(args)))
    before = legacy_call('status')
    assert before['revision'] == 3
    backup = Path(tmp)/'backup'
    shutil.copytree(legacy/'.salem', backup)
    assert legacy_call('checkpoint', revision=3, step=2, note='upgrade')['revision'] == 4
    (legacy/'.salem').rename(Path(tmp)/'newer')
    shutil.copytree(backup, legacy/'.salem')
    assert legacy_call('status') == before
    local = Path(tmp)/'local release'
    local.mkdir()
    dest = Path(tmp)/'installed tools'
    shutil.copy2(archive, local)
    shutil.copy2(checksums, local)
    # Never let the installer discover the developer's actual agent profiles.
    home = (Path(tmp)/'installer home').resolve()
    home.mkdir()
    env = os.environ | dict(SALEM_RELEASE_DIR=str(local), SALEM_INSTALL_DIR=str(dest),
                            HOME=str(home), USERPROFILE=str(home), CODEX_HOME=str(home/'.codex'),
                            XDG_CONFIG_HOME=str(home/'.config'), APPDATA=str(home/'AppData'),
                            LOCALAPPDATA=str(home/'Local'))

    install = (['pwsh', '-NoProfile', '-File', 'scripts/install.ps1', '-InstallDir', str(dest),
                '-ReleaseDir', str(local), '-NoPath'] if windows else ['sh', 'scripts/install.sh'])
    def setup(**extra):
        return subprocess.check_output(install, env=env | {'SALEM_NO_AGENTS':'0'} | extra, text=True)

    assert 'No supported agent profiles' in setup()
    code = home/('AppData' if windows else 'Library/Application Support' if system == 'macos' else '.config')/'Code/User'
    profiles = {
        'codex': (home/'.codex', home/'.codex/config.toml', 'mcp_servers'),
        'claude': (home/'.claude', home/'.claude.json', 'mcpServers'),
        'copilot': (home/'.copilot', home/'.copilot/mcp-config.json', 'mcpServers'),
        'vscode': (code, code/'mcp.json', 'servers'),
        'opencode': (home/'.config/opencode', home/'.config/opencode/opencode.json', 'mcp'),
    }
    for folder, config, key in profiles.values():
        folder.mkdir(parents=True)
    codex = profiles['codex'][1]
    codex.write_text('title = "private fixture"\n')
    assert 'Agent setup skipped' in setup(SALEM_NO_AGENTS='1')
    assert not (home/'.agents').exists() and 'salem' not in codex.read_text()
    for attempt in range(2):
        output = setup()
        assert 'private fixture' not in output
        assert digest(dest/exe) == digest(binary)
        for agent, (folder, config, key) in profiles.items():
            expected = 'preserved' if attempt else 'installed'
            assert f'{agent} MCP {expected}' in output, output
            data = (tomllib if agent == 'codex' else json).loads(config.read_text())
            command = data[key]['salem']['command']
            assert Path(command[0] if isinstance(command, list) else command).samefile(dest/exe)
            skill = (home/'.agents' if agent in ('codex','vscode') else folder)/'skills/salem/SKILL.md'
            assert skill.is_file() and f'{agent} skill ' in output
        assert 'private fixture' in codex.read_text()
    skill.write_text('custom')
    profiles['claude'][1].write_text('{bad private fixture')
    output = setup()
    assert 'opencode skill skipped' in output and skill.read_text() == 'custom'
    assert 'claude MCP skipped' in output and 'private fixture' not in output
    assert profiles['claude'][1].read_text() == '{bad private fixture'
    # Upgrade a disposable installation. The old binary is deliberately inert.
    upgrade_dest = (Path(tmp)/'upgrade tools').resolve()
    upgrade_dest.mkdir()
    old = b'previous Salem executable fixture'
    installed = upgrade_dest/exe
    installed.write_bytes(old)
    installed.chmod(0o755)
    upgrade_home = (Path(tmp)/'upgrade home').resolve()
    upgrade_home.mkdir()
    (upgrade_home/'.codex').mkdir()
    (upgrade_home/'.claude').mkdir()
    stock = upgrade_home/'.agents/skills/salem'
    custom = upgrade_home/'.claude/skills/salem'
    stock.mkdir(parents=True)
    custom.mkdir(parents=True)
    previous_skill = Path('src/skill-1.0.md').read_bytes()
    (stock/'SKILL.md').write_bytes(previous_skill)
    for name in ('assets/icon.png', 'agents/openai.yaml'):
        target_file = stock/name
        target_file.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(Path('skills/salem')/name, target_file)
    (custom/'SKILL.md').write_text('customized skill')
    upgrade_env = env | dict(SALEM_INSTALL_DIR=str(upgrade_dest),
        HOME=str(upgrade_home), USERPROFILE=str(upgrade_home),
        CODEX_HOME=str(upgrade_home/'.codex'), APPDATA=str(upgrade_home/'AppData'),
        LOCALAPPDATA=str(upgrade_home/'Local'), XDG_CONFIG_HOME=str(upgrade_home/'.config'),
        SALEM_NO_AGENTS='0')
    upgrade_command = [str(upgrade_dest) if arg == str(dest) else arg for arg in install]
    confirm = '-ConfirmStopped' if windows else '--confirm-stopped'
    rollback = '-Rollback' if windows else '--rollback'
    def upgrade(*flags, ok=True, environment=None):
        command = list(upgrade_command)
        if windows and environment and 'SALEM_RELEASE_DIR' in environment:
            command[command.index('-ReleaseDir') + 1] = environment['SALEM_RELEASE_DIR']
        result = subprocess.run(command + list(flags), env=environment or upgrade_env,
                                capture_output=True, text=True, timeout=60)
        assert (result.returncode == 0) == ok, (result.stdout, result.stderr)
        return result
    upgrade(ok=False)
    assert installed.read_bytes() == old
    # A staged upgrade interrupted before replacement must be recoverable.
    pending = upgrade_dest/'.salem-upgrade'
    pending.mkdir()
    (pending/'previous').write_bytes(old)
    (pending/'sha256').write_text(f"{digest(binary)} {digest(installed)}\n")
    upgrade(ok=False)
    assert not pending.exists() and installed.read_bytes() == old
    upgrade(confirm)
    previous = upgrade_dest/('salem.previous.exe' if windows else 'salem.previous')
    receipt = upgrade_dest/'.salem-previous.sha256'
    assert previous.read_bytes() == old and receipt.is_file()
    assert digest(installed) == digest(binary)
    assert (stock/'SKILL.md').read_bytes() == (binary.parent/'skills/salem/SKILL.md').read_bytes()
    assert (custom/'SKILL.md').read_text() == 'customized skill'
    # Recreate the durable state left after replacement but before finalization.
    pending = upgrade_dest/'.salem-upgrade'
    pending.mkdir()
    shutil.copyfile(previous, pending/'previous')
    (pending/'sha256').write_bytes(receipt.read_bytes())
    upgrade()
    assert not pending.exists() and previous.read_bytes() == old
    upgrade(rollback, ok=False)
    previous.write_bytes(b'tampered')
    upgrade(confirm, rollback, ok=False)
    assert digest(installed) == digest(binary)
    previous.write_bytes(old)
    previous.chmod(0o755)
    # Rollback is local and must not consult the release directory.
    upgrade(confirm, rollback, environment=upgrade_env | dict(SALEM_RELEASE_DIR=str(local/'absent')))
    assert installed.read_bytes() == old
    assert (stock/'SKILL.md').read_bytes() == previous_skill
    assert (custom/'SKILL.md').read_text() == 'customized skill'
    with (local/archive.name).open('ab') as stream:
        stream.write(b'corrupt')
    bad = subprocess.run(install, env=env, capture_output=True, text=True)
    assert bad.returncode != 0 and 'checksum mismatch' in bad.stderr
    assert digest(dest/exe) == digest(binary)
    report = dict(target=target, version=version, artifact=archive.name, sha256=digest(archive),
                  executable_sha256=digest(binary), repeated_pack=options.build,
                  lock_sha256=digest(Path('Cargo.lock')), dependencies=len(records),
                  inventory_sha256=digest(binary.parent/'dependencies.json'),
                  installation='passed', rollback='fixture restored')
    if options.previous:
        prior = options.previous.resolve(strict=True)
        subprocess.run([sys.executable, Path(__file__).with_name('upgrade.py'), prior, binary], check=True)
        report.update(rollback='passed', previous_sha256=digest(prior))
    print(json.dumps(report))
    if options.build:
        Path('package-report.json').write_text(json.dumps(report, indent=2)+'\n')
