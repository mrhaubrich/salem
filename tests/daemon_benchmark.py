"""Paired local workloads in disposable projects. No network or model calls."""
from concurrent.futures import ThreadPoolExecutor
import json
import math
import threading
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
    project = root / "project"
    project.mkdir()
    home = root / "home"
    home.mkdir()
    env = {k: v for k, v in os.environ.items() if not k.startswith("SALEM_")}
    env.update(SALEM_DAEMON_HOME=str(root / "runtime"),
               HOME=str(home), USERPROFILE=str(home),
               LOCALAPPDATA=str(home / "Local"), APPDATA=str(home / "Roaming"))

    def call(*args, mode="embedded", data=None):
        with tempfile.TemporaryFile(mode="w+") as out, tempfile.TemporaryFile(mode="w+") as err:
            p = subprocess.run([binary, *args], cwd=project, env=dict(env, SALEM_RUNTIME_MODE=mode),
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
        if os.name == "nt" or not Path("/proc/self/status").exists():
            try:
                return call("daemon", "status")["resources"]
            except (RuntimeError, KeyError, OSError):
                return None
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
    stop_monitor = threading.Event()
    peak = []

    def monitor():
        while not stop_monitor.is_set():
            sample = counters()
            if sample is not None:
                rss = sample.get("resident_kib")
                if rss is not None:
                    if not peak:
                        peak.append(rss)
                    else:
                        peak[0] = max(peak[0], rss)
            stop_monitor.wait(0.1)

    watcher = threading.Thread(target=monitor, daemon=True)
    watcher.start()
    try:
        for mode in ("embedded", "daemon"):
            cold, warm, concurrent, latency = [], [], [], []
            for _ in range(3):
                # Only disposable cache files, with no outstanding requests.
                for snapshot in (project / ".salem/cache").glob("*.sqlite3"):
                    snapshot.unlink()
                start = time.perf_counter()
                call("status", mode=mode)
                cold.append(time.perf_counter() - start)
                start = time.perf_counter()
                for _ in range(20):
                    request_start = time.perf_counter()
                    call("status", mode=mode)
                    latency.append(time.perf_counter() - request_start)
                warm.append(time.perf_counter() - start)
                start = time.perf_counter()
                with ThreadPoolExecutor(max_workers=4) as pool:
                    list(pool.map(lambda _: call("status", mode=mode), range(20)))
                concurrent.append(time.perf_counter() - start)
            samples[mode] = dict(cold_seconds=cold, warm_20_seconds=warm,
                                 concurrent_20_seconds=concurrent,
                                 warm_median_seconds=statistics.median(warm),
                                 client_p95_seconds=sorted(latency)[math.ceil(len(latency)*0.95)-1],
                                 concurrent_requests_per_second=[20 / t for t in concurrent])
        idle_before = counters()
        time.sleep(1)
        idle_after = counters()
        after = counters()
        maintenance = call("daemon", "status").get("maintenance")
        stop_monitor.set()
        watcher.join()
        start = time.perf_counter()
        call("daemon", "stop")
        shutdown = time.perf_counter() - start
        print(json.dumps(dict(build="debug", tasks=50, startup_seconds=startup,
                              shutdown_seconds=shutdown, samples=samples,
                              daemon_before=before, daemon_after=after,
                              idle_before=idle_before, idle_after=idle_after,
                              peak_resident_kib=max(peak) if peak else None,
                              maintenance=maintenance, cache_hit_rate=None), indent=2))
        # Initial limits approved for this paired workload.
        assert peak and max(peak) <= 64 * 1024, ("peak RSS KiB", peak)
        assert startup <= 2 and shutdown <= 2, ("startup/shutdown seconds", startup, shutdown)
        assert samples["daemon"]["client_p95_seconds"] <= 0.100, samples["daemon"]
    finally:
        stop_monitor.set()
        watcher.join()
        call("daemon", "stop")
