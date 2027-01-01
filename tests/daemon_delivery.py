"""A lost post-commit reply must not produce a second transition."""
import json
import os
from pathlib import Path
import socket
import struct
import subprocess
import tempfile
import time

binary = Path(__file__).resolve().parents[1] / (
    "target/debug/salem.exe" if os.name == "nt" else "target/debug/salem")

with tempfile.TemporaryDirectory() as temp:
    root = Path(temp).resolve()
    project = root / "project"
    project.mkdir()
    runtime = root / "runtime"
    env = {k: v for k, v in os.environ.items() if not k.startswith("SALEM_")}
    env.update(SALEM_DAEMON_HOME=str(runtime), SALEM_RUNTIME_MODE="daemon",
               HOME=str(root / "home"), USERPROFILE=str(root / "home"))

    def call(*args, data=None, mode="daemon"):
        with tempfile.TemporaryFile(mode="w+") as out, tempfile.TemporaryFile(mode="w+") as err:
            p = subprocess.run([binary, *args], cwd=project, env=env | {"SALEM_RUNTIME_MODE": mode},
                               input=json.dumps(data) if data is not None else "",
                               stdout=out, stderr=err, text=True, timeout=45)
            out.seek(0)
            err.seek(0)
            assert p.returncode == 0, (args, err.read())
            return json.load(out)

    def read_exact(stream, size):
        data = bytearray()
        while len(data) < size:
            part = stream.read(size - len(data))
            if not part:
                raise EOFError("connection closed")
            data.extend(part)
        return bytes(data)

    def send(stream, value):
        data = json.dumps(value).encode()
        pending = memoryview(struct.pack("!I", len(data)) + data)
        while pending:
            n = stream.write(pending)
            if not n:
                raise EOFError("connection closed")
            pending = pending[n:]

    def receive(stream):
        size, = struct.unpack("!I", read_exact(stream, 4))
        return json.loads(read_exact(stream, size))

    try:
        call("daemon", "start")
        task = dict(id="A", phase="base", objective="Work", acceptance="Pass",
                    steps=["Implement"], importance=2, difficulty=1, requires=[])
        call("plan", data=dict(revision=0, tasks=[task]), mode="embedded")
        endpoint_file, = runtime.glob("*/endpoint.json")
        endpoint = json.loads(endpoint_file.read_text())
        sock = None
        if os.name == "nt":
            stream = open(endpoint["pipe"], "r+b", buffering=0)
        else:
            sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
            sock.settimeout(10)
            sock.connect(endpoint["socket"])
            stream = sock.makefile("rwb", buffering=0)
        request = dict(revision=1, operation_id="lost-reply-test")
        common = dict(protocol=1, token=endpoint["token"])
        with stream:
            send(stream, common | dict(op="_hello", workspace=endpoint["workspace"]))
            assert receive(stream)["ok"]
            send(stream, common | dict(op="next", args=request, controlled=True,
                scope=dict(workspace=endpoint["workspace"], plan="default", authority="workspace",
                           deadline_ms=30000, cancellation="acknowledged")))
            assert receive(stream)["kind"] == "commit"
            send(stream, {"commit": True})
            # The response is deliberately never read.
        if sock:
            sock.close()
        deadline = time.monotonic() + 10
        while True:
            state = call("status", mode="embedded")
            if state["revision"] == 2:
                break
            assert time.monotonic() < deadline, state
            time.sleep(0.05)
        call("next", data=request)
        after = call("status", mode="embedded")
        assert after["revision"] == 2 and after["active"] == state["active"], after
    except BaseException as exc:
        print("Delivery test failed before shutdown:", repr(exc), flush=True)
        raise
    finally:
        call("daemon", "stop")
print("Lost daemon reply preserves one committed transition")
