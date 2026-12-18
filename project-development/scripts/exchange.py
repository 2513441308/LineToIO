"""Exchange explicitly selected project records through an offline review queue."""
import argparse
import json
import re
import sqlite3
import sys
from contextlib import closing
from pathlib import Path

import memory
import adaptation_state
from execution_check import read_json
from memory import digest, encode, require

SCHEMA = (
    "CREATE TABLE sync_identity(project TEXT, device TEXT, version INTEGER)",
    """CREATE TABLE sync_outbox (
        number INTEGER PRIMARY KEY, seq INTEGER UNIQUE REFERENCES events(seq),
        actor TEXT, reason TEXT, created TEXT DEFAULT CURRENT_TIMESTAMP)""",
    """CREATE TABLE sync_inbox (
        id INTEGER PRIMARY KEY, device TEXT, number INTEGER, payload TEXT,
        received TEXT DEFAULT CURRENT_TIMESTAMP, UNIQUE(device,number))""",
    """CREATE TABLE sync_reviews (
        id INTEGER PRIMARY KEY REFERENCES sync_inbox(id), action TEXT, local_seq INTEGER,
        result_seq INTEGER, actor TEXT, reason TEXT, created TEXT DEFAULT CURRENT_TIMESTAMP)""",
    """CREATE TABLE sync_claims (
        id INTEGER PRIMARY KEY, task TEXT, seq INTEGER REFERENCES events(seq), actor TEXT,
        reason TEXT, created TEXT DEFAULT CURRENT_TIMESTAMP, released TEXT, outcome TEXT)""",
    "CREATE UNIQUE INDEX one_owner ON sync_claims(task) WHERE released IS NULL",
)
FIELDS = {"scope", "kind", "name", "source", "version", "summary", "status"}
TASK_FIELDS = {"confirmation", "phase", "next", "modules", "pending", "in_flight", "requirements"}


def identity(value):
    require(isinstance(value, str) and re.fullmatch("[A-Za-z0-9_.-]{1,80}", value), "invalid identity")
    return value


def binding(db):
    rows = db.execute("SELECT project,device,version FROM sync_identity").fetchall()
    require(len(rows) == 1 and rows[0][2] == 1, "unsupported exchange format")
    return identity(rows[0][0]), identity(rows[0][1])


def validate(record, policy):
    require(isinstance(record, dict), "invalid record")
    task = record.get("kind") == "task"
    require(record.keys() == (FIELDS | TASK_FIELDS if task else FIELDS), "private or extra fields")
    require(record["kind"] in {"task", "rule", "decision", "fact", "lesson"}, "unsupported record")
    memory.validate(record, policy)
    require(not record["name"].startswith(memory.LEARNING_PREFIX), "use independent learning review")
    if task:
        require(not record["in_flight"], "reconcile in-flight work before transfer")


def head(db, record):
    return memory.head_revision(db, record["scope"], record["kind"], record["name"])


def check_claim(db, record):
    if record["kind"] == "task":
        require(not db.execute("SELECT 1 FROM sync_claims WHERE task=? AND released IS NULL",
                               (record["name"],)).fetchone(), "task already claimed")


def public_event(db, seq, policy):
    record = memory.event(db, seq)
    validate(record, policy)
    if record["kind"] == "lesson":
        require(not adaptation_state.status(db)["paused"], "lessons paused: review before exchange")
    return record


def export_page(db, args, project, device, policy):
    require(args.after >= 0 and 1 <= args.limit <= 500, "invalid page")
    rows = db.execute("""SELECT number,seq,actor,reason,created FROM sync_outbox
                         WHERE number>? ORDER BY number LIMIT ?""", (args.after, args.limit))
    entries = []
    for number, seq, actor, reason, created in rows:
        record = public_event(db, seq, policy)
        entries.append(dict(number=number, actor=actor, reason=reason, created=created, record=record))
    page = dict(version=1, project=project, device=device, after=args.after, entries=entries)
    body = encode(dict(page, sha256=digest(page)))
    with args.file.open("x", encoding="utf8") as stream:
        stream.write(body)
    return {"cursor": args.after + len(entries), "count": len(entries), "sha256": digest(page)}


def receive(db, path, project, device, policy):
    page = read_json(path)
    checksum = page.pop("sha256", None)
    require(digest(page) == checksum, "page checksum mismatch")
    require(page.keys() == {"version", "project", "device", "after", "entries"}
            and type(page["version"]) is int and page["version"] == 1, "unsupported exchange format")
    sender = identity(page["device"])
    require(page["project"] == project and sender != device, "wrong project or own device")
    require(type(page["after"]) is int and page["after"] >= 0 and isinstance(page["entries"], list)
            and len(page["entries"]) <= 500, "invalid page")
    added = 0
    for number, item in enumerate(page["entries"], page["after"] + 1):
        require(isinstance(item, dict) and item.keys() == {"number", "actor", "reason", "created", "record"}
                and type(item["number"]) is int and item["number"] == number, "missing or invalid entry")
        identity(item["actor"])
        require(memory.text(item["created"]) and memory.text(item["reason"]), "missing provenance")
        validate(item["record"], policy)
        previous = db.execute("SELECT payload FROM sync_inbox WHERE device=? AND number=?",
                              (sender, number)).fetchone()
        if previous:
            require(previous[0] == encode(item), "device history diverged: investigate source")
        else:
            db.execute("INSERT INTO sync_inbox(device,number,payload) VALUES(?,?,?)",
                       (sender, number, encode(item)))
            added += 1
    return {"received": added, "duplicates": len(page["entries"]) - added}


def inspect_item(db, row):
    key, device, raw = row
    item = json.loads(raw)
    record = item["record"]
    local = head(db, record)
    current = memory.event(db, local) if local else None
    later = db.execute("""SELECT 1 FROM sync_inbox i JOIN sync_reviews r USING(id)
        WHERE i.device=? AND i.number>?
        AND json_extract(i.payload,'$.record.scope')=? AND json_extract(i.payload,'$.record.kind')=?
        AND json_extract(i.payload,'$.record.name')=? LIMIT 1""",
        (device, item["number"], record["scope"], record["kind"], record["name"])).fetchone()
    return dict(item, id=key, device=device, local_seq=local, local=current,
                conflict=bool(local and current != record), superseded=bool(later))


def resolve(db, args, policy):
    row = db.execute("SELECT id,device,payload FROM sync_inbox WHERE id=?", (args.id,)).fetchone()
    require(row, "unknown inbox entry")
    prior = db.execute("SELECT action,local_seq,result_seq,actor,reason FROM sync_reviews WHERE id=?",
                       (args.id,)).fetchone()
    if prior:
        require(prior == (args.choice, args.expected, prior[2], args.actor, args.reason),
                "already reviewed")
        return {"seq": prior[2], "decision": prior[0]}
    item = inspect_item(db, row)
    require(item["local_seq"] == args.expected, "local record changed: review again")
    seq = args.expected
    if args.choice == "accept":
        require(not item["superseded"], "newer decision already applied: keep local")
        record = item["record"]
        if record["kind"] == "lesson":
            require(not adaptation_state.status(db)["paused"], "lessons paused: review before exchange")
        validate(record, policy)
        check_claim(db, record)
        seq = memory.save(db, record, policy, args.expected)
    db.execute("""INSERT INTO sync_reviews(id,action,local_seq,result_seq,actor,reason)
                  VALUES(?,?,?,?,?,?)""", (args.id, args.choice, args.expected, seq, args.actor, args.reason))
    return {"seq": seq, "decision": args.choice}


def run(db, args, policy):
    require(db.execute("SELECT dirty FROM integrity_flag").fetchone() == (0,), "rebuild head index")
    action = args.action
    if action == "bind":
        if not db.execute("SELECT 1 FROM sqlite_master WHERE name='sync_identity'").fetchone():
            for statement in SCHEMA:
                db.execute(statement)
            db.execute("INSERT INTO sync_identity VALUES(?,?,1)", (identity(args.project_id), identity(args.device)))
        require(binding(db) == (args.project_id, args.device), "already bound")
        return {"project": args.project_id, "device": args.device}
    project, device = binding(db)
    if hasattr(args, "actor"):
        identity(args.actor)
        require(memory.text(args.reason) and len(args.reason) <= 512, "supply concise reason")
    if action == "share":
        record = public_event(db, args.seq, policy)
        require(head(db, record) == args.seq, "share only the current revision")
        check_claim(db, record)
        db.execute("INSERT OR IGNORE INTO sync_outbox(seq,actor,reason) VALUES(?,?,?)",
                   (args.seq, args.actor, args.reason))
        number, actor, reason = db.execute(
            "SELECT number,actor,reason FROM sync_outbox WHERE seq=?", (args.seq,)).fetchone()
        require((actor, reason) == (args.actor, args.reason), "already shared with different provenance")
        return {"number": number}
    if action == "export":
        return export_page(db, args, project, device, policy)
    if action == "import":
        return receive(db, args.file, project, device, policy)
    if action == "pending":
        rows = db.execute("""SELECT id,device,payload FROM sync_inbox LEFT JOIN sync_reviews USING(id)
                             WHERE action IS NULL AND id>? ORDER BY id LIMIT 50""", (args.after,))
        return [inspect_item(db, row) for row in rows]
    if action == "resolve":
        return resolve(db, args, policy)
    if action == "show":
        row = db.execute("SELECT id,device,payload FROM sync_inbox WHERE id=?", (args.id,)).fetchone()
        require(row, "unknown inbox entry")
        result = inspect_item(db, row)
        review = db.execute("SELECT action,local_seq,result_seq,actor,reason,created FROM sync_reviews WHERE id=?",
                            (args.id,)).fetchone()
        if review:
            result["review"] = dict(zip(("action","local_seq","result_seq","actor","reason","created"), review))
        return result
    if action == "claim":
        task = memory.current(db, args.task)
        require(head(db, task) == args.expected and not task["in_flight"], "stale or in-flight task")
        check_claim(db, task)
        cursor = db.execute("INSERT INTO sync_claims(task,seq,actor,reason) VALUES(?,?,?,?)",
                            (args.task, args.expected, args.actor, args.reason))
        return {"claim": cursor.lastrowid}
    if action == "release":
        changed = db.execute("""UPDATE sync_claims SET released=CURRENT_TIMESTAMP,outcome=?
            WHERE id=? AND actor=? AND released IS NULL""", (args.reason, args.id, args.actor))
        require(changed.rowcount == 1, "check active claim and owner")
        return {"released": args.id}
    tables = {"reviews": "sync_reviews", "claims": "sync_claims", "shares": "sync_outbox"}
    key = "number" if args.stream == "shares" else "id"
    rows = db.execute(f"SELECT * FROM {tables[args.stream]} WHERE {key}>? ORDER BY {key} LIMIT 50", (args.after,))
    return [dict(zip([c[0] for c in rows.description], row)) for row in rows]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("project", type=Path)
    sub = parser.add_subparsers(dest="action", required=True)
    bind = sub.add_parser("bind")
    bind.add_argument("project_id")
    bind.add_argument("device")
    share = sub.add_parser("share")
    share.add_argument("seq", type=int)
    export = sub.add_parser("export")
    export.add_argument("file", type=Path)
    export.add_argument("--limit", type=int, default=100)
    sub.add_parser("import").add_argument("file", type=Path)
    pending = sub.add_parser("pending")
    sub.add_parser("show").add_argument("id", type=int)
    review = sub.add_parser("resolve")
    review.add_argument("id", type=int)
    review.add_argument("choice", choices=("accept", "keep"))
    claim = sub.add_parser("claim")
    claim.add_argument("task")
    release = sub.add_parser("release")
    release.add_argument("id", type=int)
    history = sub.add_parser("history")
    history.add_argument("--stream", choices=("reviews", "claims", "shares"), default="reviews")
    for command in (share, review, claim, release):
        command.add_argument("--actor", required=True)
        command.add_argument("--reason", required=True)
    for command in (review, claim):
        command.add_argument("--expected", required=True, type=int)
    for command in (pending, history, export):
        command.add_argument("--after", type=int, default=0)
    args = parser.parse_args()
    try:
        root = args.project.resolve(strict=True)
        journal = (root / ".ai" / "memory.sqlite").resolve(strict=True)
        require(journal.is_relative_to(root), "database must stay in project")
        policy = memory.load(root / ".ai" / "policy.json")
        memory.check_policy(policy)
        read = args.action in ("pending", "history", "export", "show")
        mode = "ro" if read else "rw"
        with closing(sqlite3.connect(journal.as_uri() + "?mode=" + mode, uri=True)) as db, db:
            db.execute("PRAGMA foreign_keys=ON")
            db.execute("BEGIN" if read else "BEGIN IMMEDIATE")
            answer = run(db, args, policy)
        print(encode(answer))
    except (OSError, ValueError, TypeError, KeyError, sqlite3.Error, OverflowError) as error:
        parser.exit(1, f"exchange: {error}\n")


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf8")
    main()
