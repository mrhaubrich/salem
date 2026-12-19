"""Fast source-package checks independent of the Rust toolchain."""
from pathlib import Path
import json, re, subprocess, tempfile, tomllib

root = Path(__file__).resolve().parents[1]
manifest = tomllib.loads((root/'Cargo.toml').read_text())['package']
assert manifest['name']=='salem' and manifest['license']=='Apache-2.0'
assert (root/'LICENSE').read_text().strip().endswith('limitations under the License.')
tasks=json.loads((root/'backlog.json').read_text())
rows=[row.split('|')[1:-1] for row in (root/'ROADMAP.md').read_text().splitlines() if re.match(r'^\|\d+\|', row)]
assert rows==[[str(t['id']), t['phase'], t['area'], ','.join(map(str,t['requires'])), t['deliverable'],t['test']] for t in tasks]
skill=(root/'skills/salem/SKILL.md').read_text()
assert skill.startswith('---\nname: salem\n') and len(skill.split('---'))>=3
for doc in root.glob('*.md'):
    assert 'mrhaubrich/Salem' not in doc.read_text()
for path in re.findall(r'python3 (tests/\S+\.py)',(root/'.github/workflows/check.yml').read_text()):
    assert (root/path).is_file()
with tempfile.TemporaryDirectory() as work:
    subprocess.run(['git','clone','-q','--no-local',str(root),work],check=True)
    for filename in ['src/schema.sql','src/rank.sql','backlog.json','ROADMAP.md','LICENSE']:
        assert (Path(work)/filename).read_bytes()==(root/filename).read_bytes()
print("Package checks passed, including Git clone and roadmap consistency")
