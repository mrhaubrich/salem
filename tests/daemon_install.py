"""Exercise installer registration inspection in a disposable user profile."""
import os
from pathlib import Path
import subprocess
import sys
import tempfile


if sys.platform != "linux":
    print("Linux systemd definition inspection test skipped on this platform")
    sys.exit(0)

binary = Path(sys.argv[1] if len(sys.argv) > 1 else "target/debug/salem").resolve()
with tempfile.TemporaryDirectory() as temp:
    base = Path(temp)
    home = base / "home"
    project = base / "project"
    mock = base / "mock"
    for directory in (home, project, mock):
        directory.mkdir()
    systemctl = mock / "systemctl"
    systemctl.write_text('#!/bin/sh\nprintf "%s\\n" "$*" >> "$MOCK_SYSTEMCTL_LOG"\nexit 0\n')
    systemctl.chmod(0o755)
    env = os.environ | {
        "HOME": str(home),
        "XDG_CONFIG_HOME": str(home / ".config"),
        "SALEM_DAEMON_HOME": str(base / "runtime"),
        "MOCK_SYSTEMCTL_LOG": str(base / "systemctl.log"),
        "PATH": str(mock) + os.pathsep + os.environ.get("PATH", ""),
    }

    def run(*args, ok=True):
        result = subprocess.run([binary, *args], cwd=project, env=env,
                                capture_output=True, text=True)
        assert (result.returncode == 0) == ok, (args, result.stdout, result.stderr)
        return result

    run("check-daemon-services", binary)
    run("daemon", "enable")
    definitions = list((home / ".config/systemd/user").glob("salem-daemon-*.service"))
    assert len(definitions) == 1
    original = definitions[0].read_bytes()
    assert "daemon startup registration" in run("check-daemon-services", binary, ok=False).stderr
    run("check-daemon-services", base / "other-salem")
    assert definitions[0].read_bytes() == original
    run("daemon", "uninstall")
    assert not definitions[0].exists()
    commands = (base / "systemctl.log").read_text().splitlines()
    assert commands == ["--user show --property=Version", "--user daemon-reload",
                        "--user enable " + definitions[0].name,
                        "--user disable " + definitions[0].name, "--user daemon-reload"]
    run("check-daemon-services", binary)
    assert project.is_dir()
    # A headless host without a user systemd manager must leave no unit
    # behind. Foreground execution remains available without systemd.
    systemctl.write_text("#!/bin/sh\nexit 1\n")
    assert run("daemon", "enable", ok=False).returncode != 0
    assert not list((home / ".config/systemd/user").glob("salem-daemon-*.service"))
    child = subprocess.Popen([binary, "daemon", "foreground"], cwd=project, env=env,
                             stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                             stderr=subprocess.DEVNULL)
    try:
        import time
        deadline = time.monotonic() + 10
        while not __import__("json").loads(run("daemon", "status").stdout)["available"]:
            assert child.poll() is None and time.monotonic() < deadline
            time.sleep(0.05)
        run("daemon", "stop")
        assert child.wait(timeout=10) == 0
    finally:
        if child.poll() is None:
            child.kill()
            child.wait()
    print("Daemon registration inspection passed")
