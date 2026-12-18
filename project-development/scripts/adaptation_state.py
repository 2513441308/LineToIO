"""Project-local switches shared by evaluation, memory and preference readers."""
import sqlite3
from contextlib import closing


def status(db):
    if db.execute("SELECT 1 FROM sqlite_master WHERE type='table' AND name='adaptation_events'").fetchone():
        row = db.execute("""SELECT revision, action, reason, authorization FROM adaptation_events
                            ORDER BY revision DESC LIMIT 1""").fetchone()
        if row:
            return {"revision": row[0], "paused": row[1] == "pause",
                    "reason": row[2], "authorization": row[3]}
    return {"revision": 0, "paused": False}


def project_paused(root):
    journal = root.resolve() / ".ai" / "memory.sqlite"
    if not journal.exists():
        return False
    with closing(sqlite3.connect(journal.resolve().as_uri() + "?mode=ro", uri=True)) as db:
        return status(db)["paused"]


def decide(db, action, reason, authorization, expected):
    previous = status(db)
    if expected != previous["revision"]:
        raise ValueError("decision changed: read status again")
    if action == "resume" and not previous["paused"]:
        raise ValueError("project is already active")
    if not all(value.strip() and len(value) <= 256 for value in (reason, authorization)):
        raise ValueError("supply a concise reason and authorization reference")
    db.execute("""CREATE TABLE IF NOT EXISTS adaptation_events (
        revision INTEGER PRIMARY KEY, action TEXT NOT NULL, reason TEXT NOT NULL,
        authorization TEXT NOT NULL, recorded_at TEXT DEFAULT CURRENT_TIMESTAMP)""")
    db.execute("INSERT INTO adaptation_events(action,reason,authorization) VALUES(?,?,?)",
               (action, reason, authorization))
    return status(db)
