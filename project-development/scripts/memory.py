"""Bounded context packs from a project-local, transactional event journal."""
import argparse
import hashlib
import json
import sqlite3
import sys
from datetime import datetime, timezone
from pathlib import Path

POLICY = Path(__file__).resolve().parents[1] / "assets" / "memory" / "policy.json"
KINDS = {"task", "rule", "decision", "fact", "lesson", "assumption"}
REQUIRED = ("rule", "decision")
STATUSES = {"active", "review", "rejected", "archived"}
SCHEMA = """
CREATE TABLE events (
    seq INTEGER PRIMARY KEY, period TEXT NOT NULL, scope TEXT NOT NULL,
    kind TEXT NOT NULL, name TEXT NOT NULL, status TEXT NOT NULL,
    body TEXT NOT NULL, checksum TEXT NOT NULL
);
CREATE INDEX periods ON events(period,seq);
CREATE TABLE heads (
    scope TEXT, kind TEXT, name TEXT, status TEXT, seq INTEGER UNIQUE,
    PRIMARY KEY(scope,kind,name)
);
CREATE INDEX lookup ON heads(scope,status,kind,seq DESC);
CREATE TABLE integrity_flag (dirty INTEGER);
INSERT INTO integrity_flag VALUES(0);
CREATE TRIGGER changed AFTER UPDATE ON heads BEGIN UPDATE integrity_flag SET dirty=1; END;
CREATE TRIGGER removed AFTER DELETE ON heads BEGIN UPDATE integrity_flag SET dirty=1; END;
CREATE TRIGGER added AFTER INSERT ON heads BEGIN UPDATE integrity_flag SET dirty=1; END;
CREATE TABLE checkpoints (
    task TEXT PRIMARY KEY, seq INTEGER, digest TEXT, body TEXT
);
"""


def require(ok, reason):
    if not ok:
        raise ValueError(reason)


def encode(value):
    return json.dumps(value, ensure_ascii=False, sort_keys=True, separators=(",", ":"), allow_nan=False)


def digest(value):
    return hashlib.sha256(encode(value).encode()).hexdigest()


def load(path):
    value = json.loads(path.read_text(encoding="utf-8-sig"))
    require(isinstance(value, dict), "expected JSON object")
    return value


def text(value):
    return isinstance(value, str) and value.strip() == value and bool(value)


def check_policy(policy):
    for key in ("budget_bytes", "reserve_bytes", "record_bytes", "recent", "review_after"):
        require(type(policy[key]) is int and policy[key] > 0, key)
    require(policy["reserve_bytes"] < policy["budget_bytes"], "no working space")
    require(text(policy["core"]), "missing core rules")


def validate(record, policy):
    for field in ("scope", "kind", "name", "source", "status", "summary", "version"):
        require(text(record[field]), "missing " + field)
    require(record["kind"] in KINDS and record["status"] in STATUSES, "unknown kind/status")
    require(len(encode(record).encode()) <= policy["record_bytes"], "record too large: keep original as ledger.py source and store a reference")
    if record["kind"] == "task":
        require(record["scope"] == "*" and record["status"] in {"active", "archived"}, "task scope/status")
        for field in ("confirmation", "phase", "next"):
            require(text(record[field]), field)
        for field in ("modules", "pending", "in_flight"):
            values = record[field]
            require(isinstance(values, list) and all(map(text, values)), field)
        require(record["modules"] and "*" not in record["modules"], "list task modules")
        criteria = record["requirements"]
        require(isinstance(criteria, dict) and criteria and all(
            text(k) and text(v) for k, v in criteria.items()), "missing acceptance criteria")
        if record["status"] == "archived":
            require(not record["in_flight"] and not record["pending"], "unfinished task")


def revision(db):
    return db.execute("SELECT coalesce(max(seq),0) FROM events").fetchone()[0]


def save(db, record, policy, expected):
    validate(record, policy)
    key = (record["scope"], record["kind"], record["name"])
    old = db.execute("SELECT seq FROM heads WHERE scope=? AND kind=? AND name=?", key).fetchone()
    require(expected == (old[0] if old else 0), "conflict: reload current record")
    if old:
        previous = event(db, expected)
        if previous == record:
            return expected
    else:
        require(record["status"] != "archived", "unknown archive target")
    period = datetime.now(timezone.utc).strftime("%Y-%m")
    fields = (*key, record["status"])
    cursor = db.execute("INSERT INTO events(period,scope,kind,name,status,body,checksum) VALUES(?,?,?,?,?,?,?)",
                        (period, *fields, encode(record), digest(record)))
    seq = cursor.lastrowid
    db.execute("INSERT OR REPLACE INTO heads VALUES(?,?,?,?,?)", (*fields, seq))
    db.execute("UPDATE integrity_flag SET dirty=0")
    if record["kind"] == "task" and record["status"] == "archived":
        db.execute("DELETE FROM checkpoints WHERE task=?", (record["name"],))
    return seq


def event(db, seq):
    row = db.execute("SELECT body,checksum FROM events WHERE seq=?", (seq,)).fetchone()
    require(row is not None, "missing event")
    record = json.loads(row[0])
    require(digest(record) == row[1], "event checksum mismatch")
    return record


def current(db, task):
    row = db.execute("SELECT seq,status FROM heads WHERE scope='*' AND kind='task' AND name=?", (task,)).fetchone()
    require(row and row[1] == "active", "task missing or archived")
    return event(db, row[0])


def select_records(db, scope, kind, limit):
    return db.execute("""
        SELECT seq FROM heads WHERE scope=? AND status='active' AND kind=?
        ORDER BY seq DESC LIMIT ?
    """, (scope, kind, limit))


def build(db, task, policy):
    state = current(db, task)
    cap = policy["budget_bytes"] - policy["reserve_bytes"]
    validate(state, policy)
    pack = {"core": policy["core"], "task": state, "required": [], "optional": []}
    scopes = sorted(set(["*", *state["modules"]]))
    size = len(encode(pack).encode())
    require(size <= cap, "task exceeds budget: use export and ledger.py")
    for scope in scopes:
        for kind in REQUIRED:
            unresolved = db.execute("""
                SELECT name FROM heads WHERE scope=? AND status='review' AND kind=? LIMIT 1
            """, (scope, kind)).fetchone()
            require(not unresolved, "resolve pending rule or decision in " + scope)
            for seq, in select_records(db, scope, kind, -1):
                record = event(db, seq)
                require(record["version"] in ("*", state["version"]), "review version: " + record["name"])
                size += len(encode(record).encode()) + bool(pack["required"])
                require(size <= cap, "mandatory context exceeds budget: use export and ledger.py")
                pack["required"].append(record)
    for kind in ("fact", "lesson"):
        for scope in scopes:
            for seq, in select_records(db, scope, kind, policy["recent"]):
                record = event(db, seq)
                if record["version"] not in ("*", state["version"]):
                    continue
                cost = len(encode(record).encode()) + bool(pack["optional"])
                if size + cost <= cap:
                    pack["optional"].append(record)
                    size += cost
                if len(pack["optional"]) >= policy["recent"]:
                    return pack
    return pack


def export_context(db, task, policy, target):
    state = current(db, task)
    lines = [encode({"core": policy["core"]}), encode(state)]
    for scope in sorted(set(["*", *state["modules"]])):
        for kind in (*REQUIRED, "fact", "lesson"):
            rows = db.execute("""
                SELECT seq FROM heads WHERE scope=? AND kind=? AND status IN ('active','review')
                ORDER BY seq
            """, (scope, kind))
            for seq, in rows:
                record = event(db, seq)
                if kind in REQUIRED:
                    require(record["status"] == "active" and record["version"] in ("*", state["version"]),
                            "review rule or decision: " + record["name"])
                elif record["status"] != "active" or record["version"] not in ("*", state["version"]):
                    continue
                lines.append(encode(record))
    with target.open("x", encoding="utf8", newline="\n") as stream:
        stream.write("\n".join(lines) + "\n")
    return {"records": len(lines), "digest": digest(lines)}


def checkpoint(db, task, policy):
    pack = build(db, task, policy)
    db.execute("INSERT OR REPLACE INTO checkpoints VALUES(?,?,?,?)",
               (task, revision(db), digest(pack), encode(pack)))
    return pack


def recover(db, task, policy):
    row = db.execute("SELECT digest,body FROM checkpoints WHERE task=?", (task,)).fetchone()
    require(row and digest(json.loads(row[1])) == row[0], "missing or damaged checkpoint")
    pack = build(db, task, policy)
    require(digest(pack) == row[0], "stale checkpoint: compare current pack with original sources")
    return pack


def rebuild(db):
    db.execute("DELETE FROM heads")
    db.execute("""
        INSERT INTO heads SELECT scope,kind,name,status,seq FROM events
        WHERE seq IN (SELECT max(seq) FROM events GROUP BY scope,kind,name)
    """)


def health(db, policy):
    require(db.execute("PRAGMA integrity_check").fetchone()[0] == "ok", "database integrity")
    for seq, scope, kind, name, status in db.execute("SELECT seq,scope,kind,name,status FROM events"):
        record = event(db, seq)
        require((scope,kind,name,status) == tuple(record[k] for k in ("scope","kind","name","status")),
                "event metadata differs")
    mismatch = db.execute("""
        WITH latest AS (SELECT scope,kind,name,max(seq) AS seq FROM events GROUP BY scope,kind,name)
        SELECT count(*) FROM latest JOIN events USING(seq)
        LEFT JOIN heads h ON latest.seq=h.seq AND latest.scope=h.scope AND latest.name=h.name
          AND latest.kind=h.kind AND events.status=h.status WHERE h.seq IS NULL
    """).fetchone()[0]
    total = db.execute("SELECT count(*) FROM heads").fetchone()[0]
    distinct = db.execute("SELECT count(*) FROM (SELECT 1 FROM events GROUP BY scope,kind,name)").fetchone()[0]
    require(not mismatch and total == distinct, "head index mismatch: rebuild")
    duplicates = db.execute("""
        SELECT scope,kind,count(*),min(seq),max(seq) FROM heads JOIN events USING(seq,scope,kind,name,status)
        WHERE status='active' AND kind IN ('rule','decision','lesson','fact')
        GROUP BY scope,kind,json_extract(body,'$.summary') HAVING count(*)>1 LIMIT 20
    """).fetchall()
    review = db.execute("""
        SELECT scope,kind,count(*) FROM heads WHERE status='active'
        GROUP BY scope,kind HAVING count(*)>? LIMIT 20
    """, (policy["review_after"],)).fetchall()
    return {"events": revision(db), "heads": total, "merge_candidates": duplicates, "large_groups": review}

def run(db, args, policy):
    command = args.command
    if command not in {"health", "rebuild", "get"}:
        require(db.execute("SELECT dirty FROM integrity_flag").fetchone() == (0,),
                "head index changed: rebuild")
    if command == "export":
        return export_context(db, args.task, policy, args.output)
    if command == "put":
        return {"seq": save(db, load(args.file), policy, args.expected)}
    if command == "archive":
        record = event(db, args.seq)
        record["status"] = "archived"
        return {"seq": save(db, record, policy, args.seq)}
    if command == "get":
        return event(db, args.seq)
    if command == "search":
        require(1 <= args.limit <= 100, "limit must be 1..100")
        if args.period:
            rows = db.execute("""
                SELECT seq FROM events WHERE period=? AND scope=? AND kind=? AND seq<?
                ORDER BY seq DESC LIMIT ?
            """, (args.period, args.scope, args.kind, args.before, args.limit))
        else:
            rows = db.execute("""
                SELECT seq FROM heads WHERE scope=? AND kind=? AND status=? AND seq<?
                ORDER BY seq DESC LIMIT ?
            """, (args.scope, args.kind, args.status, args.before, args.limit))
        return [{"seq": seq, "record": event(db, seq)} for seq, in rows]
    if command == "rebuild":
        rebuild(db)
        db.execute("UPDATE integrity_flag SET dirty=0")
        return health(db, policy)
    if command == "health":
        return health(db, policy)
    operation = {"build": build, "checkpoint": checkpoint, "recover": recover}[command]
    return operation(db, args.task, policy)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    commands = parser.add_subparsers(dest="command", required=True)
    for name in ("init", "health", "rebuild"):
        commands.add_parser(name)
    for name in ("build", "checkpoint", "recover"):
        commands.add_parser(name).add_argument("task")
    for name in ("get", "archive"):
        commands.add_parser(name).add_argument("seq", type=int)
    export = commands.add_parser("export")
    export.add_argument("task")
    export.add_argument("output", type=Path)
    put = commands.add_parser("put")
    put.add_argument("file", type=Path)
    put.add_argument("--expected", type=int, default=0)
    search = commands.add_parser("search")
    search.add_argument("scope")
    search.add_argument("kind", choices=sorted(KINDS))
    search.add_argument("--status", choices=sorted(STATUSES), default="active")
    search.add_argument("--period")
    search.add_argument("--before", type=int, default=2**63-1)
    search.add_argument("--limit", type=int, default=10)
    args = parser.parse_args()
    folder = args.directory
    config = folder / "policy.json"
    journal = folder / "memory.sqlite"
    try:
        if args.command == "init":
            folder.mkdir(parents=True, exist_ok=True)
            require(not journal.exists(), "database already exists")
            if not config.exists():
                with config.open("xb") as stream:
                    stream.write(POLICY.read_bytes())
        policy = load(config)
        check_policy(policy)
        mode = "ro" if args.command in {"get", "search", "health", "build", "recover", "export"} else "rw"
        if args.command == "init":
            journal.touch(exist_ok=False)
        db = sqlite3.connect(journal.resolve().as_uri() + "?mode=" + mode, uri=True, timeout=10)
        try:
            with db:
                if args.command == "init":
                    db.executescript("BEGIN IMMEDIATE;\n" + SCHEMA)
                    result = {"initialized": True}
                else:
                    db.execute("BEGIN" if mode == "ro" else "BEGIN IMMEDIATE")
                    result = run(db, args, policy)
        finally:
            db.close()
        print(encode(result))
    except (OSError, ValueError, KeyError, TypeError, sqlite3.Error) as error:
        parser.exit(1, f"memory: {error}\n")


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    main()
