"""Opt-in native registration test for disposable hosted CI runners only."""
import json
import csv
import io
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import shutil
import xml.etree.ElementTree as ET

if os.environ.get("SALEM_TEST_NATIVE_SERVICES") != "1":
    print("Native service test requires an explicitly disposable CI runner")
    sys.exit(0)

if sys.platform == "darwin":
    uid = subprocess.check_output(["id", "-u"], text=True).strip()
    available = subprocess.run(["launchctl", "print", f"gui/{uid}"],
                               stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    if available.returncode:
        raise SystemExit("No launchd GUI user domain available on this runner")
elif os.name != "nt":
    raise SystemExit("Native registration test supports macOS and Windows")

binary = (Path(__file__).resolve().parents[1] / "target/debug" /
          ("salem.exe" if os.name == "nt" else "salem")).resolve()
with tempfile.TemporaryDirectory() as tmp:
    base = Path(tmp).resolve()
    project = base / "project"
    project.mkdir()
    home = base / "home"
    home.mkdir()
    env = {k: v for k, v in os.environ.items() if not k.startswith("SALEM_")}
    env.update(HOME=str(home), SALEM_DAEMON_HOME=str(base / "runtime"))

    def run(*args, ok=True):
        with tempfile.TemporaryFile(mode="w+") as out, tempfile.TemporaryFile(mode="w+") as err:
            p = subprocess.run([binary, *args], cwd=project, env=env, stdin=subprocess.DEVNULL,
                               stdout=out, stderr=err, text=True, timeout=60)
            out.seek(0)
            err.seek(0)
            assert (p.returncode == 0) == ok, (args, p.returncode, out.read(), err.read())
            return out.read()

    def windows_tasks():
        raw = subprocess.check_output(["schtasks", "/Query", "/FO", "CSV", "/NH"])
        encoding = "utf-16" if raw.startswith(b"\xff\xfe") else (
            "utf-16-le" if b"\x00" in raw else "mbcs")
        rows = csv.reader(io.StringIO(raw.decode(encoding)))
        return {row[0] for row in rows if row and row[0].startswith("\\SalemDaemon-")}

    try:
        previous_tasks = windows_tasks() if os.name == "nt" else set()
        run("daemon", "enable")
        if os.name == "nt":
            task, = windows_tasks() - previous_tasks
            raw = subprocess.check_output(["schtasks", "/Query", "/TN", task, "/XML"])
            encoding = "utf-16" if raw.startswith(b"\xff\xfe") else (
                "utf-16-le" if raw[1:2] == b"\x00" else "utf-8-sig")
            xml = ET.fromstring(raw.decode(encoding))
            ns = {"t": "http://schemas.microsoft.com/windows/2004/02/mit/task"}
            assert xml.find(".//t:LogonTrigger/t:UserId", ns) is not None
            assert xml.find(".//t:Exec/t:Arguments", ns).text == "daemon foreground"
            # Task Scheduler can omit the default RunLevel from exported XML.
            level = xml.find(".//t:Principal/t:RunLevel", ns)
            assert level is None or level.text == "LeastPrivilege"
            effective = subprocess.check_output(
                ["pwsh", "-NoProfile", "-Command",
                 "(Get-ScheduledTask -TaskName $env:SALEM_TEST_TASK).Principal.RunLevel.ToString()"],
                env=env | {"SALEM_TEST_TASK": task.lstrip("\\")}, text=True)
            assert effective.strip() == "Limited", effective
        run("check-daemon-services", str(binary), ok=False)
        other = base / binary.name
        shutil.copy2(binary, other)
        rejected = subprocess.run([other, "daemon", "uninstall"], cwd=project, env=env,
                                  stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=60)
        assert rejected.returncode != 0, "Another installation removed the registration"
        run("check-daemon-services", str(binary), ok=False)
        run("daemon", "enable")
        run("daemon", "stop")
        run("daemon", "uninstall")
        run("check-daemon-services", str(binary))
        run("daemon", "disable")
    finally:
        run("daemon", "stop")
        run("daemon", "disable")
print("Native per-user registration and removal passed")
