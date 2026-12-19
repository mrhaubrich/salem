"""Run against the compiled binary, never against a simulated implementation."""
import json, pathlib, subprocess, tempfile, shutil
exe = pathlib.Path(__file__).resolve().parents[1]/"target/debug/salem"
def call(op,ok=True,**args):
    p=subprocess.run([exe,op],input=json.dumps(args),capture_output=True,text=True,cwd=root)
    assert (p.returncode==0)==ok, (op,p.stdout,p.stderr)
    if ok: return json.loads(p.stdout)
def task(id,requires=(),importance=3):
    return dict(id=id,phase=id[0],requires=requires,importance=importance,difficulty=2,
                objective="Implement "+id,steps=["write","review"],acceptance="Check "+id)
with tempfile.TemporaryDirectory() as tmp:
    root=pathlib.Path(tmp)/"first"
    root.mkdir()
    assert call("status")["revision"]==0 and not list(root.iterdir())
    call("plan",False,revision=0,tasks=[task("A",["A"])])
    assert not list(root.iterdir())
    call("plan",revision=0,tasks=[task("A"),task("B",["C"]),task("C",importance=5)])
    assert call("next",revision=1)["active"]["id"]=="C"
    call("checkpoint",False,revision=1,step=1,note="stale")
    call("checkpoint",revision=2,step=1,note="written")
    clone=pathlib.Path(tmp)/"second"
    shutil.copytree(root,clone)
    root=clone
    assert call("next",revision=3)["active"]["note"]=="written"
    call("complete",False,revision=3,evidence="premature")
    call("checkpoint",revision=3,step=2,note="reviewed")
    assert call("complete",revision=4,evidence="review log")["reported"]==1
    assert call("next",revision=5)["active"]["id"]=="A"
    call("block",revision=6,note="needs clarification")
    assert call("status")["ready"]==[]
    first=next((root/".salem/events").glob("00000001.json"))
    first.write_text("{}")
    call("status",False)
print("acceptance passed")
with tempfile.TemporaryDirectory() as tmp:
    root=pathlib.Path(tmp)
    call("plan",revision=0,tasks=[task("A"),task("B",["A"])])
    call("next",revision=1)
    call("checkpoint",revision=2,step=1,note="first")
    call("checkpoint",revision=3,step=2,note="second")
    assert call("complete",revision=4,evidence="run")["ready"]==[]
    assert call("verify",revision=5,id="A",evidence="reviewed")["ready"]==["B"]
    req={"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"status","arguments":{}}}
    result=subprocess.check_output([exe,"mcp"],cwd=root,text=True,input=json.dumps(req)+"\n")
    assert json.loads(json.loads(result)["result"]["content"][0]["text"])["revision"]==6
print("verification and MCP smoke tests passed")
