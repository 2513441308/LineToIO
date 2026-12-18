"""Bounded context packs from a project-local, transactional event journal."""
import argparse
import hashlib
import json
import sqlite3
import sys
from datetime import datetime, timezone
from pathlib import Path

import adaptation_state
import learning_state

POLICY = Path(__file__).resolve().parents[1] / "assets" / "memory" / "policy.json"
KINDS = {"task", "rule", "decision", "fact", "lesson", "assumption"}
REQUIRED = ("rule", "decision")
STATUSES = {"active", "review", "rejected", "archived"}
LEARNING_PREFIX = "learning."
VERSION_INDEX = """
CREATE INDEX IF NOT EXISTS optional_version
ON events(scope, kind, json_extract(body, '$.version'), seq DESC)
WHERE status='active' AND kind IN ('fact','lesson') AND json_type(body, '$.user') IS NULL
"""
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


def head_revision(db, scope, kind, name):
    row = db.execute("SELECT seq FROM heads WHERE scope=? AND kind=? AND name=?",
                     (scope, kind, name)).fetchone()
    return row[0] if row else 0


def save(db, record, policy, expected, *, learning_action=None, claim=None, actor=None):
    require("user" not in record, "personal data belongs in the private preference store")
    validate(record, policy)
    key = (record["scope"], record["kind"], record["name"])
    old = head_revision(db, *key)
    owner = None
    if record["kind"] == "task" and db.execute(
            "SELECT 1 FROM sqlite_master WHERE type='table' AND name='sync_claims'").fetchone():
        owner = db.execute("SELECT id,actor FROM sync_claims WHERE task=? AND released IS NULL",
                           (record["name"],)).fetchone()
    if owner or claim is not None or actor is not None:
        require(owner and owner == (claim, actor), "task claim changed: check owner and claim ID")
    if record["kind"] == "lesson" and record["name"].startswith(LEARNING_PREFIX):
        require((learning_action == "approve" and record["status"] == "active")
                or (learning_action == "archive" and old and record["status"] == "archived"),
                "reserved learning lesson: publish with learning.py approve or use memory.py archive")
    require(expected == old, "conflict: reload current record")
    if old and learning_action != "approve":
        previous = event(db, expected)
        if previous == record:
            return expected
    if not old:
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


def event(db, seq, *, audit=False):
    row = db.execute("SELECT body,checksum FROM events WHERE seq=?", (seq,)).fetchone()
    require(row is not None, "missing event")
    record = json.loads(row[0])
    require(digest(record) == row[1], "event checksum mismatch")
    require(audit or "user" not in record, "legacy personal record quarantined")
    return record


def current(db, task):
    row = db.execute("SELECT seq,status FROM heads WHERE scope='*' AND kind='task' AND name=?", (task,)).fetchone()
    require(row and row[1] == "active", "task missing or archived")
    return event(db, row[0])


def required_records(db, state, scopes, *, oldest_first=False):
    order = "ASC" if oldest_first else "DESC"
    for scope in scopes:
        for kind in REQUIRED:
            rows = db.execute(f"""
                SELECT seq FROM heads JOIN events USING(seq)
                WHERE heads.scope=? AND heads.kind=? AND heads.status IN ('active','review')
                AND json_type(body, '$.user') IS NULL ORDER BY seq {order}
            """, (scope, kind))
            for seq, in rows:
                record = event(db, seq)
                require(record["status"] == "active", "resolve pending rule or decision in " + scope)
                require(record["version"] in ("*", state["version"]), "review version: " + record["name"])
                yield record


def reviewed_lessons_filter(db, project_root=None):
    if adaptation_state.status(db)["paused"]:
        return "e.kind != 'lesson'"
    ordinary = f"e.kind != 'lesson' OR e.name NOT GLOB '{LEARNING_PREFIX}*'"
    version = learning_state.read_format(db)
    if not version:
        return f"({ordinary})"
    lifecycle = ""
    publication = "l.lesson_seq=e.seq"
    if learning_state.available(db):
        learning_state.bind_dependency_check(db, project_root)
        publication = """COALESCE((
            SELECT c.lesson_seq FROM learning_changes AS c WHERE c.event_id=l.event_id
            ORDER BY c.revision DESC LIMIT 1
        ), l.lesson_seq)=e.seq"""
        lifecycle = """AND COALESCE((
            SELECT c.state='active' AND learning_dependencies_current(c.dependencies)
            FROM learning_changes AS c WHERE c.event_id=l.event_id
            ORDER BY c.revision DESC LIMIT 1
        ), 1)
        AND NOT EXISTS (
            SELECT 1 FROM learning_changes AS b
            WHERE b.fingerprint=learning_content_fingerprint(e.body) AND b.event_id<>l.event_id
            AND b.state IN ('review','revoked','replaced') AND b.revision > COALESCE((
                SELECT c.revision FROM learning_changes AS c
                WHERE c.event_id=l.event_id AND c.lesson_seq=e.seq
                ORDER BY c.revision DESC LIMIT 1
            ), 0)
        )"""
    return f"""({ordinary} OR EXISTS (
        SELECT 1 FROM {learning_state.catalog(version)} AS l
        WHERE l.event_id=substr(e.name,{len(LEARNING_PREFIX) + 1})
        AND {publication} AND l.review IS NOT NULL
        {lifecycle}
    ))"""


def applicable_ids(db, scope, kind, version, limit, reviewed_filter, *, oldest_first=False):
    order = "ASC" if oldest_first else "DESC"
    return db.execute(f"""
        SELECT seq FROM heads AS h JOIN events AS e USING(seq)
        WHERE h.scope=? AND h.kind=? AND h.status='active'
        AND json_type(e.body, '$.user') IS NULL AND json_extract(e.body, '$.version') IN ('*',?)
        AND {reviewed_filter}
        ORDER BY seq {order} LIMIT ?
    """, (scope, kind, version, limit))


def indexed_ids(db, scope, kind, version, limit, reviewed_filter):
    ids = []
    for match in dict.fromkeys(("*", version)):
        rows = db.execute(f"""
            SELECT e.seq FROM events AS e INDEXED BY optional_version
            CROSS JOIN heads AS h ON h.seq=e.seq
            WHERE e.scope=? AND e.kind=? AND e.status='active'
            AND e.kind IN ('fact','lesson') AND json_type(e.body, '$.user') IS NULL
            AND json_extract(e.body, '$.version')=?
            AND {reviewed_filter}
            ORDER BY e.seq DESC LIMIT ?
        """, (scope, kind, match, limit))
        ids.extend(seq for seq, in rows)
    return sorted(ids, reverse=True)[:limit]


def optional_ids(db, scopes, version, limit, project_root=None, *, without_lessons=False):
    # Give each relevant module a turn before filling the pack with global samples.
    indexed = db.execute("SELECT 1 FROM sqlite_master WHERE name='optional_version' AND type='index'").fetchone()
    reviewed_filter = "e.kind != 'lesson'" if without_lessons else reviewed_lessons_filter(db, project_root)
    groups = []
    for scope in scopes:
        ids = []
        for kind in ("fact", "lesson"):
            if indexed:
                ids.extend(indexed_ids(db, scope, kind, version, limit, reviewed_filter))
            else:
                ids.extend(seq for seq, in applicable_ids(db, scope, kind, version, limit, reviewed_filter))
        groups.append(iter(sorted(ids, reverse=True)[:limit]))
    for _ in range(limit):
        for group in groups:
            seq = next(group, None)
            if seq is not None:
                yield seq


def build(db, task, policy, project_root=None, *, without_lessons=False):
    state = current(db, task)
    cap = policy["budget_bytes"] - policy["reserve_bytes"]
    validate(state, policy)
    pack = {"core": policy["core"], "task": state, "required": [], "optional": []}
    modules = sorted(set(state["modules"]))
    size = len(encode(pack).encode())
    require(size <= cap, "task exceeds budget: use export and ledger.py")
    for record in required_records(db, state, ["*", *modules]):
        size += len(encode(record).encode()) + bool(pack["required"])
        require(size <= cap, "mandatory context exceeds budget: use export and ledger.py")
        pack["required"].append(record)
    if size == cap:
        return pack
    for seq in optional_ids(db, [*modules, "*"], state["version"], policy["recent"], project_root,
                            without_lessons=without_lessons):
        record = event(db, seq)
        cost = len(encode(record).encode()) + bool(pack["optional"])
        if size + cost <= cap:
            pack["optional"].append(record)
            size += cost
        if len(pack["optional"]) >= policy["recent"]:
            break
    return pack


def export_context(db, task, policy, target, project_root=None):
    state = current(db, task)
    scopes = ["*", *sorted(set(state["modules"]))]
    lines = [encode({"core": policy["core"]}), encode(state)]
    reviewed_filter = reviewed_lessons_filter(db, project_root)
    for scope in scopes:
        lines.extend(encode(record) for record in required_records(db, state, [scope], oldest_first=True))
        for kind in ("fact", "lesson"):
            rows = applicable_ids(db, scope, kind, state["version"], -1, reviewed_filter, oldest_first=True)
            lines.extend(encode(event(db, seq)) for seq, in rows)
    with target.open("x", encoding="utf8", newline="\n") as stream:
        stream.write("\n".join(lines) + "\n")
    return {"records": len(lines), "digest": digest(lines)}


def checkpoint(db, task, policy, project_root=None):
    pack = build(db, task, policy, project_root)
    db.execute("INSERT OR REPLACE INTO checkpoints VALUES(?,?,?,?)",
               (task, revision(db), digest(pack), encode(pack)))
    return pack


def recover(db, task, policy, project_root=None):
    row = db.execute("SELECT digest,body FROM checkpoints WHERE task=?", (task,)).fetchone()
    require(row and digest(json.loads(row[1])) == row[0], "missing or damaged checkpoint")
    pack = build(db, task, policy, project_root)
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
    quarantined = 0
    for seq, scope, kind, name, status in db.execute("SELECT seq,scope,kind,name,status FROM events"):
        record = event(db, seq, audit=True)
        quarantined += "user" in record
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
        WHERE status='active' AND kind IN ('rule','decision','lesson','fact') AND json_type(body, '$.user') IS NULL
        GROUP BY scope,kind,json_extract(body,'$.summary') HAVING count(*)>1 LIMIT 20
    """).fetchall()
    review = db.execute("""
        SELECT h.scope,h.kind,count(*) FROM heads AS h JOIN events AS e USING(seq)
        WHERE h.status='active' AND json_type(e.body, '$.user') IS NULL
        GROUP BY h.scope,h.kind HAVING count(*)>? LIMIT 20
    """, (policy["review_after"],)).fetchall()
    result = {"events": revision(db), "heads": total, "merge_candidates": duplicates, "large_groups": review}
    if quarantined:
        result["quarantined_events"] = quarantined
    return result

def run(db, args, policy):
    command = args.command
    project_root = args.directory.absolute().parent.resolve()
    if command not in {"health", "rebuild", "get"}:
        require(db.execute("SELECT dirty FROM integrity_flag").fetchone() == (0,),
                "head index changed: rebuild")
    if command == "optimize":
        db.execute(VERSION_INDEX)
        return {"optional_version_index": True}
    if command == "export":
        return export_context(db, args.task, policy, args.output, project_root)
    if command == "put":
        return {"seq": save(db, load(args.file), policy, args.expected, claim=args.claim, actor=args.actor)}
    if command == "archive":
        record = event(db, args.seq)
        record["status"] = "archived"
        return {"seq": save(db, record, policy, args.seq, learning_action="archive",
                            claim=args.claim, actor=args.actor)}
    if command == "get":
        return event(db, args.seq)
    if command == "search":
        require(1 <= args.limit <= 100, "limit must be 1..100")
        if args.period:
            rows = db.execute("""
                SELECT seq FROM events WHERE period=? AND scope=? AND kind=? AND seq<?
                AND json_type(body, '$.user') IS NULL
                ORDER BY seq DESC LIMIT ?
            """, (args.period, args.scope, args.kind, args.before, args.limit))
        else:
            reviewed_filter = (reviewed_lessons_filter(db, project_root)
                               if args.kind == "lesson" and args.status == "active" else "1")
            rows = db.execute(f"""
                SELECT seq FROM heads AS h JOIN events AS e USING(seq)
                WHERE h.scope=? AND h.kind=? AND h.status=? AND seq<?
                AND json_type(e.body, '$.user') IS NULL
                AND {reviewed_filter}
                ORDER BY seq DESC LIMIT ?
            """, (args.scope, args.kind, args.status, args.before, args.limit))
        return [{"seq": seq, "record": event(db, seq)} for seq, in rows]
    if command == "rebuild":
        rebuild(db)
        db.execute("UPDATE integrity_flag SET dirty=0")
        return health(db, policy)
    if command == "health":
        return health(db, policy)
    if command == "build":
        return build(db, args.task, policy, project_root, without_lessons=args.without_lessons)
    operation = {"checkpoint": checkpoint, "recover": recover}[command]
    return operation(db, args.task, policy, project_root)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    commands = parser.add_subparsers(dest="command", required=True)
    for name in ("init", "health", "rebuild", "optimize"):
        commands.add_parser(name)
    builder = commands.add_parser("build")
    builder.add_argument("task")
    builder.add_argument("--without-lessons", action="store_true")
    for name in ("checkpoint", "recover"):
        commands.add_parser(name).add_argument("task")
    commands.add_parser("get").add_argument("seq", type=int)
    archive = commands.add_parser("archive")
    archive.add_argument("seq", type=int)
    export = commands.add_parser("export")
    export.add_argument("task")
    export.add_argument("output", type=Path)
    put = commands.add_parser("put")
    put.add_argument("file", type=Path)
    put.add_argument("--expected", type=int, default=0)
    for command in (put, archive):
        command.add_argument("--claim", type=int)
        command.add_argument("--actor")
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
                    db.execute(VERSION_INDEX)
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
