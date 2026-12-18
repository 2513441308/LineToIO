"""Select project workflows and manage explicitly confirmed personal preferences."""
import argparse
import json
import os
import re
import sqlite3
import stat
import sys
from contextlib import closing
from pathlib import Path

import adaptation_state

FORMAT = 1
PREFERENCES = {
    "language": None,
    "detail": {"brief", "standard", "detailed"},
    "report_order": {"conclusion-first", "evidence-first", "risks-first"},
}
ROUTES = {
    "discovery": ("project-discovery",),
    "change": ("incremental-delivery",),
    "defect": ("troubleshooting", "repair-effectiveness"),
    "review": ("review-quality",),
    "delivery": ("release-check",),
}
TRIGGERS = {
    "shared-mechanism": ("impact-analysis", "unified-mechanism-design"),
    "persistent-data": ("data-migration", "verification-matrix"),
    "external-boundary": ("end-to-end-governance", "contract-governance"),
    "sensitive-access": ("security-licensing", "verification-matrix"),
    "large-task": ("scope-ledger", "continuous-execution", "global-acceptance"),
}
CREATE_IDENTITY = "CREATE TABLE identity (user_id TEXT NOT NULL)"
CREATE_PREFERENCES = """
CREATE TABLE preferences (
    project TEXT NOT NULL, name TEXT NOT NULL, value TEXT, source TEXT NOT NULL,
    revision INTEGER NOT NULL, PRIMARY KEY(project, name)
)
"""


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def identifier(value):
    require(re.fullmatch(r"[A-Za-z0-9_.-]{1,80}", value) is not None, "invalid identity")
    return value


def preference(name, value):
    require(name in PREFERENCES and isinstance(value, str), "invalid preference")
    allowed = PREFERENCES[name]
    if allowed is None:
        require(re.fullmatch(r"[a-zA-Z]{2,8}(?:-[a-zA-Z0-9]{1,8}){0,3}", value) is not None,
                "language must be a short language tag")
    else:
        require(value in allowed, "value outside the allowed preference settings")
    return value


def private_path(directory, project_root):
    require(directory.is_absolute(), "private store must be an explicit absolute path")
    folder = directory.resolve()
    root = project_root.resolve(strict=True)
    path = folder / "preferences.sqlite"
    require(root.is_dir() and not folder.is_relative_to(root)
            and not path.resolve().is_relative_to(root), "private store must be outside the project")
    require(not path.is_symlink() and not directory.is_symlink()
            and not directory.is_junction(), "private store cannot use a link")
    if folder.exists() and os.name == "posix":
        info = folder.stat()
        require(info.st_uid == os.getuid() and not info.st_mode & (stat.S_IRWXG | stat.S_IRWXO),
                "private store directory must belong to the current user and exclude group and other access")
    return path


def check_binding(db, user):
    require(db.execute("PRAGMA user_version").fetchone() == (FORMAT,),
            "unsupported preference store format")
    require(db.execute("SELECT user_id FROM identity").fetchall() == [(user,)],
            "private store does not match the supplied user")


def initialize(path, user):
    path.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
    with closing(sqlite3.connect(path.as_uri() + "?mode=rwc", uri=True)) as db, db:
        db.execute("BEGIN IMMEDIATE")
        version = db.execute("PRAGMA user_version").fetchone()
        tables = db.execute("SELECT 1 FROM sqlite_master LIMIT 1").fetchone()
        require(version == (0,) and tables is None, "preference store already exists")
        db.execute(CREATE_IDENTITY)
        db.execute(CREATE_PREFERENCES)
        db.execute("INSERT INTO identity VALUES (?)", (user,))
        db.execute(f"PRAGMA user_version = {FORMAT}")
    return {"initialized": True, "format": FORMAT}


def update(db, args, project):
    row = db.execute("SELECT revision, value FROM preferences WHERE project=? AND name=?",
                     (project, args.name)).fetchone()
    previous = row[0] if row else 0
    require(args.expected == previous, "preference changed: read the latest revision")
    source = identifier(args.source)
    if args.action == "set":
        value = preference(args.name, args.value)
    else:
        require(row is not None and row[1] is not None, "no active preference to withdraw")
        value = None
    revision = previous + 1
    db.execute("INSERT OR REPLACE INTO preferences VALUES (?,?,?,?,?)",
               (project, args.name, value, source, revision))
    return {"name": args.name, "project": project or None,
            "revision": revision, "active": value is not None}


def resolve(db, project, session):
    settings = {}
    if db is not None:
        rows = db.execute("""
            SELECT project, name, value, revision FROM preferences
            WHERE project IN ('', ?) AND value IS NOT NULL ORDER BY project, name
        """, (project,))
        for binding, name, value, revision in rows:
            settings[name] = {"value": preference(name, value), "revision": revision,
                              "scope": "project" if binding else "user"}
    for entry in session:
        name, separator, value = entry.partition("=")
        require(separator and settings.get(name, {}).get("scope") != "session",
                "expected one session override per setting, written NAME=VALUE")
        settings[name] = {"value": preference(name, value), "scope": "session"}
    return {"personalization": "loaded" if db is not None else "unavailable", "settings": settings}


def preferences(args):
    project = identifier(args.project) if args.project is not None else ""
    if args.action == "resolve" and adaptation_state.project_paused(args.project_root):
        return dict(resolve(None, project, args.session), personalization="paused")
    if args.action == "resolve" and args.user is None and args.private_dir is None:
        return resolve(None, project, args.session)
    require(args.user is not None and args.private_dir is not None, "supply both user and private store")
    user = identifier(args.user)
    path = private_path(args.private_dir, args.project_root)
    if args.action == "init":
        return initialize(path, user)
    write = args.action in {"set", "withdraw"}
    mode = "rw" if write else "ro"
    with closing(sqlite3.connect(path.as_uri() + "?mode=" + mode, uri=True)) as db, db:
        db.execute("BEGIN IMMEDIATE" if write else "BEGIN")
        check_binding(db, user)
        if write:
            return update(db, args, project)
        if args.action == "list":
            rows = db.execute("""
                SELECT project, name, value, source, revision FROM preferences
                WHERE project IN ('', ?) ORDER BY project, name
            """, (project,))
            return [dict(project=binding or None, name=name, value=value, source=source, revision=rev)
                    for binding, name, value, source, rev in rows]
        return resolve(db, project, args.session)


def route(args):
    selected = {name: [args.task] for name in ROUTES[args.task]}
    for trigger in sorted(set(args.trigger)):
        for name in TRIGGERS[trigger]:
            selected.setdefault(name, []).append(trigger)
    return {"specialists": [{"name": name, "reasons": reasons} for name, reasons in selected.items()]}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="action", required=True)
    flow = commands.add_parser("route", help="select specialists from confirmed task characteristics")
    flow.add_argument("task", choices=ROUTES)
    flow.add_argument("--trigger", choices=TRIGGERS, action="append", default=[])
    for name in ("init", "set", "withdraw", "list", "resolve"):
        command = commands.add_parser(name)
        command.add_argument("project_root", type=Path)
        command.add_argument("--private-dir", type=Path)
        command.add_argument("--user")
        command.add_argument("--project", help="stable, caller-supplied project ID")
        if name in {"set", "withdraw"}:
            command.add_argument("name", choices=PREFERENCES)
            if name == "set":
                command.add_argument("value")
            command.add_argument("--expected", type=int, required=True)
            command.add_argument("--source", required=True, help="reference to explicit user confirmation")
        if name == "resolve":
            command.add_argument("--session", action="append", default=[])
    args = parser.parse_args()
    try:
        result = route(args) if args.action == "route" else preferences(args)
        print(json.dumps(result, ensure_ascii=False))
    except (OSError, ValueError, sqlite3.Error) as error:
        parser.exit(1, f"adapt: {error}\n")


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    main()
