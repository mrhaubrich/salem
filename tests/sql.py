import sqlite3, pathlib, json, graphlib, random
src=pathlib.Path(__file__).resolve().parents[1]
schema=(src/'src/schema.sql').read_text()
query=(src/'src/rank.sql').read_text()
def check(deps,state,priority):
    db=sqlite3.connect(':memory:')
    db.executescript(schema)
    db.executemany("insert into task values (?,?,?)",[(i,priority[i],state[i]) for i in deps])
    db.executemany("insert into dependency values (?,?)",[(i,p) for i in deps for p in deps[i]])
    pending={i:{p for p in deps[i] if state[p]!='verified'} for i in deps if state[i]=='pending'}
    expected=sorted([i for i in pending if not pending[i]],
            key=lambda i:(-priority[i],-sum(s=={i} for s in pending.values()),i))
    assert [r[0] for r in db.execute(query)]==expected
    db.close()
tasks=json.loads((src/'backlog.json').read_text())
graph={str(t['id']):list(map(str,t['requires'])) for t in tasks}
order=list(graphlib.TopologicalSorter(graph).static_order())
assert len(order)==len(tasks)==28
for n in range(len(order)+1):
    check(graph,{i:'verified' if i in order[:n] else 'pending' for i in graph},dict.fromkeys(graph,3))
rng=random.Random(42)
for _ in range(250):
    graph={str(i):[str(j) for j in range(i) if rng.random()<0.1] for i in range(40)}
    check(graph,{i:rng.choice(['reported','verified','running','pending','blocked']) for i in graph},
          {i:rng.randint(1,5) for i in graph})
print("279 SQLite cases passed")
