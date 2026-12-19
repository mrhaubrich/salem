CREATE TABLE task(id TEXT PRIMARY KEY, importance INTEGER NOT NULL, state TEXT NOT NULL);
CREATE TABLE dependency(task TEXT REFERENCES task(id), prerequisite TEXT REFERENCES task(id),
  PRIMARY KEY(task,prerequisite));
CREATE INDEX by_prerequisite ON dependency(prerequisite,task);
CREATE VIEW ready AS SELECT t.id,t.importance FROM task t
WHERE t.state='pending' AND NOT EXISTS (
  SELECT 1 FROM dependency d LEFT JOIN task p ON p.id=d.prerequisite
  WHERE d.task=t.id AND p.state IS NOT 'verified'
);
CREATE VIEW ranked AS
SELECT r.id,r.importance,
 (SELECT COUNT(*) FROM dependency d JOIN task b ON b.id=d.task
  WHERE d.prerequisite=r.id AND b.state='pending' AND NOT EXISTS (
    SELECT 1 FROM dependency other LEFT JOIN task p ON p.id=other.prerequisite
    WHERE other.task=d.task AND other.prerequisite<>r.id AND p.state IS NOT 'verified'
  )) AS unlocks
FROM ready r;
