"""Paired local workloads in disposable projects. No network or model calls."""
from concurrent.futures import ThreadPoolExecutor
import json
import os
from pathlib import Path
import statistics
import subprocess
import tempfile
import time

binary = Path(__file__).resolve().parents[1] / "target/debug" / (
    "salem.exe" if os.name == "nt" else "salem")

with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp).resolve()
    env = {k: v for k, v in os.environ.items() if not k.startswith("SALEM_")}
    env.update(SALEM_DAEMON_HOME=str(root / "runtime"),
               HOME=str(root / "home"), USERPROFILE=str(root / "home"))

    def call(*args, mode="embedded", data=None):
        with tempfile.TemporaryFile(mode="w+") as out, tempfile.TemporaryFile(mode="w+") as err:
            p = subprocess.run([binary, *args], cwd=root, env=dict(env, SALEM_RUNTIME_MODE=mode),
                               input=json.dumps(data) if data is not None else "",
                               stdout=out, stderr=err, text=True, timeout=60)
            out.seek(0)
            err.seek(0)
            if p.returncode:
                raise RuntimeError(err.read())
            return json.load(out)

    tasks = [dict(id=f"T{i}", phase="bench", objective=f"Task {i}", acceptance="Pass",
                  steps=["Implement"], importance=2, difficulty=1, requires=[])
             for i in range(50)]
    call("plan", data=dict(revision=0, tasks=tasks))
    start = time.perf_counter()
    state = call("daemon", "start")
    startup = time.perf_counter() - start
    samples = {}
    proc = Path("/proc") / str(state["pid"])

    def counters():
        try:
            fields = (proc / "stat").read_text().rsplit(")", 1)[1].split()
            io = dict(line.split(": ", 1) for line in (proc / "io").read_text().splitlines())
            rss = next(line.split()[1] for line in (proc / "status").read_text().splitlines()
                       if line.startswith("VmRSS:"))
            return dict(cpu_ticks=int(fields[11]) + int(fields[12]), resident_kib=int(rss),
                        read_bytes=int(io["read_bytes"]), write_bytes=int(io["write_bytes"]))
        except (OSError, KeyError, ValueError, StopIteration):
            return None

    before = counters()
    try:
        for mode in ("embedded", "daemon"):
            cold, warm, concurrent = [], [], []
            for _ in range(3):
                # Only disposable cache files, with no outstanding requests.
                for snapshot in (root / ".salem/cache").glob("*.sqlite3"):
                    snapshot.unlink()
                start = time.perf_counter()
                call("status", mode=mode)
                cold.append(time.perf_counter() - start)
                start = time.perf_counter()
                for _ in range(20):
                    call("status", mode=mode)
                warm.append(time.perf_counter() - start)
                start = time.perf_counter()
                with ThreadPoolExecutor(max_workers=4) as pool:
                    list(pool.map(lambda _: call("status", mode=mode), range(20)))
                concurrent.append(time.perf_counter() - start)
            samples[mode] = dict(cold_seconds=cold, warm_20_seconds=warm,
                                 concurrent_20_seconds=concurrent,
                                 warm_median_seconds=statistics.median(warm))
        idle_before = counters()
        time.sleep(1)
        idle_after = counters()
        after = counters()
        start = time.perf_counter()
        call("daemon", "stop")
        shutdown = time.perf_counter() - start
        print(json.dumps(dict(build="debug", tasks=50, startup_seconds=startup,
                              shutdown_seconds=shutdown, samples=samples,
                              daemon_before=before, daemon_after=after,
                              idle_before=idle_before, idle_after=idle_after,
                              cache_hit_rate=None), indent=2))
    finally:
        call("daemon", "stop")
