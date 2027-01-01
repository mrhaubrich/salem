"""Kill the daemon while a request waits for the workspace lock."""
import json
import os
from pathlib import Path
import signal
import subprocess
import sys
import tempfile
import time

if os.name != "posix":
    print("Workspace flock crash test requires Unix")
    sys.exit(0)

import fcntl
import select

binary = Path(__file__).resolve().parents[1] / "target/debug/salem"
with tempfile.TemporaryDirectory() as temp:
    root = Path(temp).resolve()
    project = root / "project"
    project.mkdir()
    env = {k: v for k, v in os.environ.items() if not k.startswith("SALEM_")}
    env.update(SALEM_DAEMON_HOME=str(root / "runtime"), SALEM_RUNTIME_MODE="daemon",
               HOME=str(root / "home"))

    def call(*args, data=None, mode="daemon"):
        with tempfile.TemporaryFile(mode="w+") as out, tempfile.TemporaryFile(mode="w+") as err:
            p = subprocess.run([binary, *args], cwd=project,
                               env=env | {"SALEM_RUNTIME_MODE": mode},
                               input=json.dumps(data) if data is not None else "",
                               stdout=out, stderr=err, text=True, timeout=30)
            out.seek(0)
            err.seek(0)
            assert p.returncode == 0, (args, err.read())
            return json.load(out)

    task = dict(id="A", phase="test", objective="Work", acceptance="Pass",
                steps=["Implement"], importance=2, difficulty=1, requires=[])
    server = None
    lock = None
    try:
        call("daemon", "start")
        call("plan", data=dict(revision=0, tasks=[task]), mode="embedded")
        lock = os.open(project / ".salem", os.O_RDONLY)
        fcntl.flock(lock, fcntl.LOCK_EX)
        server = subprocess.Popen([binary, "mcp"], cwd=project, env=env,
                                  stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                  stderr=subprocess.DEVNULL, bufsize=0)
        message = dict(jsonrpc="2.0", id=1, method="tools/call",
                       params=dict(name="next", arguments=dict(revision=1)))
        server.stdin.write((json.dumps(message) + "\n").encode())
        deadline = time.monotonic() + 10
        while True:
            status = call("daemon", "status")
            if status["active_operations"]:
                break
            assert time.monotonic() < deadline, status
            time.sleep(0.02)
        os.kill(status["pid"], signal.SIGKILL)
        assert select.select([server.stdout], [], [], 10)[0], "MCP did not detect crash"
        reply = json.loads(server.stdout.readline())
        assert "error" in reply or reply.get("result", {}).get("isError"), reply
        fcntl.flock(lock, fcntl.LOCK_UN)
        assert call("status", mode="embedded")["revision"] == 1
        call("daemon", "start")
        assert call("next", data=dict(revision=1))["revision"] == 2
    finally:
        if lock is not None:
            os.close(lock)
        if server is not None:
            server.stdin.close()
            try:
                server.wait(timeout=10)
            except subprocess.TimeoutExpired:
                server.kill()
                server.wait()
        call("daemon", "stop")
print("Daemon crash during active request recovered without duplicate commit")
