"""Black-box update discovery checks. Run after cargo build in the repository.

Debug-only release and clock fixtures prevent network access. All profiles,
including the Windows application data directories, are disposable.
"""
import json
import os
from pathlib import Path
import subprocess
import tempfile

if not __debug__:
    raise SystemExit("Update checks require Python assertions")

BINARY = Path(__file__).resolve().parents[1] / "target/debug" / (
    "salem.exe" if os.name == "nt" else "salem"
)
NOW = 1_800_000_000


class Profile:
    def __init__(self, directory):
        self.root = Path(directory).resolve()
        self.home = self.root / "home"
        self.home.mkdir()
        self.work = self.root / "work"
        self.work.mkdir()
        self.env = {
            key: value for key, value in os.environ.items()
            if not key.upper().startswith("SALEM_")
        }
        self.env.update(
            HOME=str(self.home),
            USERPROFILE=str(self.home),
            LOCALAPPDATA=str(self.home / "Local"),
            APPDATA=str(self.home / "Roaming"),
            XDG_CONFIG_HOME=str(self.home / "config"),
            XDG_CACHE_HOME=str(self.home / "cache"),
            XDG_DATA_HOME=str(self.home / "data"),
            SALEM_UPDATE_TEST="1",
            SALEM_UPDATE_TEST_NOW=str(NOW),
            CI="1",
        )

    def release(self, version, *, prerelease=False, draft=False):
        self.env["SALEM_UPDATE_TEST_RELEASE"] = json.dumps(dict(
            tag_name="v" + version, draft=draft, prerelease=prerelease
        ))

    def offline(self):
        self.env.pop("SALEM_UPDATE_TEST_RELEASE", None)

    def call(self, action, *, mcp=False, ok=True, **fields):
        report = dict(action=action, **fields)
        if mcp:
            request = dict(jsonrpc="2.0", id=1, method="tools/call",
                           params=dict(name="update", arguments=dict(report=report)))
            command = [str(BINARY), "mcp"]
        else:
            request = report
            command = [str(BINARY), "update", "--json"]
        process = subprocess.run(command, cwd=self.work, env=self.env,
                                 input=json.dumps(request), text=True,
                                 capture_output=True, timeout=15)
        assert "panicked" not in process.stderr, process.stderr
        if mcp:
            assert process.returncode == 0, process.stderr
            result = json.loads(process.stdout)["result"]
            assert bool(result.get("isError")) != ok, result
            if ok:
                return json.loads(result["content"][0]["text"])
        else:
            assert (process.returncode == 0) == ok, (report, process.stderr, process.stdout)
            if ok:
                return json.loads(process.stdout)


def policy_matrix():
    # Stable releases are classified against the running binary's 0.20.0.
    versions = {
        "0.20.0": None, "0.20.1": "patch",
        "0.21.0": "minor", "1.0.0": "major",
    }
    allowed = {
        "manual": set(), "notify": {"patch", "minor", "major"},
        "patch": {"patch"}, "minor": {"patch", "minor"},
        "all": {"patch", "minor", "major"},
    }
    for policy, eligible in allowed.items():
        for version, change in versions.items():
            with tempfile.TemporaryDirectory() as directory:
                profile = Profile(directory)
                profile.release(version)
                profile.call("configure", policy=policy)
                result = profile.call("check")
                assert result["change"] == change, (policy, version, result)
                assert result["eligible"] == (change in eligible), (policy, version, result)
                assert result["update_available"] == (change is not None), result
                assert result["install_automatic"] is False, result
    with tempfile.TemporaryDirectory() as directory:
        profile = Profile(directory)
        profile.release("0.20.1")
        profile.call("configure", policy="disabled")
        result = profile.call("check")
        assert result["source"] == "disabled" and not result["eligible"], result
        profile.call("configure", policy="manual")
        assert profile.call("check")["source"] == "network"


def prereleases():
    for version, flags in [
        ("0.20.0-rc.1", dict(prerelease=True)),
        ("0.20.0-rc.1", dict(prerelease=False)),
        ("0.20.0", dict(draft=True)),
    ]:
        with tempfile.TemporaryDirectory() as directory:
            profile = Profile(directory)
            profile.release(version, **flags)
            profile.call("configure", policy="all")
            result = profile.call("check")
            assert result["source"] == "offline" and not result["eligible"], result


def host_diagnostics():
    with tempfile.TemporaryDirectory() as directory:
        profile = Profile(directory)
        profile.release("0.20.1")
        hosts = dict(cli="0.20.0", mcp="2025-06-18", skill="0.20.0",
                     schema=11, provider="example", peers={
                         "same": "0.20.0", "different": "0.16.0"})
        result = profile.call("check", host_versions=hosts)
        diagnostics = result["diagnostics"]
        assert diagnostics["cli"]["status"] == "compatible", diagnostics
        assert diagnostics["mcp"]["status"] == "compatible", diagnostics
        assert diagnostics["schema"]["status"] == "compatible", diagnostics
        assert diagnostics["skill"]["status"] == "compatible", diagnostics
        assert diagnostics["provider"]["status"] == "unknown", diagnostics
        assert diagnostics["peers"]["same"]["status"] == "compatible", diagnostics
        assert diagnostics["peers"]["different"]["status"] == "unknown", diagnostics
        hosts.update(cli="0.16.0", mcp="unsupported", schema=999)
        diagnostics = profile.call("check", mcp=True, host_versions=hosts)["diagnostics"]
        assert diagnostics["mcp"]["status"] == "incompatible", diagnostics
        assert diagnostics["schema"]["status"] == "incompatible", diagnostics
        hosts["schema"] = 1
        hosts["skill"] = "0.16.0"
        diagnostics = profile.call("check", host_versions=hosts)["diagnostics"]
        assert diagnostics["schema"]["status"] == "compatible", diagnostics
        assert diagnostics["skill"]["status"] == "unknown", diagnostics
        hosts["schema"] = 0
        assert profile.call("check", host_versions=hosts)["diagnostics"]["schema"]["status"] == "incompatible"



def retry_and_offline():
    with tempfile.TemporaryDirectory() as directory:
        profile = Profile(directory)
        assert profile.call("check")["source"] == "disabled"
        assert not list(profile.home.iterdir())
        profile.call("configure", policy="manual")
        assert profile.call("check")["source"] == "offline"
        profile.release("0.20.1")
        profile.env["SALEM_UPDATE_TEST_NOW"] = str(NOW + 899)
        assert profile.call("check")["source"] == "offline"
        profile.env["SALEM_UPDATE_TEST_NOW"] = str(NOW + 900)
        assert profile.call("check")["latest_version"] == "0.20.1"



def notification_dedup():
    # A real terminal is needed for startup notices. Windows has no stdlib PTY.
    if os.name != "posix":
        return
    import select
    import pty
    with tempfile.TemporaryDirectory() as directory:
        profile = Profile(directory)
        profile.release("0.20.1")

        def startup():
            master, slave = pty.openpty()
            try:
                process = subprocess.Popen([str(BINARY), "status"], cwd=profile.work,
                                           env=profile.env, stdout=subprocess.PIPE,
                                           stderr=slave, stdin=subprocess.DEVNULL)
                process.communicate(timeout=15)
                assert process.returncode == 0
                # Darwin can discard pending output on the last slave close.
                # Keep this descriptor alive until the ordered marker arrives.
                marker = b"__end_of_salem_notice__"
                assert os.write(slave, marker) == len(marker)
                output = bytearray()
                while marker not in output:
                    assert select.select([master], [], [], 5)[0], output
                    chunk = os.read(master, 4096)
                    assert chunk, output
                    output.extend(chunk)
                return output.decode()
            finally:
                if slave is not None:
                    os.close(slave)
                os.close(master)

        profile.call("configure", policy="manual")
        assert "is available" not in startup()
        profile.call("configure", policy="notify")
        assert "Salem 0.20.1 is available" in startup()
        assert "is available" not in startup()
        profile.release("0.20.2")
        profile.env["SALEM_UPDATE_TEST_NOW"] = str(NOW + 86401)
        assert "Salem 0.20.2 is available" in startup()
        assert "is available" not in startup()



def main():
    with tempfile.TemporaryDirectory() as directory:
        profile = Profile(directory)
        profile.release("0.20.1")
        status = profile.call("status")
        assert status["install_automatic"] is False
        assert profile.call("status", mcp=True)["policy"] == status["policy"]
        profile.call("configure", policy="invalid", ok=False)
        profile.call("configure", policy="notify", mcp=True, ok=False)
        profile.call("check", unexpected=True, ok=False)
        profile.call("configure", policy="notify")
        result = profile.call("check")
        assert result["latest_version"] == "0.20.1", result
        assert result["update_available"] and result["eligible"], result
        assert result["change"] == "patch" and not result["install_automatic"], result
        assert profile.call("check", mcp=True)["source"] == "cache"
        profile.release("0.20.2")
        assert profile.call("check")["latest_version"] == "0.20.1"
        profile.env["SALEM_UPDATE_TEST_NOW"] = str(NOW + 86401)
        result = profile.call("check")
        assert result["latest_version"] == "0.20.2", result
        profile.offline()
        profile.env["SALEM_UPDATE_TEST_NOW"] = str(NOW + 3 * 86400)
        result = profile.call("check")
        assert result["source"] == "offline_cache", result
        assert result["latest_version"] == "0.20.2", result
        profile.env["SALEM_UPDATE_TEST_NOW"] = str(NOW + 10 * 86400)
        result = profile.call("check")
        assert result["source"] == "offline", result
        assert not result["install_automatic"]
    policy_matrix()
    prereleases()
    host_diagnostics()
    notification_dedup()
    retry_and_offline()
    print("Update discovery checks passed")


if __name__ == "__main__":
    main()
