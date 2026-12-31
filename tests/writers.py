"""A live MCP reader must relinquish its Unix install lease before replacement."""
import json
from pathlib import Path
import shutil
import subprocess
import tempfile

with tempfile.TemporaryDirectory() as directory:
    root=Path(directory).resolve()
    binary=root/'salem'
    shutil.copy2(Path(__file__).resolve().parents[1]/'target/debug/salem',binary)
    probe=[binary,'check-writers',root]
    subprocess.run(probe,check=True)
    with subprocess.Popen([binary,'mcp'],cwd=root,stdin=subprocess.PIPE,stdout=subprocess.PIPE,
                          text=True) as worker:
        worker.stdin.write(json.dumps(dict(jsonrpc='2.0',method='initialize',params={},id=1))+'\n')
        worker.stdin.flush()
        assert 'result' in json.loads(worker.stdout.readline())
        busy=subprocess.run(probe,text=True,capture_output=True)
        assert busy.returncode and 'stop active' in busy.stderr
        worker.stdin.close()
        worker.wait(timeout=10)
    subprocess.run(probe,check=True)
    (root/'.salem-install.lock').mkdir()
    blocked=subprocess.run([binary,'status'],cwd=root,text=True,capture_output=True)
    assert blocked.returncode and 'installation in progress' in blocked.stderr
print('Active writer and install admission checks passed')
