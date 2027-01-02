"""A failed maintenance check must not disrupt an active task."""
import json
import os
from pathlib import Path
import subprocess
import tempfile
import time

repo = Path(__file__).resolve().parents[1]
binary = repo / "target/debug" / ("salem.exe" if os.name == "nt" else "salem")
with tempfile.TemporaryDirectory() as tmp:
    base = Path(tmp).resolve()
    project = base / "project"
    project.mkdir()
    home = base / "home"
    home.mkdir()
    env = {k: v for k, v in os.environ.items() if not k.startswith("SALEM_")}
    env.update(HOME=str(home), USERPROFILE=str(home), LOCALAPPDATA=str(home / "Local"),
               APPDATA=str(home / "Roaming"), XDG_CONFIG_HOME=str(home / "config"),
               SALEM_DAEMON_HOME=str(base / "runtime"), SALEM_UPDATE_TEST="1",
               SALEM_UPDATE_TEST_RELEASE="invalid fixture", CI="1")

    def call(*args, data=None):
        with tempfile.TemporaryFile(mode="w+") as out, tempfile.TemporaryFile(mode="w+") as err:
            p = subprocess.run([binary, *args], cwd=project, env=env, text=True,
                               input=json.dumps(data) if data is not None else "",
                               stdout=out, stderr=err, timeout=30)
            out.seek(0)
            err.seek(0)
            assert p.returncode == 0, (args, err.read())
            return json.load(out)

    task = dict(id="A", phase="test", objective="Work", acceptance="Pass",
                steps=["Implement"], importance=2, difficulty=1, requires=[])
    call("update", "--json", data=dict(action="configure", policy="notify"))
    call("plan", data=dict(revision=0, tasks=[task]))
    call("next", data=dict(revision=1))
    before = call("status")
    try:
        call("daemon", "start")
        deadline = time.monotonic() + 10
        while True:
            maintenance = call("daemon", "status")["maintenance"]
            if maintenance["consecutive_failures"]:
                break
            assert time.monotonic() < deadline, maintenance
            time.sleep(0.05)
        assert maintenance["last_error"] and not maintenance["running"]
        assert call("status") == before
        call("checkpoint", data=dict(revision=2, step=1, note="active during failure"))
        assert call("status")["revision"] == 3
    finally:
        call("daemon", "stop")
print("Maintenance failure preserves active work")
