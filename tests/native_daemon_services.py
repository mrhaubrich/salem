"""Opt-in native registration test for disposable hosted CI runners only."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

if os.environ.get("SALEM_TEST_NATIVE_SERVICES") != "1":
    print("Native service test requires an explicitly disposable CI runner")
    sys.exit(0)

if sys.platform == "darwin":
    uid = subprocess.check_output(["id", "-u"], text=True).strip()
    available = subprocess.run(["launchctl", "print", f"gui/{uid}"],
                               stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    if available.returncode:
        raise SystemExit("No launchd GUI user domain available on this runner")
elif os.name != "nt":
    raise SystemExit("Native registration test supports macOS and Windows")

binary = (Path(__file__).resolve().parents[1] / "target/debug" /
          ("salem.exe" if os.name == "nt" else "salem")).resolve()
with tempfile.TemporaryDirectory() as tmp:
    base = Path(tmp).resolve()
    project = base / "project"
    project.mkdir()
    home = base / "home"
    home.mkdir()
    env = {k: v for k, v in os.environ.items() if not k.startswith("SALEM_")}
    env.update(HOME=str(home), SALEM_DAEMON_HOME=str(base / "runtime"))

    def run(*args, ok=True):
        with tempfile.TemporaryFile(mode="w+") as out, tempfile.TemporaryFile(mode="w+") as err:
            p = subprocess.run([binary, *args], cwd=project, env=env, stdin=subprocess.DEVNULL,
                               stdout=out, stderr=err, text=True, timeout=60)
            out.seek(0)
            err.seek(0)
            assert (p.returncode == 0) == ok, (args, p.returncode, out.read(), err.read())
            return out.read()

    try:
        run("daemon", "enable")
        run("check-daemon-services", str(binary), ok=False)
        run("daemon", "enable")
        run("daemon", "stop")
        run("daemon", "disable")
        run("check-daemon-services", str(binary))
        run("daemon", "disable")
    finally:
        run("daemon", "stop")
        run("daemon", "disable")
print("Native per-user registration and removal passed")
