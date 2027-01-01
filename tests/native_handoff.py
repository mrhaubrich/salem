"""Exercise rollback and health verification with two native builds in isolation."""
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

repo = Path(__file__).resolve().parents[1]
exe = "salem.exe" if os.name == "nt" else "salem"
debug = repo / "target/debug" / exe
release = repo / "target/release" / exe


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp).resolve()
    project, install, home = (root / n for n in ("project", "bin", "home"))
    for directory in (project, install, home):
        directory.mkdir()
    env = {k: v for k, v in os.environ.items() if not k.startswith("SALEM_")}
    env.update(HOME=str(home), USERPROFILE=str(home), LOCALAPPDATA=str(home / "Local"),
               APPDATA=str(home / "Roaming"), SALEM_DAEMON_HOME=str(root / "runtime"),
               SALEM_INSTALL_DIR=str(install), SALEM_NO_AGENTS="1")
    current = install / exe
    previous = install / ("salem.previous.exe" if os.name == "nt" else "salem.previous")
    shutil.copy2(debug, current)
    shutil.copy2(release, previous)
    assert digest(current) != digest(previous)
    (install / ".salem-previous.sha256").write_text(f"{digest(current)} {digest(previous)}\n")

    def run(command, extra=None):
        # Files prevent a background process from retaining a subprocess pipe.
        with tempfile.TemporaryFile(mode="w+") as out, tempfile.TemporaryFile(mode="w+") as err:
            p = subprocess.run(command, cwd=project, env=env | (extra or {}),
                               input="", stdout=out, stderr=err, text=True, timeout=60)
            out.seek(0)
            err.seek(0)
            assert p.returncode == 0, (command, out.read(), err.read())
            return out.read()

    try:
        run([debug, "daemon", "start"])
        receipt = json.loads(run([debug, "daemon", "prepare-update", "rollback", "1.2.0"]))["receipt"]
        run([debug, "daemon", "stop"])
        if os.name == "nt":
            command = ["pwsh", "-NoProfile", "-File", str(repo / "scripts/install.ps1"),
                       "-InstallDir", str(install), "-Rollback", "-ConfirmStopped", "-NoPath", "-NoAgents"]
        else:
            command = ["sh", repo / "scripts/install.sh", "--rollback", "--confirm-stopped"]
        run(command, dict(SALEM_UPDATE_WORKSPACE=str(project), SALEM_UPDATE_RECEIPT=receipt))
        assert digest(current) == digest(previous)
        assert not (project / ".salem/update-prepared.json").exists()
    finally:
        run([debug, "daemon", "stop"])
print("Native rollback handoff and installed health check passed")
