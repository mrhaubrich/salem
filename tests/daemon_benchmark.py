"""Local paired status workload. No AI or network calls."""
import json
import os
from pathlib import Path
import subprocess
import tempfile
import time

binary = Path(__file__).resolve().parents[1] / "target/debug" / ("salem.exe" if os.name == "nt" else "salem")
with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    env = dict(os.environ, SALEM_DAEMON_HOME=str(root / "runtime"))
    def call(*args, mode="embedded"):
        p = subprocess.run([binary, *args], cwd=root, env=dict(env, SALEM_RUNTIME_MODE=mode),
                           input="", text=True, capture_output=True, check=True)
        return json.loads(p.stdout)
    try:
        start = time.perf_counter()
        state = call("daemon", "start")
        startup = time.perf_counter() - start
        result = {"workload": "20 sequential empty project status commands including process startup",
                  "build": "debug", "startup_seconds": startup}
        for mode in ("embedded", "daemon"):
            start = time.perf_counter()
            for _ in range(20):
                call("status", mode=mode)
            result[mode + "_seconds"] = time.perf_counter() - start
        if Path("/proc").is_dir():
            proc = Path("/proc") / str(state["pid"])
            def ticks():
                fields = (proc / "stat").read_text().rsplit(")", 1)[1].split()
                return int(fields[11]) + int(fields[12])
            before = ticks()
            time.sleep(1)
            result["idle_cpu_seconds_over_1s"] = (ticks() - before) / os.sysconf("SC_CLK_TCK")
            result["memory"] = next(line.strip() for line in (proc / "status").read_text().splitlines()
                                    if line.startswith("VmRSS:"))
        start = time.perf_counter()
        call("daemon", "stop")
        result["shutdown_seconds"] = time.perf_counter() - start
        print(json.dumps(result, indent=2))
    finally:
        call("daemon", "stop")
