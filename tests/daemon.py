"""Black-box daemon integration tests. Run after building target/debug/salem."""
import concurrent.futures
import json
import os
from pathlib import Path
import signal
import socket
import struct
import subprocess
import sys
import tempfile
import time

exe = Path(__file__).resolve().parents[1] / "target/debug/salem"
if os.name == "nt":
    exe = exe.with_suffix(".exe")


with tempfile.TemporaryDirectory() as tmp:
    base = Path(tmp).resolve()
    root = base / "project"
    other = base / "other-project"
    home = base / "user"
    runtime = base / "runtime"
    for directory in (root, other, home):
        directory.mkdir()
    env = {key: value for key, value in os.environ.items() if not key.startswith("SALEM_")}
    env.update(HOME=str(home), USERPROFILE=str(home), LOCALAPPDATA=str(home),
               XDG_CONFIG_HOME=str(home / ".config"), SALEM_DAEMON_HOME=str(runtime))

    def call(*args, data=None, mode=None, cwd=root, ok=True, parse=True, extra_env=None):
        child_env = env.copy()
        if mode is not None:
            child_env["SALEM_RUNTIME_MODE"] = mode
        if extra_env:
            child_env.update(extra_env)
        if os.name == "nt" and args[:1] == ("daemon",):
            # A background child may inherit pipe handles on Windows. Files
            # avoid waiting for pipe EOF after the launcher has exited.
            import uuid
            stem = base / str(uuid.uuid4())
            out, err = stem.with_suffix(".out"), stem.with_suffix(".err")
            with out.open("w+") as stdout, err.open("w+") as stderr:
                child = subprocess.run([exe, *args], stdin=subprocess.DEVNULL,
                                       stdout=stdout, stderr=stderr, cwd=cwd,
                                       env=child_env, text=True, timeout=20)
                stdout.seek(0)
                stderr.seek(0)
                p = subprocess.CompletedProcess(child.args, child.returncode,
                                                stdout.read(), stderr.read())
        else:
            p = subprocess.run([exe, *args], input=json.dumps(data) if data is not None else "",
                               cwd=cwd, env=child_env, text=True, capture_output=True, timeout=20)
        assert (p.returncode == 0) == ok, (args, mode, p.returncode, p.stdout, p.stderr)
        if ok:
            return json.loads(p.stdout) if parse else p.stdout

    def daemon(action, **kwargs):
        return call("daemon", action, **kwargs)

    def wait_available(available):
        deadline = time.monotonic() + 10
        while time.monotonic() < deadline:
            state = daemon("status")
            if state["available"] == available:
                return state
            time.sleep(0.05)
        raise AssertionError(("daemon availability timeout", available, state))

    try:
        # Ordinary use does not start a daemon, and explicit daemon mode cannot
        # silently fall back to embedded execution.
        assert not daemon("status")["available"]
        initial = call("status")
        assert initial["revision"] == 0
        assert call("status", mode="embedded") == initial
        assert not daemon("status")["available"]
        call("status", mode="daemon", ok=False)
        assert not daemon("status")["available"]

        daemon("start")
        running = wait_available(True)
        assert running["compatible"] and running["pid"] > 0
        assert not daemon("status", cwd=other)["available"]
        call("status", mode="daemon", cwd=other, ok=False)
        assert call("status", mode="daemon") == initial
        assert call("status", mode="auto") == initial

        task = dict(id="A", phase="base", objective="Implement A", acceptance="Tests pass",
                    steps=["Implement", "Review"], importance=2, difficulty=2, requires=[])
        planned = call("plan", data=dict(revision=0, tasks=[task]), mode="auto")
        assert planned["revision"] == 1
        status = call("status", mode="embedded")
        assert status == call("status", mode="daemon")

        # A stricter client policy must never be lost to the daemon's
        # environment. Auto may execute locally before dispatch, while explicit
        # daemon mode rejects the incompatible environment.
        strict = {"SALEM_MODEL_BUDGET": "strict"}
        local = call("preflight", data=dict(id="A"), mode="embedded", extra_env=strict)
        assert local["budget"] == "strict"
        assert call("preflight", data=dict(id="A"), mode="auto", extra_env=strict) == local
        call("preflight", data=dict(id="A"), mode="daemon", extra_env=strict, ok=False)

        # Concurrent clients must observe a consistent state. Only one
        # revision-checked mutation can win.
        with concurrent.futures.ThreadPoolExecutor(max_workers=8) as pool:
            statuses = list(pool.map(lambda _: call("status", mode="daemon"), range(24)))
        assert all(state == status for state in statuses)

        def claim(_):
            p = subprocess.run([exe, "next"], input=json.dumps(dict(revision=1)),
                               cwd=root, env=env | {"SALEM_RUNTIME_MODE": "auto"},
                               text=True, capture_output=True, timeout=20)
            return p.returncode == 0

        with concurrent.futures.ThreadPoolExecutor(max_workers=8) as pool:
            wins = list(pool.map(claim, range(8)))
        assert sum(wins) == 1, wins
        assert call("status", mode="daemon") == call("status", mode="embedded")

        daemon("restart")
        restarted = wait_available(True)
        assert restarted["pid"] != running["pid"]
        assert call("status", mode="daemon") == call("status", mode="embedded")
        daemon("doctor", parse=False)
        daemon("logs", parse=False)
        daemon("stop")
        wait_available(False)
        call("status", mode="daemon", ok=False)
        assert call("status", mode="auto") == call("status", mode="embedded")
        assert not daemon("status")["available"]

        foreground = subprocess.Popen([exe, "daemon", "foreground"], cwd=root, env=env,
                                      stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                                      stderr=subprocess.DEVNULL)
        try:
            wait_available(True)
            assert call("status", mode="daemon") == call("status", mode="embedded")
            daemon("stop")
            wait_available(False)
            assert foreground.wait(timeout=10) == 0
        finally:
            if foreground.poll() is None:
                foreground.terminate()
                foreground.wait(timeout=10)

        # Simultaneous starters must converge on one owner. Kill only the
        # disposable daemon just started here and verify journal recovery.
        with concurrent.futures.ThreadPoolExecutor(max_workers=4) as pool:
            starts = list(pool.map(lambda _: daemon("start"), range(4)))
        assert len({state["pid"] for state in starts}) == 1, starts
        snapshot = call("status", mode="embedded")
        os.kill(starts[0]["pid"], signal.SIGTERM)
        wait_available(False)
        daemon("start")
        assert call("status", mode="daemon") == snapshot
        daemon("stop")

        # A raw client with the endpoint token must not inherit the
        # daemon's trusted-check authorization. Use a harmless marker and
        # prove the same check works when explicitly run by the host.
        trust = base / "trust.json"
        marker = base / "check-marker"
        (other / "source").write_text("test")
        trust.write_text(json.dumps({"workspace": str(other), "checks": {
            "unit": {"argv": [sys.executable, "-c",
                              f"from pathlib import Path; Path({str(marker)!r}).write_text('ran')"],
                     "timeout_seconds": 5}}}))
        trusted = {"SALEM_TRUST": str(trust)}
        task2 = task | {"files": ["source"], "check": "unit", "steps": ["Implement"]}
        call("plan", cwd=other, mode="embedded", data=dict(revision=0, tasks=[task2]))
        call("next", cwd=other, mode="embedded", data=dict(revision=1))
        call("checkpoint", cwd=other, mode="embedded",
             data=dict(revision=2, step=1, note="done"))
        call("complete", cwd=other, mode="embedded", data=dict(revision=3, evidence="done"))
        daemon("start", cwd=other, extra_env=trusted)
        try:
            endpoint_file, = runtime.glob("*/endpoint.json")
            if os.name == "nt":
                # Runtime objects must grant access only to the current user.
                script = (
                    "$a = Get-Acl -LiteralPath $env:SALEM_TEST_ACL_PATH; "
                    "$s = @($a.GetAccessRules($true,$true,"
                    "[System.Security.Principal.SecurityIdentifier]) | "
                    "ForEach-Object { $_.IdentityReference.Value }); "
                    "@{ protected=$a.AreAccessRulesProtected; sids=@($s); "
                    "user=[System.Security.Principal.WindowsIdentity]::GetCurrent().User.Value } "
                    "| ConvertTo-Json -Compress"
                )
                for path in (endpoint_file.parent, endpoint_file,
                             endpoint_file.parent / "daemon.lock",
                             endpoint_file.parent / "daemon.log",
                             endpoint_file.parent / "events.log"):
                    result = subprocess.check_output(
                        ["pwsh", "-NoProfile", "-Command", script], text=True,
                        env=env | {"SALEM_TEST_ACL_PATH": str(path)})
                    acl = json.loads(result)
                    assert acl["protected"] and acl["sids"] and all(
                        sid == acl["user"] for sid in acl["sids"]), acl
            endpoint = json.loads(endpoint_file.read_text())
            class PipeStream:
                def __init__(self, name):
                    self.file = open(name, "r+b", buffering=0)

                def __enter__(self):
                    return self

                def __exit__(self, *args):
                    self.file.close()

                def sendall(self, data):
                    while data:
                        n = self.file.write(data)
                        if not n:
                            raise OSError("pipe write failed")
                        data = data[n:]

                def recv(self, size):
                    return self.file.read(size)

            def connect_raw():
                if "pipe" in endpoint:
                    return PipeStream(endpoint["pipe"])
                if "socket" in endpoint:
                    stream = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
                    stream.settimeout(5)
                    stream.connect(endpoint["socket"])
                    return stream
                host, port = endpoint["address"].rsplit(":", 1)
                return socket.create_connection((host, int(port)), timeout=5)

            def receive_exact(stream, size):
                data = bytearray()
                while len(data) < size:
                    chunk = stream.recv(size - len(data))
                    if not chunk:
                        raise EOFError("daemon closed connection")
                    data.extend(chunk)
                return bytes(data)

            def exchange(stream, op, args, workspace=None, protocol=1):
                payload = json.dumps(dict(protocol=protocol, token=endpoint["token"],
                                          op=op, args=args, workspace=workspace or endpoint["workspace"])).encode()
                stream.sendall(struct.pack("!I", len(payload)) + payload)
                size, = struct.unpack("!I", receive_exact(stream, 4))
                return json.loads(receive_exact(stream, size))

            with connect_raw() as stream:
                assert not exchange(stream, "_hello", {}, workspace="wrong-workspace")["ok"]
            with connect_raw() as stream:
                incompatible = exchange(stream, "_hello", {}, protocol=2)
                assert not incompatible["ok"] and "incompatible protocol" in incompatible["error"]
            # A malformed endpoint must fail closed even in auto mode.
            original = endpoint_file.read_bytes()
            try:
                bad = dict(endpoint)
                if "pipe" in bad:
                    bad["pipe"] = r"\\.\pipe\unrelated"
                elif "socket" in bad:
                    bad["socket"] = str(base / "unrelated")
                else:
                    bad["address"] = "192.0.2.1:1234"
                endpoint_file.write_text(json.dumps(bad))
                call("status", cwd=other, mode="auto", ok=False)
            finally:
                endpoint_file.write_bytes(original)

            with connect_raw() as stream:
                assert exchange(stream, "_hello", {})["ok"]
                try:
                    response = exchange(stream, "check", dict(revision=4, id="A"))
                    assert not response["ok"], response
                except EOFError:
                    pass
            assert not marker.exists()
            call("check", cwd=other, mode="embedded", extra_env=trusted,
                 data=dict(revision=4, id="A"))
            assert marker.read_text() == "ran"
        finally:
            daemon("stop", cwd=other)

        # Login configuration calls OS service managers. Use disposable
        # stand-ins on Unix so the test never modifies real user services.
        if sys.platform.startswith("linux") or sys.platform == "darwin":
            mock_bin = base / "mock-bin"
            mock_bin.mkdir()
            for name in ("systemctl", "launchctl"):
                stub = mock_bin / name
                stub.write_text("#!/bin/sh\n[ \"$1\" = print ] && exit 1\nexit 0\n"
                                if name == "launchctl" else "#!/bin/sh\nexit 0\n")
                stub.chmod(0o755)
            env["PATH"] = str(mock_bin) + os.pathsep + env.get("PATH", "")
            daemon("enable", parse=False)
            service_dir, pattern = ((home / ".config/systemd/user", "salem-daemon-*.service")
                                    if sys.platform.startswith("linux") else
                                    (home / "Library/LaunchAgents", "org.salem.daemon.*.plist"))
            services = list(service_dir.glob(pattern))
            assert len(services) == 1 and services[0].is_file()
            daemon("disable", parse=False)
            assert not services[0].exists()
    finally:
        subprocess.run([exe, "daemon", "stop"], cwd=root, env=env,
                       input="", text=True, capture_output=True, timeout=20)

print("Daemon lifecycle, isolation, runtime parity and concurrent clients passed")
