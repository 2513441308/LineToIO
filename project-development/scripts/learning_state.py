"""Persistent lesson decisions and checks for declared project-file dependencies."""
import hashlib
import json
import re
from pathlib import Path, PurePosixPath

from execution_check import file_digest

ISOLATED_FORMAT = 4


def catalog(version):
    return "learning_publications" if version == ISOLATED_FORMAT else "learning_events"


def read_format(db):
    tables = {row[0] for row in db.execute("""SELECT name FROM sqlite_master WHERE type='table'
        AND name IN ('learning_format','learning_events','learning_publications','learning_changes')""")}
    if not tables:
        return None
    versions = db.execute("SELECT version FROM learning_format").fetchall()
    if len(versions) != 1 or versions[0][0] not in (1, 2, 3, ISOLATED_FORMAT):
        raise ValueError("unsupported learning format")
    version = versions[0][0]
    expected = {"learning_format", catalog(version)}
    if version >= 3:
        expected.add("learning_changes")
    if tables != expected:
        raise ValueError("learning lifecycle tables do not match the format")
    return version


def available(db):
    return db.execute("SELECT 1 FROM sqlite_master WHERE type='table' AND name='learning_changes'").fetchone()


def install(db):
    db.execute("""CREATE TABLE learning_changes (
        revision INTEGER PRIMARY KEY, event_id TEXT NOT NULL REFERENCES learning_events(event_id),
        state TEXT NOT NULL, fingerprint TEXT NOT NULL, body TEXT NOT NULL, dependencies TEXT NOT NULL,
        lesson_seq INTEGER REFERENCES events(seq)
    )""")
    db.execute("CREATE INDEX learning_changes_by_event ON learning_changes(event_id, revision DESC)")
    db.execute("CREATE INDEX learning_changes_by_content ON learning_changes(fingerprint,state)")


def as_change(row):
    return {"revision": row[0], "state": row[1], **json.loads(row[2]),
            "dependencies": json.loads(row[3]), "published_seq": row[4]}


def history(db, event_id, before=2**63-1, limit=1):
    if not available(db):
        return []
    rows = db.execute("""SELECT revision,state,body,dependencies,lesson_seq FROM learning_changes
        WHERE event_id=? AND revision<? ORDER BY revision DESC LIMIT ?""", (event_id, before, limit))
    return [as_change(row) for row in rows]


def latest(db, event_id):
    rows = history(db, event_id)
    return rows[0] if rows else None


def append(db, event_id, state, fingerprint, body, dependencies):
    return db.execute("""INSERT INTO learning_changes(event_id,state,fingerprint,body,dependencies)
        VALUES (?,?,?,?,?)""", (event_id, state, fingerprint, body, dependencies)).lastrowid


def fingerprint(record):
    content = [record[key] for key in ("scope", "version", "summary")]
    encoded = json.dumps(content, ensure_ascii=False, separators=(",", ":"))
    return hashlib.sha256(encoded.encode("utf8")).hexdigest()


def blocked_by(db, fingerprint, event_id, after=0):
    if not available(db):
        return None
    row = db.execute("""SELECT event_id FROM learning_changes WHERE fingerprint=? AND event_id<>? AND revision>?
        AND state IN ('review','revoked','replaced') ORDER BY revision DESC LIMIT 1""",
                     (fingerprint, event_id, after)).fetchone()
    return row[0] if row else None


def dependency_failure(root, dependencies, digests=None):
    if not isinstance(dependencies, list) or len(dependencies) > 8:
        return "use up to 8 project dependency files"
    seen = set()
    if digests is None:
        digests = {}
    for item in dependencies:
        if not isinstance(item, dict) or item.keys() != {"file", "sha256"}:
            return "invalid dependency fields"
        label, expected = item["file"], item["sha256"]
        if not isinstance(label, str) or not label or len(label) > 512 or "\\" in label or ":" in label:
            return "use a project-relative dependency path"
        name = PurePosixPath(label)
        if name.is_absolute() or name.as_posix() != label or ".." in name.parts:
            return "use a project-relative dependency path"
        if not isinstance(expected, str) or not re.fullmatch("[a-f0-9]{64}", expected):
            return "invalid dependency digest"
        try:
            path = (root / label).resolve(strict=True)
            if not path.is_relative_to(root) or not path.is_file():
                return f"dependency is not a file inside the project: {label}"
            if path in seen:
                return f"duplicate dependency: {label}"
            seen.add(path)
            if path not in digests:
                digests[path] = file_digest(path)
        except (OSError, RuntimeError, ValueError):
            return f"dependency is missing or unreadable: {label}"
        if digests[path] != expected:
            return f"dependency changed: {label}"
    return None


def bind_dependency_check(db, project_root):
    if project_root is None:
        journal = db.execute("PRAGMA database_list").fetchone()[2]
        project_root = Path(journal).resolve().parent.parent if journal else None
    digests = {}

    def is_current(value):
        if value == "[]":
            return 1
        return int(project_root is not None and not dependency_failure(project_root, json.loads(value), digests))

    db.create_function("learning_dependencies_current", 1, is_current)
    db.create_function("learning_content_fingerprint", 1, lambda body: fingerprint(json.loads(body)),
                       deterministic=True)
