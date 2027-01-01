"""Build on the target host and run the packaged executable and installer."""
import os
from pathlib import Path
import shutil
import subprocess
import sys

env = os.environ.copy()
# Use Cargo's encoded form so checkout paths may contain spaces.
env['CARGO_ENCODED_RUSTFLAGS'] = '\x1f'.join(
    f'--remap-path-prefix={path}=/build/{label}'
    for path, label in [(Path.home(), 'home'), (Path.cwd(), 'salem')])
if os.name != 'nt':
    env['CFLAGS'] = f'-ffile-prefix-map={Path.home()}=/build/home -ffile-prefix-map={Path.cwd()}=/build/salem'
subprocess.run(['cargo', 'build', '--release', '--locked'], check=True, env=env)
exe = 'salem.exe' if os.name == 'nt' else 'salem'
stage = Path('dist/salem')
stage.mkdir(parents=True)
shutil.copy2(Path('target/release')/exe, stage/exe)
for file in ['README.md', 'BENCHMARKS.md', 'GUIDE.md', 'MONOREPO.md', 'TELEMETRY.md', 'CHANGELOG.md', 'LICENSE', 'SECURITY.md']:
    shutil.copy2(file, stage/file)
(stage/'docs').mkdir()
for name in ['daemon.md', 'daemon-readiness.md']:
    shutil.copy2(Path('docs')/name, stage/'docs'/name)
for folder in ['skills', 'examples']:
    shutil.copytree(folder, stage/folder)
subprocess.run([sys.executable, 'tests/notices.py'], check=True)
subprocess.run([sys.executable, 'tests/package.py', '--build'], check=True)
subprocess.run([sys.executable, 'tests/native_handoff.py'], check=True)
