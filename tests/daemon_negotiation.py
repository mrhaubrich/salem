"""Exercise version mismatch and an unknown post-dispatch result over Unix IPC."""
import json
import os
from pathlib import Path
import socket
import struct
import subprocess
import sys
import tempfile
import threading
import time

if os.name != "posix":
    print("Unix peer fixture is unavailable on this platform")
    raise SystemExit(0)

binary = Path(__file__).resolve().parents[1] / "target/debug/salem"
with tempfile.TemporaryDirectory() as temp:
    root = Path(temp).resolve()
    project = root / "project"
    project.mkdir()
    runtime = root / "runtime"
    env = {k: v for k, v in os.environ.items() if not k.startswith("SALEM_")}
    env.update(HOME=str(root / "home"), SALEM_DAEMON_HOME=str(runtime))

    def call(*args, data=None, mode="embedded", ok=True, timeout=20):
        with tempfile.TemporaryFile(mode="w+") as out, tempfile.TemporaryFile(mode="w+") as err:
            p = subprocess.run([binary, *args], cwd=project,
                               env=env | {"SALEM_RUNTIME_MODE": mode},
                               input=json.dumps(data) if data is not None else "",
                               stdout=out, stderr=err, text=True, timeout=timeout)
            out.seek(0)
            err.seek(0)
            stdout, stderr = out.read(), err.read()
        assert (p.returncode == 0) == ok, (args, stdout, stderr)
        return json.loads(stdout) if ok else stderr

    def exact(stream, size):
        result = bytearray()
        while len(result) < size:
            part = stream.recv(size - len(result))
            if not part:
                raise EOFError("peer closed")
            result.extend(part)
        return bytes(result)

    def receive(stream):
        size, = struct.unpack("!I", exact(stream, 4))
        return json.loads(exact(stream, size))

    def send(stream, value):
        data = json.dumps(value).encode()
        stream.sendall(struct.pack("!I", len(data)) + data)

    task = dict(id="A", phase="test", objective="Work", acceptance="Pass",
                steps=["Implement"], importance=2, difficulty=1, requires=[])
    call("plan", data=dict(revision=0, tasks=[task]))
    call("daemon", "start")
    try:
        endpoint_file, = runtime.glob("*/endpoint.json")
        endpoint = json.loads(endpoint_file.read_text())
        with socket.socket(socket.AF_UNIX) as stream:
            stream.settimeout(5)
            stream.connect(endpoint["socket"])
            send(stream, dict(protocol=1, token=endpoint["token"], op="_hello",
                              workspace=endpoint["workspace"], args={}))
            hello = receive(stream)
        assert hello["ok"], hello
        if os.environ.get("GITHUB_ACTIONS") == "true":
            # Hosted runners provide sudo. Check isolation with an actual
            # different UID without creating or modifying user accounts.
            probe = """
import errno, os, socket, sys
assert os.geteuid() != int(sys.argv[1])
try:
    with open(sys.argv[2], "rb"):
        pass
except PermissionError:
    pass
else:
    raise SystemExit("endpoint metadata is readable by another user")
try:
    with socket.socket(socket.AF_UNIX) as s:
        s.connect(sys.argv[3])
except OSError as exc:
    assert exc.errno in (errno.EACCES, errno.EPERM), exc
else:
    raise SystemExit("socket accepts another user")
"""
            subprocess.run(["sudo", "-n", "-u", "nobody", sys.executable, "-I", "-c", probe,
                            str(os.geteuid()), str(endpoint_file), endpoint["socket"]],
                           check=True, timeout=15, cwd="/")
    finally:
        call("daemon", "stop")

    # Reuse only the disposable endpoint path and its owner-restricted file.
    endpoint_file.write_text(json.dumps(endpoint))
    endpoint_file.chmod(0o600)
    listener = socket.socket(socket.AF_UNIX)
    listener.bind(endpoint["socket"])
    os.chmod(endpoint["socket"], 0o600)
    listener.listen(4)
    listener.settimeout(10)
    errors = []
    seen = []

    def serve(versions):
        try:
            for version, stall in versions:
                stream, _ = listener.accept()
                with stream:
                    stream.settimeout(5)
                    assert receive(stream)["op"] == "_hello"
                    send(stream, hello | {"version": version})
                    if version == hello["version"]:
                        # Close after receipt, leaving the client unable to know
                        # whether the state-changing operation was committed.
                        seen.append(receive(stream)["op"])
                        if stall:
                            # Model a committed operation whose reply never
                            # arrives before the client's real deadline.
                            with (root / "committed").open("x") as marker:
                                marker.write("once")
                            time.sleep(31)
        except BaseException as exc:
            errors.append(exc)

    thread = threading.Thread(target=serve, args=([("0.0.0", False), ("0.0.0", False),
                              (hello["version"], False), (hello["version"], True)],),
                              daemon=True)
    thread.start()
    try:
        assert "incompatible" in call("status", mode="daemon", ok=False)
        assert call("status", mode="auto")["revision"] == 1
        message = call("next", mode="auto", data=dict(revision=1), ok=False)
        assert "execution status may be unknown" in message, message
        message = call("next", mode="auto", data=dict(revision=1), ok=False, timeout=45)
        assert "execution status may be unknown" in message, message
        thread.join(timeout=10)
        assert not thread.is_alive() and not errors, errors
        assert seen == ["next", "next"], seen
        assert (root / "committed").read_text() == "once"
        assert call("status")["revision"] == 1
    finally:
        listener.close()
print("Version negotiation and unknown result handling passed")
