"""Extract an independent task population, page its sources and gate delivery."""
import argparse
import hashlib
import json
import re
import sqlite3
import sys
from collections import Counter
from graphlib import TopologicalSorter
from pathlib import Path

from execution_check import Gap, check_report, filled, read_json, require

STATES = ("NOT_STARTED", "PENDING_VERIFICATION", "IN_PROGRESS", "PARTIALLY_IMPLEMENTED", "IMPLEMENTED",
          "PARTIALLY_VERIFIED", "VERIFIED", "BLOCKED", "REOPENED")


def fingerprint(value):
    raw = json.dumps(value, ensure_ascii=False, sort_keys=True, allow_nan=False)
    return hashlib.sha256(raw.encode()).hexdigest()


def pages(raw, limit):
    """Keep complete UTF-8 characters, preferring the last whole line."""
    start = 0
    while start < len(raw):
        end = min(start + limit, len(raw))
        if end < len(raw):
            split = raw.rfind(b"\n", start, end)
            if split >= start:
                end = split + 1
            else:
                while raw[end] & 0xC0 == 0x80:
                    end -= 1
        yield raw[start:end].decode("utf8")
        start = end


def extract(path, heading, pattern, column, dependency):
    raw = path.read_bytes()
    rows = {}
    active = False
    found = False
    for number, line in enumerate(raw.decode("utf-8-sig").splitlines(), 1):
        if line.startswith("#"):
            active = line.startswith(heading)
            if active:
                require(not found, "ambiguous heading")
                found = True
        if not active or not line.startswith("|"):
            continue
        body = line.strip().removeprefix("|").removesuffix("|")
        cells = [cell.strip() for cell in re.split(r"(?<!\\)\|", body)]
        key = cells[0]
        if not re.fullmatch(pattern, key):
            continue
        require(key not in rows and key != "GLOBAL", f"duplicate/reserved ID {key}")
        needs = []
        require(column <= len(cells) and dependency <= len(cells), f"missing column: {key}")
        if dependency:
            needs = [match.group() for match in re.finditer(pattern, cells[dependency - 1])]
        rows[key] = {"line": number, "criterion": cells[column - 1],
                     "needs": list(dict.fromkeys(needs)), "parent": ""}
    require(rows, "no matching rows: check heading, ID pattern and columns")
    return rows


def source_pages(plan, folder):
    limit = plan["page_bytes"]
    require(type(limit) is int and limit >= 4, "page_bytes must be >= 4")
    require(plan["sources"], "missing sources")
    result = []
    for entry in plan["sources"]:
        raw = (folder / entry["path"]).read_bytes()
        require(hashlib.sha256(raw).hexdigest() == entry["sha256"],
                "source changed: reconcile scope and reopen affected work")
        for part in pages(raw, limit):
            result.append((entry["path"], part))
    require(result, "no pages")
    return result


def graph(plan, folder):
    rules = plan["items"]
    raw = extract(folder / plan["sources"][0]["path"], **plan["selector"])
    for key, original in raw.items():
        require(key in rules and original["criterion"] == rules[key]["criterion"]
                and original["line"] == rules[key]["line"], f"missing or weakened source row: {key}")
        require(set(original["needs"]) <= set(rules[key]["needs"]), "dependency lost: " + key)
    links = {}
    for key, item in rules.items():
        require(filled(key) and key != "GLOBAL" and filled(item["criterion"]), "invalid requirement")
        require(isinstance(item["needs"], list) and set(item["needs"]) <= rules.keys(),
                f"unknown dependency: {key}")
        require(key in raw or filled(item.get("source")), "missing source: " + key)
        links[key] = set(item["needs"])
    for key, item in rules.items():
        parent = item["parent"]
        visited = {key}
        while parent:
            require(parent in rules and parent not in visited, "invalid parent chain: " + key)
            visited.add(parent)
            links[key].update(rules[parent]["needs"])
            links[parent].add(key)
            parent = rules[parent]["parent"]
    order = list(TopologicalSorter(links).static_order())
    return links, order


def start(db, plan, size):
    db.execute("CREATE TABLE meta (baseline TEXT, cursor INTEGER, pages INTEGER)")
    db.execute("INSERT INTO meta VALUES(?,0,?)", (fingerprint(plan), size))
    db.execute("CREATE TABLE work (id TEXT PRIMARY KEY, state TEXT, note TEXT)")
    db.executemany("INSERT INTO work VALUES(?, 'NOT_STARTED', '')", [(key,) for key in plan["items"]])
    db.execute("CREATE TABLE readings (page INTEGER PRIMARY KEY, note TEXT NOT NULL)")
    db.execute("CREATE TABLE history (id TEXT, state TEXT, note TEXT)")


def update(db, key, state, note):
    require(filled(note), "record a source, result or recovery condition")
    db.execute("UPDATE work SET state=?, note=? WHERE id=?", (state, note, key))
    db.execute("INSERT INTO history VALUES(?,?,?)", (key, state, note))


def advance(db, args, plan, parts, links, order):
    baseline = fingerprint(plan)
    stamp, cursor, total = db.execute("SELECT * FROM meta").fetchone()
    require(stamp == baseline and total == len(parts), "baseline changed: reconcile and restart")
    states = dict(db.execute("SELECT id,state FROM work"))
    require(states.keys() == links.keys() and set(states.values()) <= set(STATES),
            "task population changed: restore ledger")
    require(0 <= cursor <= total, "invalid cursor")
    readings = db.execute("SELECT * FROM readings ORDER BY page").fetchall()
    require(len(readings) == cursor and all(page == index and filled(note)
            for index, (page, note) in enumerate(readings, 1)), "missing page records")
    last = {key: ("NOT_STARTED", "") for key in states}
    for key, state, note in db.execute("SELECT * FROM history ORDER BY rowid"):
        require(key in last and state in STATES and filled(note), "invalid task history")
        last[key] = (state, note)
    require(last == {key: (state, note) for key, state, note in db.execute("SELECT * FROM work")},
            "work differs from history: reconcile before resuming")
    if args.action == "page":
        require(1 <= args.number <= total, "page out of range")
        path, part = parts[args.number - 1]
        row = db.execute("SELECT note FROM readings WHERE page=?", (args.number,)).fetchone()
        return {"page": args.number, "source": path, "text": part, "note": row[0] if row else None}
    if args.action == "ack":
        require(cursor < total and args.token == fingerprint([stamp, cursor, parts[cursor]]),
                "stale or unexpected page")
        require(filled(args.note), "map this page to obligations or record why it is historical")
        db.execute("INSERT INTO readings VALUES(?,?)", (cursor + 1, args.note))
        cursor += 1
        db.execute("UPDATE meta SET cursor=?", (cursor,))
    if cursor < total:
        require(args.action in {"start", "next", "ack", "resume"}, "unread source pages")
        path, part = parts[cursor]
        return {"page": cursor+1, "total": total, "source": path, "text": part,
                "token": fingerprint([stamp, cursor, parts[cursor]])}

    if args.action == "feedback":
        args.state = "REOPENED"
    if args.action in {"mark", "feedback"}:
        key = args.id
        require(key in states, "unknown task")
        if states[key] == "BLOCKED":
            if args.action == "feedback":
                args.state = "BLOCKED"
            require(args.state in ("REOPENED", "BLOCKED"), "reopen blocked work with the recovery reason first")
        if args.state == "VERIFIED":
            require(all(states[dep] == "VERIFIED" for dep in links[key]), "open prerequisites")
        update(db, key, args.state, args.note)
        states[key] = args.state
        if args.state != "VERIFIED":
            for other in order:
                if states[other] == "VERIFIED" and any(states[d] != "VERIFIED" for d in links[other]):
                    update(db, other, "REOPENED", "recheck after " + key)
                    states[other] = "REOPENED"

    done = set()
    ready = []
    for key in order:
        if states[key] == "VERIFIED":
            require(links[key] <= done, "stale verification: " + key)
            done.add(key)
        elif states[key] != "BLOCKED" and links[key] <= done:
            ready.append(key)
    review = fingerprint([db.execute("SELECT * FROM readings ORDER BY page").fetchall(),
                          db.execute("SELECT * FROM history ORDER BY rowid").fetchall()])
    summary = {"review": review,"status": "INCOMPLETE" if len(done) < len(order) else "GLOBAL_REVIEW",
               "counts": dict(Counter(states.values())), "pages_read": cursor,
               "baseline": baseline, "next": ready[:1], "ready_count": len(ready)}
    if args.action == "resume":
        require(args.offset >= 0, "negative resume offset")
        summary["approval"] = plan["approval"]
        summary["pending"] = db.execute(
            "SELECT * FROM work WHERE state != 'VERIFIED' ORDER BY rowid LIMIT 25 OFFSET ?",
            (args.offset,)).fetchall()
        summary["corrections"] = db.execute(
            """SELECT rowid,id,state,note FROM history WHERE state IN ('REOPENED','BLOCKED')
               ORDER BY rowid DESC LIMIT 25 OFFSET ?""", (args.offset,)).fetchall()
    if args.action == "list":
        summary["items"] = db.execute("SELECT * FROM work ORDER BY rowid LIMIT 25 OFFSET ?",
                                      (args.offset,)).fetchall()
        summary["next_offset"] = args.offset + 25 if max(len(summary["pending"]),
                                                        len(summary["corrections"])) == 25 else None
    if args.action == "finish":
        remaining = len(order) - len(done)
        require(not remaining, f"{remaining} open tasks; next: {ready[:1]}")
        require(filled(plan["approval"]) and filled(plan["global_check"]), "missing approved scope")
        require(re.fullmatch("[a-f0-9]{64}", args.candidate), "expected independent SHA-256 candidate")
        rules = {**plan["items"], "GLOBAL": plan["global_check"]}
        report = read_json(args.report)
        require(report["baseline"] == baseline and report["review"] == review, "stale scope evidence")
        check_report(args.report, args.candidate, rules, plan, getattr(args, "build", None), report)
        global_hash = report["results"]["GLOBAL"]["sha256"]
        require(all(report["results"][key]["sha256"] != global_hash for key in order),
                "use independent global evidence")
        summary["status"] = "COMPLETED"
    return summary

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("plan", type=Path)
    actions = parser.add_subparsers(dest="action", required=True)
    draft = actions.add_parser("extract")
    draft.add_argument("sources", nargs="+", type=Path)
    draft.add_argument("--heading", required=True)
    draft.add_argument("--pattern", required=True)
    draft.add_argument("--column", required=True, type=int)
    draft.add_argument("--dependency", type=int, default=0)
    draft.add_argument("--bytes", type=int, default=3000)
    for name in ("start", "next", "page", "ack", "mark", "feedback", "list", "resume", "finish"):
        command = actions.add_parser(name)
        command.add_argument("ledger", type=Path)
        if name == "ack":
            command.add_argument("token")
            command.add_argument("note")
        elif name == "page":
            command.add_argument("number", type=int)
        elif name == "feedback":
            command.add_argument("id")
            command.add_argument("note")
        elif name == "mark":
            command.add_argument("id")
            command.add_argument("state", choices=STATES)
            command.add_argument("note")
        elif name in ("list", "resume"):
            command.add_argument("--offset", type=int, default=0)
        elif name == "finish":
            command.add_argument("report", type=Path)
            command.add_argument("candidate")
            command.add_argument("--build", type=Path)
    args = parser.parse_args()
    try:
        if args.action == "extract":
            require(args.column > 0 and args.dependency >= 0 and args.bytes >= 4, "invalid column or budget")
            selector = {"heading": args.heading, "pattern": args.pattern,
                        "column": args.column, "dependency": args.dependency}
            items = extract(args.sources[0], **selector)
            sources = [{"path": str(path.resolve()), "sha256": hashlib.sha256(path.read_bytes()).hexdigest()}
                       for path in args.sources]
            plan = {"sources": sources, "selector": selector, "page_bytes": args.bytes,
                    "approval": "", "global_check": "", "items": items}
            with args.plan.open("x", encoding="utf8") as stream:
                json.dump(plan, stream, ensure_ascii=False, indent=2)
            return
        plan = read_json(args.plan)
        folder = args.plan.parent
        require(filled(plan["approval"]) and filled(plan["global_check"]), "review draft before start")
        parts = source_pages(plan, folder)
        links, order = graph(plan, folder)
        if args.action == "start":
            args.ledger.touch(exist_ok=False)
        db = sqlite3.connect(args.ledger.resolve().as_uri()+"?mode=rw", uri=True)
        try:
            with db:
                db.execute("BEGIN IMMEDIATE")
                if args.action == "start":
                    start(db, plan, len(parts))
                result = advance(db, args, plan, parts, links, order)
        finally:
            db.close()
        print(json.dumps(result, ensure_ascii=False))
    except (Gap, OSError, ValueError, TypeError, KeyError, IndexError, sqlite3.Error, re.error) as error:
        parser.exit(1, f"ledger: {error}\n")


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf8")
    main()
