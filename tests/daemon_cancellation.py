"""Cancel an MCP request while the daemon waits for the workspace lock."""
import json
import os
from pathlib import Path
import queue
import subprocess
import sys
import tempfile
import threading

if os.name == "nt":
    import msvcrt
else:
    import fcntl

binary = Path(__file__).resolve().parents[1] / (
    "target/debug/salem.exe" if os.name == "nt" else "target/debug/salem")

with tempfile.TemporaryDirectory() as temp:
    root = Path(temp).resolve()
    project = root / "project"
    project.mkdir()
    env = {k: v for k, v in os.environ.items() if not k.startswith("SALEM_")}
    env.update(SALEM_DAEMON_HOME=str(root / "runtime"), SALEM_RUNTIME_MODE="daemon",
               HOME=str(root / "home"), USERPROFILE=str(root / "home"))

    def command(*args, data=None):
        # File handles keep background children from delaying pipe EOF.
        with tempfile.TemporaryFile(mode="w+") as out, tempfile.TemporaryFile(mode="w+") as err:
            p = subprocess.run([binary, *args], cwd=project, env=env,
                               input=json.dumps(data) if data is not None else "",
                               stdout=out, stderr=err, text=True, timeout=30)
            out.seek(0)
            err.seek(0)
            assert p.returncode == 0, err.read()
            return json.load(out)

    task = dict(id="A", phase="test", objective="Work", acceptance="Pass",
                steps=["Implement"], importance=2, difficulty=1, requires=[])
    try:
        command("daemon", "start")
        command("plan", data=dict(revision=0, tasks=[task]))
        if os.name == "nt":
            lock = os.open(project / ".salem/coordinator.lock", os.O_RDWR | os.O_BINARY)
        else:
            lock = os.open(project / ".salem", os.O_RDONLY)

        def acquire():
            if os.name == "nt":
                os.lseek(lock, 0, os.SEEK_SET)
                msvcrt.locking(lock, msvcrt.LK_NBLCK, 1)
            else:
                fcntl.flock(lock, fcntl.LOCK_EX)

        def release():
            if os.name == "nt":
                os.lseek(lock, 0, os.SEEK_SET)
                msvcrt.locking(lock, msvcrt.LK_UNLCK, 1)
            else:
                fcntl.flock(lock, fcntl.LOCK_UN)

        server = subprocess.Popen([binary, "mcp"], cwd=project, env=env,
                                  stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                  stderr=subprocess.DEVNULL, bufsize=0)
        replies = queue.Queue()

        def collect():
            for line in server.stdout:
                replies.put(line)
            replies.put(None)

        reader = threading.Thread(target=collect, daemon=True)
        reader.start()
        try:
            def send(message):
                server.stdin.write((json.dumps(message) + "\n").encode())

            def read():
                line = replies.get(timeout=10)
                assert line is not None, "MCP closed"
                return json.loads(line)

            acquire()
            send(dict(jsonrpc="2.0", id=1, method="tools/call",
                      params=dict(name="next", arguments=dict(revision=1))))
            send(dict(jsonrpc="2.0", method="notifications/cancelled",
                      params=dict(requestId=1)))
            reply = read()
            assert reply["error"]["code"] == -32800, reply
            release()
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
            reader.join(timeout=5)
    finally:
        command("daemon", "stop")
print("Daemon MCP lock cancellation passed")
subprocess.run([sys.executable, Path(__file__).with_name("daemon_negotiation.py")],
               check=True, timeout=60)
for test, timeout in (("daemon_uninstall.py", 120), ("daemon_failure.py", 120),
                      ("daemon_legacy.py", 720)):
    subprocess.run([sys.executable, Path(__file__).with_name(test)],
                   check=True, timeout=timeout)
