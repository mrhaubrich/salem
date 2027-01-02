"""Exercise a real previous release and the candidate against a disposable journal."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import tempfile

if sys.platform != "linux" or os.environ.get("GITHUB_ACTIONS") != "true":
    print("Legacy build requires the Linux CI checkout with release tags")
    raise SystemExit(0)

repo = Path(__file__).resolve().parents[1]
new = repo / "target/debug/salem"
with tempfile.TemporaryDirectory() as tmp:
    base = Path(tmp)
    source = base / "source"
    source.mkdir()
    archive = base / "previous.tar"
    with archive.open("wb") as out:
        subprocess.run(["git", "archive", "refs/tags/v1.1.0"], cwd=repo, stdout=out, check=True)
    with tarfile.open(archive) as tar:
        tar.extractall(source, filter="data")
    target = base / "target"
    subprocess.run(["cargo", "build", "--locked", "--manifest-path", str(source / "Cargo.toml"),
                    "--target-dir", str(target)], check=True, timeout=600)
    old = target / "debug/salem"
    assert subprocess.check_output([old, "--version"], text=True).strip() == "salem 1.1.0"
    project = base / "project"
    project.mkdir()
    env = {k: v for k, v in os.environ.items() if not k.startswith("SALEM_")}
    env.update(HOME=str(base / "home"), SALEM_DAEMON_HOME=str(base / "runtime"))

    def call(binary, *args, data=None):
        with tempfile.TemporaryFile(mode="w+") as out, tempfile.TemporaryFile(mode="w+") as err:
            child_env = env | ({"SALEM_RUNTIME_MODE": "auto"} if binary == new else {})
            p = subprocess.run([binary, *args], cwd=project, env=child_env, text=True,
                               input=json.dumps(data) if data is not None else "",
                               stdout=out, stderr=err, timeout=30)
            out.seek(0)
            err.seek(0)
            assert p.returncode == 0, (args, err.read())
            return json.load(out)

    task = dict(id="A", phase="test", objective="Work", acceptance="Pass",
                steps=["one", "two"], importance=2, difficulty=1, requires=[])
    call(old, "plan", data=dict(revision=0, tasks=[task]))
    call(old, "next", data=dict(revision=1))
    try:
        call(new, "daemon", "start")
        call(new, "checkpoint", data=dict(revision=2, step=1, note="new embedded"))
        call(old, "checkpoint", data=dict(revision=3, step=2, note="old embedded"))
        assert call(old, "status")["revision"] == call(new, "status")["revision"] == 4
        shutil.rmtree(project / ".salem/cache", ignore_errors=True)
        assert call(old, "status")["revision"] == call(new, "status")["revision"] == 4
    finally:
        call(new, "daemon", "stop")
print("Previous release retains compatible embedded access")
