"""Cancellation while the daemon waits for the real workspace lock."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

if os.name != "posix":
    print("Directory flock test requires Unix")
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

    def command(*args, data=None):
        p = subprocess.run([binary, *args], cwd=project, env=env,
                           input=json.dumps(data) if data is not None else "",
                           capture_output=True, text=True, timeout=20)
        assert p.returncode == 0, p.stderr
        return json.loads(p.stdout)

    task = dict(id="A", phase="test", objective="Work", acceptance="Pass",
                steps=["Implement"], importance=2, difficulty=1, requires=[])
    try:
        command("daemon", "start")
        command("plan", data=dict(revision=0, tasks=[task]))
        lock = os.open(project / ".salem", os.O_RDONLY)
        server = subprocess.Popen([binary, "mcp"], cwd=project, env=env,
                                  stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                  stderr=subprocess.DEVNULL, bufsize=0)
        try:
            def send(message):
                server.stdin.write((json.dumps(message) + "\n").encode())

            def read():
                assert select.select([server.stdout], [], [], 10)[0], "MCP timeout"
                return json.loads(server.stdout.readline())

            fcntl.flock(lock, fcntl.LOCK_EX)
            send(dict(jsonrpc="2.0", id=1, method="tools/call",
                      params=dict(name="next", arguments=dict(revision=1))))
            send(dict(jsonrpc="2.0", method="notifications/cancelled",
                      params=dict(requestId=1)))
            reply = read()
            assert reply["error"]["code"] == -32800, reply
            fcntl.flock(lock, fcntl.LOCK_UN)
            assert command("status")["revision"] == 1
            send(dict(jsonrpc="2.0", id=2, method="tools/call",
                      params=dict(name="next", arguments=dict(revision=1))))
            reply = read()["result"]
            assert not reply["isError"], reply
            assert json.loads(reply["content"][0]["text"])["revision"] == 2
        finally:
            os.close(lock)
            server.stdin.close()
            if server.poll() is None:
                try:
                    server.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    server.kill()
                    server.wait()
    finally:
        command("daemon", "stop")
print("Daemon MCP lock cancellation passed")
