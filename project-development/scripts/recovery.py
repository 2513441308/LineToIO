"""Consistent local backups and verified restore into a fresh .ai directory."""
import argparse
import hashlib
import json
import sqlite3
import sys
from contextlib import closing
from pathlib import Path
from tempfile import TemporaryDirectory

import exchange
import learning
import learning_state
import memory
from execution_check import file_digest, read_json
from memory import digest, encode, require


def checked_file(folder, name):
    path = folder / name
    require(path.is_file() and not path.is_symlink() and path.resolve().parent == folder,
            f"missing or linked {name}")
    return path


def audit_publications(db, entry, version):
    original = learning.lesson_record(entry.event, entry.proposal)
    restored = False
    if version >= 3:
        states = {"approve": "active", "restore": "active", "revoke": "revoked",
                  "replace": "replaced", "flag": "review"}
        rows = db.execute("""SELECT revision,state,fingerprint,body,dependencies,lesson_seq
                             FROM learning_changes WHERE event_id=?""", (entry.event["id"],))
        for revision, state, fingerprint, body, dependencies, seq in rows:
            decision = json.loads(body)
            require(isinstance(decision, dict) and states.get(decision["action"]) == state
                    and all(memory.text(decision[key]) for key in ("actor", "authorization", "reason"))
                    and isinstance(json.loads(dependencies), list)
                    and fingerprint == learning.content_fingerprint(entry), "damaged lesson decision")
            require((decision["action"] == "restore") == (seq is not None), "missing restoration link")
            if seq is not None:
                require(entry.review is not None and decision["review"]["candidate_sha256"] == entry.sha256
                        and memory.event(db, seq) == dict(original, lifecycle_revision=revision),
                        "wrong restored publication")
                if seq == entry.lesson_seq:
                    require(json.loads(entry.review) == decision["review"], "wrong initial review")
                    restored = True
    if entry.review is not None and not restored:
        require(memory.event(db, entry.lesson_seq) == original, "wrong original publication")


def audit(db, policy):
    memory.check_policy(policy)
    require(db.execute("PRAGMA user_version").fetchone() == (0,), "unsupported database version")
    require(db.execute("SELECT dirty FROM integrity_flag").fetchall() == [(0,)], "rebuild head index")
    health = memory.health(db, policy)
    require(not health.get("quarantined_events"), "legacy personal records require private review")
    require(not db.execute("PRAGMA foreign_key_check").fetchone(), "broken references")
    require(db.execute("SELECT count(*) FROM events").fetchone()[0] == health["events"],
            "missing event sequence")
    for task, body, checksum in db.execute("SELECT task,body,digest FROM checkpoints"):
        pack = json.loads(body)
        require(digest(pack) == checksum and pack["task"]["name"] == task, "damaged checkpoint")
    version = learning_state.read_format(db)
    if version:
        for row in db.execute(learning.select_feedback(version)):
            entry = learning.decode_feedback(row)
            require((entry.review is None) == (entry.lesson_seq is None), "incomplete approval")
            if entry.review is not None:
                require(json.loads(entry.review)["candidate_sha256"] == entry.sha256,
                        "approval checksum mismatch")
            if entry.proposal is not None:
                audit_publications(db, entry, version)
    tables = {name for name, in db.execute("SELECT name FROM sqlite_master WHERE type='table'")}
    if "adaptation_events" in tables:
        require(not db.execute("SELECT 1 FROM adaptation_events WHERE action NOT IN ('pause','resume') "
                               "OR action IS NULL LIMIT 1").fetchone(), "unknown adaptation decision")
    if any(name.startswith("sync_") for name in tables):
        exchange.binding(db)
        require({"sync_identity", "sync_claims", "sync_inbox", "sync_outbox", "sync_reviews"} <= tables,
                "incomplete exchange schema")
    return health["events"]


def fingerprint(db, policy):
    events = audit(db, policy)
    hasher = hashlib.sha256()

    def include(value):
        hasher.update(encode(value).encode("utf8") + b"\n")

    include(policy)
    schema = db.execute("SELECT type,name,sql FROM sqlite_master WHERE name NOT LIKE 'sqlite_%' "
                        "ORDER BY type,name").fetchall()
    for kind, name, sql in schema:
        include([kind, name, sql])
        if kind == "table":
            quoted = name.replace('"', '""')
            for row in db.execute(f'SELECT * FROM "{quoted}" ORDER BY rowid'):
                include(row)
    return {"format": 1, "stamp": hasher.hexdigest(), "events": events}


def inspect(folder):
    policy = read_json(checked_file(folder, "policy.json"))
    source = checked_file(folder, "memory.sqlite")
    with closing(sqlite3.connect(source.as_uri() + "?mode=ro", uri=True)) as db:
        db.execute("BEGIN")
        return fingerprint(db, policy)


def verify(folder):
    manifest = read_json(checked_file(folder, "manifest.json"))
    require(manifest.get("format") == 1, "unsupported backup format")
    for name in ("memory.sqlite", "policy.json"):
        require(file_digest(checked_file(folder, name)) == manifest["files"][name],
                f"damaged backup: {name}")
    result = inspect(folder)
    require(manifest == dict(result, files=manifest["files"]), "backup metadata differs")
    return result


def create_copy(source, destination, *, trusted=None):
    require(not destination.exists() and not destination.is_symlink(), "destination already exists")
    journal = checked_file(source, "memory.sqlite")
    policy = read_json(checked_file(source, "policy.json"))
    destination.parent.mkdir(parents=True, exist_ok=True)
    with TemporaryDirectory(dir=destination.parent) as workspace:
        stage = Path(workspace) / "copy"
        stage.mkdir()
        with closing(sqlite3.connect(journal.as_uri() + "?mode=ro", uri=True)) as db:
            db.execute("BEGIN")
            db.execute("SELECT count(*) FROM sqlite_master").fetchone()
            with closing(sqlite3.connect(stage / "memory.sqlite")) as output:
                db.backup(output)
        require(policy == read_json(source / "policy.json"), "policy changed during backup")
        (stage / "policy.json").write_text(encode(policy), encoding="utf8")
        result = inspect(stage)
        if trusted is None:
            files = {name: file_digest(stage / name) for name in ("memory.sqlite", "policy.json")}
            (stage / "manifest.json").write_text(encode(dict(result, files=files)), encoding="utf8")
        else:
            require(result["stamp"] == trusted, "restore differs from trusted state")
        require(not destination.exists() and not destination.is_symlink(), "destination already exists")
        stage.rename(destination)
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("project", type=Path)
    actions = parser.add_subparsers(dest="action", required=True)
    actions.add_parser("stamp")
    for name in ("backup", "verify", "restore"):
        command = actions.add_parser(name)
        command.add_argument("directory", type=Path)
        if name == "restore":
            command.add_argument("--stamp", required=True)
    args = parser.parse_args()
    try:
        root = args.project.resolve()
        folder = root / ".ai"
        require(not folder.is_symlink() and not folder.is_junction(), "linked project store")
        if args.action == "stamp":
            result = inspect(folder)
        elif args.action == "backup":
            destination = args.directory.absolute()
            require(not destination.resolve().is_relative_to(root), "keep backups outside the project")
            result = create_copy(folder, destination)
        else:
            source = args.directory.resolve(strict=True)
            result = verify(source)
            if args.action == "restore":
                require(result["stamp"] == args.stamp, "stale backup: reconcile with latest trusted stamp")
                require(not root.is_relative_to(source), "restore outside backup directory")
                result = create_copy(source, folder, trusted=args.stamp)
        print(encode(result))
    except (OSError, ValueError, KeyError, TypeError, sqlite3.Error, RuntimeError) as error:
        parser.exit(1, f"recovery: {error}\n")


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf8")
    main()
