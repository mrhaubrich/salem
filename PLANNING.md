# Planning protocol
Discover repository, conventions, constraints and existing plans. Ask about material ambiguity. Define requirements with IDs and pass criteria, architecture decisions with rationale and alternatives, milestones, optional phase gates, artifacts and contracts. Link every requirement to producers and verification. Define independent tests and integration checks before scheduling.

Leaf example
```json
{"id":"T12","phase":"P2","parent":"T10","requires":["T11"],"requirements":["R3"],"objective":"Normalize dependency IDs","files":{"create":["src/ids.rs"],"modify":["src/lib.rs"]},"provides":["pub fn normalize(ids: &[String]) -> Vec<String>"],"constraints":["Preserve case and inputs","No new dependencies"],"steps":["Clone input","Sort lexically","Deduplicate adjacent equals"],"examples":[{"input":["b","a","b"],"output":["a","b"]}],"checks":["ids_unit"],"importance":4,"difficulty":2,"execution_difficulty":1,"effort":1,"risk":1,"urgency":1,"uncertainty":1,"confidence_pct":95,"budget":1800}
```
Define ids_unit in a trusted check registry, with empty, repeated and case-sensitive inputs. File operations support create, generate, read, move, rename, modify and delete with preconditions and expected outputs.

Decompose when independently verifiable outcomes, context size or reasoning burden justify it. Steps share a leaf's context. Stop decomposing when no gain occurs. Suggest review beyond four levels or twelve siblings. Retain parent constraints and integration checks. Record replacement edges and preserved steps when subdividing active work. Unknown planned artifacts require a producer and dependency path. Reject conflicting producers unless ordered. Revisions traverse reverse dependencies, preserve valid evidence, and mark affected leaves stale. Semantic review must identify unsupported assumptions independently of schema validation.
