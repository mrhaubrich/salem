"""Exercise a real local rollback handoff in a disposable Linux installation."""
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time

if sys.platform != "linux":
    print("Linux installer handoff test skipped")
    sys.exit(0)

binary = Path("target/debug/salem").resolve()
installer = Path("scripts/install.sh").resolve()
with tempfile.TemporaryDirectory() as temp:
    base = Path(temp).resolve()
    project, install = base / "project", base / "bin"
    project.mkdir()
    install.mkdir()
    env = {k: v for k, v in os.environ.items() if not k.startswith("SALEM_")}
    env.update(HOME=str(base / "home"), SALEM_DAEMON_HOME=str(base / "runtime"),
               SALEM_INSTALL_DIR=str(install), SALEM_NO_AGENTS="1")

    def run(command, data=None, ok=True, extra=None):
        p = subprocess.run(command, cwd=project, env=env | (extra or {}),
                           input=json.dumps(data) if data is not None else "",
                           capture_output=True, text=True, timeout=30)
        assert (p.returncode == 0) == ok, (command, p.stdout, p.stderr)
        return p.stdout

    # Use two distinct but runnable binaries to simulate the prior installation.
    shutil.copy2(binary, install / "salem.previous")
    shutil.copy2(binary, install / "salem")
    with (install / "salem").open("ab") as f:
        f.write(b"previous-install-test")
    digest = lambda path: hashlib.sha256(path.read_bytes()).hexdigest()
    (install / ".salem-previous.sha256").write_text(
        digest(install / "salem") + " " + digest(install / "salem.previous") + "\n")
    try:
        run([binary, "daemon", "start"])
        receipt = json.loads(run([binary, "daemon", "prepare-update", "rollback", "1.2.0"]))["receipt"]
        run([binary, "daemon", "stop"])
        run(["sh", installer, "--rollback", "--confirm-stopped"],
            extra={"SALEM_UPDATE_WORKSPACE": str(project), "SALEM_UPDATE_RECEIPT": receipt})
        assert not (project / ".salem/update-prepared.json").exists()
        assert digest(install / "salem") == digest(install / "salem.previous")
    finally:
        run([binary, "daemon", "stop"])
print("Local installer rollback handoff passed")
