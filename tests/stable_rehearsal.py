"""Exercise cold recovery and delivery planning without conversation history."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

repo = Path(__file__).resolve().parents[1]
binary = Path(os.environ.get("SALEM_REHEARSAL_BINARY", repo / "target/debug" /
                             ("salem.exe" if os.name == "nt" else "salem"))).resolve()


def call(root, op, **request):
    result = subprocess.run([binary, op, "--json"], cwd=root, input=json.dumps(request),
                            text=True, capture_output=True, timeout=30)
    assert result.returncode == 0, (op, result.stderr)
    return json.loads(result.stdout)


def mcp(root, op, **args):
    request = dict(jsonrpc="2.0", id=1, method="tools/call",
                   params=dict(name=op, arguments=args))
    result = subprocess.run([binary, "mcp"], cwd=root, input=json.dumps(request) + "\n",
                            text=True, capture_output=True, timeout=30, check=True)
    reply = json.loads(result.stdout)["result"]
    assert not reply.get("isError"), reply
    return json.loads(reply["content"][0]["text"])


def task(key, requires):
    return dict(id=key, objective="Deliver " + key, phase="stable", importance=3,
                difficulty=2, steps=["Implement", "Validate"], files=[key + ".txt"],
                acceptance="The result is checked", requires=requires)


with tempfile.TemporaryDirectory() as tmp:
    base = Path(tmp)
    first, second, imported = (base / name for name in ("first", "second", "imported"))
    for path in (first, second, imported):
        path.mkdir()
    for key in "AB":
        (first / (key + ".txt")).write_text("initial", encoding="utf-8")
    release = dict(id="stable", objective="Stable delivery", milestones={"delivery": ["A", "B"]})
    call(first, "plan", revision=0, tasks=[task("A", []), task("B", ["A"])], releases=[release])
    intent = dict(scope=dict(kind="task", id="A"), owner="owner", objective="Keep layout",
                  rationale="Readable", authority="designer", strength="required",
                  property="columns", value="two", method="human")
    proposed = call(first, "intention", revision=1, action="propose", key="layout",
                    actor="owner", reason="Design", content=intent)["revision"]
    call(first, "intention", revision=proposed, action="approve", key="layout",
         actor="owner", reason="Approved", target=proposed, authorized=True)
    rev = call(first, "status")["revision"]
    call(first, "next", revision=rev, worker="fixture")
    call(first, "checkpoint", revision=rev + 1, step=1, note="Layout drafted", durable=True, worker="fixture")

    # Copy only source and the portable journal, excluding the rebuildable cache.
    for key in "AB":
        shutil.copy2(first / (key + ".txt"), second / (key + ".txt"))
    shutil.copytree(first / ".salem", second / ".salem",
                    ignore=shutil.ignore_patterns("cache", "*.lock"))
    recovery = call(second, "recovery")
    assert recovery["project_valid"] and recovery["tasks"]["A"]["task"]["point"]["step"][0] == 1
    assert call(second, "preflight", id="A")["fidelity"]["requirements"]["layout"]["revision"] == proposed
    assert call(second, "roadmap")["releases"][0]["status"] != "ready"
    for op, args in (("recovery", {}), ("roadmap", {}), ("intentions", dict(task="A"))):
        assert mcp(second, op, **args) == call(second, op, **args)

    # Export transfers contracts, not execution history or approved intent.
    exported = call(second, "export-plan")
    call(imported, "plan", **exported)
    assert call(imported, "status")["states"] == {"A": "pending", "B": "pending"}
    assert not call(imported, "intentions")["records"]["approved"]
    catalog = dict(availability="current", models=[
        dict(id="fixture-luna", tier=1, available=True, reasoning=["low"]),
        dict(id="fixture-terra", tier=4, available=True, reasoning=["high"])])
    advice = call(second, "advise", role="implementation", task=dict(difficulty=1), catalog=catalog)
    assert advice["model"] == "fixture-luna"
    assert mcp(second, "advise", role="implementation", task=dict(difficulty=1), catalog=catalog) == advice
    rev = call(second, "status")["revision"]
    call(second, "finish", revision=rev, id="A", worker="fixture",
         steps=[dict(step=2, note="Fixture validated")], evidence="Fixture execution")
    assert call(second, "roadmap")["releases"][0]["status"] != "ready"
print("Stable cold recovery, approved intent, portable contracts, routing and CLI/MCP parity passed")
