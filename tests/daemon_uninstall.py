"""Exercise explicit uninstall in a disposable installation and workspace."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

repo = Path(__file__).resolve().parents[1]
exe = "salem.exe" if os.name == "nt" else "salem"
binary = repo / "target/debug" / exe

with tempfile.TemporaryDirectory() as tmp:
    base = Path(tmp).resolve()
    project, install, home = (base / n for n in ("project", "install", "home"))
    for path in (project, install, home):
        path.mkdir()
    installed = install / exe
    shutil.copy2(binary, installed)
    unrelated = install / "keep.txt"
    unrelated.write_text("keep")
    env = {k: v for k, v in os.environ.items() if not k.startswith("SALEM_")}
    env.update(HOME=str(home), USERPROFILE=str(home), LOCALAPPDATA=str(home / "Local"),
               XDG_CONFIG_HOME=str(home / ".config"), SALEM_DAEMON_HOME=str(base / "runtime"),
               SALEM_INSTALL_DIR=str(install), SALEM_NO_AGENTS="1")

    def run(args, data=None, ok=True):
        with tempfile.TemporaryFile(mode="w+") as out, tempfile.TemporaryFile(mode="w+") as err:
            p = subprocess.run(args, cwd=project, env=env,
                               input=json.dumps(data) if data is not None else "",
                               stdout=out, stderr=err, text=True, timeout=60)
            out.seek(0)
            err.seek(0)
            stdout, stderr = out.read(), err.read()
        assert (p.returncode == 0) == ok, (args, stdout, stderr)
        return stdout

    task = dict(id="A", phase="test", objective="Work", acceptance="Pass",
                steps=["Implement"], importance=2, difficulty=1, requires=[])
    run([installed, "plan"], dict(revision=0, tasks=[task]))
    before = json.loads(run([installed, "status"]))
    command = (["pwsh", "-NoProfile", "-File", str(repo / "scripts/install.ps1"),
                "-InstallDir", str(install), "-NoPath", "-NoAgents", "-Uninstall"]
               if os.name == "nt" else ["sh", str(repo / "scripts/install.sh"), "--uninstall"])
    confirm = "-ConfirmStopped" if os.name == "nt" else "--confirm-stopped"
    run(command, ok=False)
    assert installed.exists()
    try:
        run([installed, "daemon", "start"])
        # A different executable must not stop or remove this installation's daemon.
        run([binary, "daemon", "uninstall"], ok=False)
        run([installed, "daemon", "status"])
        if os.name != "nt":
            endpoint, = (base / "runtime").glob("*/endpoint.json")
            run([installed, "daemon", "stop"])
            protected = base / "keep-private"
            protected.write_text("untouched")
            endpoint.symlink_to(protected)
            run([installed, "daemon", "uninstall"], ok=False)
            assert protected.read_text() == "untouched"
            endpoint.unlink()
            marker = install / ".salem-removing"
            marker.touch()
            run([installed, "daemon", "start"], ok=False)
            marker.unlink()
            run([installed, "daemon", "start"])
        run([*command, confirm])
        assert not installed.exists()
        assert unrelated.read_text() == "keep"
        assert not list((base / "runtime").glob("*/endpoint.json"))
        assert json.loads(run([binary, "status"])) == before
    finally:
        if installed.exists():
            run([installed, "daemon", "stop"])
print("Uninstall preserves project state and unrelated installation files")
