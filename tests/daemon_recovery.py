"""Exercise update admission and journal recovery in disposable workspaces."""
import json
import os
from pathlib import Path
import subprocess
import sqlite3
import tempfile
import time

binary = Path(__file__).resolve().parents[1] / "target/debug" / (
    "salem.exe" if os.name == "nt" else "salem")

with tempfile.TemporaryDirectory() as temp:
    root = Path(temp).resolve()
    env = {k: v for k, v in os.environ.items() if not k.startswith("SALEM_")}
    env.update(SALEM_DAEMON_HOME=str(root / "runtime"), SALEM_RUNTIME_MODE="auto",
               HOME=str(root / "home"), USERPROFILE=str(root / "home"))
    project = root / "project"
    project.mkdir()

    def call(*args, data=None, ok=True):
        # Files avoid inherited pipe handles from background processes on Windows.
        with tempfile.TemporaryFile(mode="w+") as out, tempfile.TemporaryFile(mode="w+") as err:
            p = subprocess.run([binary, *args], cwd=project, env=env,
                               input=json.dumps(data) if data is not None else "",
                               stdout=out, stderr=err, text=True, timeout=30)
            out.seek(0)
            err.seek(0)
            stdout, stderr = out.read(), err.read()
        assert (p.returncode == 0) == ok, (args, p.returncode, stdout, stderr)
        return (json.loads(stdout) if stdout.strip() else None) if ok else stderr

    try:
        call("daemon", "start")
        call("guard", data=dict(action="open", until=int(time.time())+600, limits=dict(credits=2)))
        call("guard", data=dict(action="reserve", id="held", task="A", role="code",
                                estimate=dict(credits=1, usd_micros=0)))
        call("daemon", "prepare-update", "rollback", "1.1.0", ok=False)
        call("guard", data=dict(action="settle", id="held", actual=dict(credits=1, usd_micros=0)))
        # An unreadable ledger must not authorize an update.
        db = sqlite3.connect(project / ".salem/guard.sqlite")
        try:
            db.execute("BEGIN EXCLUSIVE")
            call("daemon", "prepare-update", "rollback", "1.1.0", ok=False)
        finally:
            db.rollback()
            db.close()
        assert not call("daemon", "status")["update_prepared"]
        # Activation requires a verified staged update.
        call("daemon", "prepare-update", "activate", ok=False)
        prepared = call("daemon", "prepare-update", "rollback", "1.1.0")
        assert prepared["ready"] and prepared["version"] == "1.1.0"
        assert call("daemon", "status")["update_prepared"]
        call("daemon", "prepare-update", "rollback", "1.1.0", ok=False)
        assert call("daemon", "status")["update_prepared"]
        call("status", ok=False) if env.get("SALEM_RUNTIME_MODE") == "daemon" else None
        call("daemon", "resume", "wrong", ok=False)
        call("daemon", "resume", prepared["receipt"])
        prepared = call("daemon", "prepare-update", "rollback", "1.1.0")
        call("daemon", "stop")
        call("plan", data=dict(revision=0, tasks=[]), ok=False)
        call("artifacts", data=dict(action="register", plan_id="default", id="test", revision=1), ok=False)
        call("update-handoff", "finish", str(project), prepared["receipt"], "rollback", "1.0.0", ok=False)
        call("update-handoff", "finish", str(project), prepared["receipt"], "rollback", "1.1.0", str(binary), str(binary), ok=False)
        call("update-handoff", "cancel", str(project), prepared["receipt"])
        call("daemon", "start")
        task = dict(id="A", phase="base", objective="Work", acceptance="Pass",
                    steps=["Implement"], importance=2, difficulty=1, requires=[])
        call("plan", data=dict(revision=0, tasks=[task]))
        call("next", data=dict(revision=1))
        call("daemon", "prepare-update", "rollback", "1.1.0", ok=False)
        assert not call("daemon", "status")["update_prepared"]
        before = call("status")
        call("daemon", "stop")
        # Snapshots are disposable. Journal replay must preserve committed state.
        cache = project / ".salem/cache"
        for snapshot in cache.glob("*.sqlite3"):
            snapshot.unlink()
        call("daemon", "start")
        after = call("status")
        assert before["revision"] == after["revision"]
        assert before["states"] == after["states"]
        assert before["active"] == after["active"]
        doctor = call("daemon", "doctor")
        assert doctor["storage"]["state"] in ("healthy", "unknown")
        assert "resident_kib" in doctor["status"]["resources"]
        call("daemon", "stop")
        parent = project
        project = parent / "nested"
        project.mkdir()
        (project / ".git").mkdir()
        call("daemon", "start")
        nested = call("daemon", "prepare-update", "rollback", "1.1.0")
        assert (project / ".salem/update-prepared.json").exists()
        call("plan", data=dict(revision=0, tasks=[]), ok=False)
        call("guard", data=dict(action="status"), ok=False)
        call("daemon", "resume", nested["receipt"])
    finally:
        call("daemon", "stop")
print("Daemon update admission and journal recovery passed")
