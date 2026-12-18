"""Record project feedback and publish independently reviewed optional lessons."""
import argparse
import json
import re
import sqlite3
import sys
from contextlib import closing
from dataclasses import dataclass, replace
from pathlib import Path, PurePosixPath

import learning_state
import memory
from execution_check import file_digest, read_json
from learning_state import ISOLATED_FORMAT, catalog

BASE_FORMAT = 1
SUPPLEMENT_FORMAT = 2
LIFECYCLE_FORMAT = 3
EVENT_FIELDS = {"id", "kind", "task", "source", "authorization", "submitted_by", "observation", "proposal"}
PROPOSAL_FIELDS = {"scope", "version", "lesson", "applies_when", "counterexample"}
SUPPLEMENT_FIELDS = {"submitted_by", "authorization", "proposal"}
REVIEW_FIELDS = {"candidate_sha256", "authorization", "reviewer", "conclusion", "evidence"}
EVIDENCE_FIELDS = {"kind", "producer", "file", "sha256"}
DECISION_FIELDS = {"expected_revision", "authorization", "actor", "reason"}
EVIDENCE_KINDS = {"user-retest", "independent-check", "runtime-artifact"}
TABLES = (
    "CREATE TABLE learning_format (version INTEGER NOT NULL)",
    """
    CREATE TABLE learning_events (
        seq INTEGER PRIMARY KEY, event_id TEXT NOT NULL UNIQUE,
        body TEXT NOT NULL, checksum TEXT NOT NULL,
        review TEXT, lesson_seq INTEGER REFERENCES events(seq)
    )
    """,
    """
    CREATE UNIQUE INDEX learning_source ON learning_events (
        json_extract(body, '$.task'), json_extract(body, '$.source')
    )
    """,
)
require = memory.require


@dataclass(frozen=True)
class Feedback:
    seq: int
    event: dict
    feedback_sha256: str
    review: str | None = None
    lesson_seq: int | None = None
    supplement: dict | None = None
    supplement_sha256: str | None = None

    @property
    def proposal(self):
        return self.supplement["proposal"] if self.supplement is not None else self.event["proposal"]

    @property
    def sha256(self):
        return self.supplement_sha256 if self.supplement is not None else self.feedback_sha256


def identifier(value, label):
    require(isinstance(value, str) and re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9_.-]{0,79}", value),
            "invalid " + label)


def bounded_text(value, label, limit):
    require(memory.text(value) and len(value.encode("utf8")) <= limit, "invalid " + label)


def exact_fields(value, fields, label):
    require(isinstance(value, dict) and value.keys() == fields, "invalid " + label + " fields")


def valid_event(event):
    exact_fields(event, EVENT_FIELDS, "shared feedback")
    for key in ("id", "task", "source", "authorization", "submitted_by"):
        identifier(event[key], key)
    require(event["kind"] in ("correction", "outcome"), "only project correction or observed outcome")
    bounded_text(event["observation"], "observation", 900)
    proposal = event["proposal"]
    if proposal is not None:
        valid_proposal(proposal)


def valid_proposal(proposal):
    exact_fields(proposal, PROPOSAL_FIELDS, "proposal")
    for key in ("scope", "version", "lesson", "applies_when", "counterexample"):
        bounded_text(proposal[key], key, 360 if key in {"scope", "version"} else 600)
    require(proposal["scope"] != "*" and proposal["version"] != "*",
            "candidate must name a module and an exact version")
    require(proposal["applies_when"] != proposal["counterexample"], "supply a distinct counterexample")


def read_format(db, create=False):
    version = learning_state.read_format(db)
    if version:
        return version
    if create:
        for statement in TABLES:
            db.execute(statement)
        db.execute("INSERT INTO learning_format VALUES (?)", (BASE_FORMAT,))
        return BASE_FORMAT
    return None


def select_feedback(version):
    supplement = "supplement, supplement_sha256" if version >= SUPPLEMENT_FORMAT else "NULL, NULL"
    return f"SELECT seq, body, checksum, review, lesson_seq, {supplement} FROM {catalog(version)}"


def decode_feedback(row):
    seq, body, checksum, review, lesson_seq, supplement_body, supplement_sha256 = row
    event = json.loads(body)
    require(memory.digest(event) == checksum, "feedback checksum mismatch")
    supplement = None
    if supplement_body is not None:
        supplement = json.loads(supplement_body)
        require(event["proposal"] is None and supplement_digest(checksum, supplement) == supplement_sha256,
                "supplement checksum mismatch")
    return Feedback(seq, event, checksum, review, lesson_seq, supplement, supplement_sha256)


def lookup(db, key, version):
    row = db.execute(select_feedback(version) + " WHERE event_id=?", (key,)).fetchone()
    require(row is not None, "unknown feedback event")
    return decode_feedback(row)


def load_policy(root):
    policy = memory.load(root / ".ai" / "policy.json")
    memory.check_policy(policy)
    return policy


def record(db, root, event, version):
    valid_event(event)
    checksum = memory.digest(event)
    table = catalog(version)
    existing = db.execute(f"SELECT 1 FROM {table} WHERE event_id=?", (event["id"],)).fetchone()
    if existing:
        previous = lookup(db, event["id"], version)
        require(previous.event == event, "feedback ID already has different contents")
        return result(db, root, previous)
    same_source = db.execute(f"""
        SELECT event_id FROM {table}
        WHERE json_extract(body, '$.task')=? AND json_extract(body, '$.source')=?
    """, (event["task"], event["source"])).fetchone()
    require(same_source is None, "feedback source already registered under another ID")
    if event["proposal"] is not None:
        memory.validate(lesson_record(event, event["proposal"]), load_policy(root))
    seq = db.execute(f"INSERT INTO {table}(event_id,body,checksum) VALUES (?,?,?)",
                     (event["id"], memory.encode(event), checksum)).lastrowid
    return result(db, root, Feedback(seq, event, checksum))


def supplement_digest(checksum, supplement):
    return memory.digest({"feedback_sha256": checksum, "supplement": supplement})


def enable_supplements(db, version):
    if version == BASE_FORMAT:
        db.execute("ALTER TABLE learning_events ADD COLUMN supplement TEXT")
        db.execute("ALTER TABLE learning_events ADD COLUMN supplement_sha256 TEXT")
        db.execute("UPDATE learning_format SET version=?", (SUPPLEMENT_FORMAT,))


def propose(db, root, entry, supplement, version):
    exact_fields(supplement, SUPPLEMENT_FIELDS, "proposal submission")
    for key in ("submitted_by", "authorization"):
        identifier(supplement[key], key)
    valid_proposal(supplement["proposal"])
    if entry.supplement is not None:
        require(entry.supplement == supplement, "feedback already has a different supplemental proposal")
        return result(db, root, entry)
    require(entry.proposal is None and entry.review is None, "feedback already has a proposal")
    memory.validate(lesson_record(entry.event, supplement["proposal"]), load_policy(root))
    checksum = supplement_digest(entry.feedback_sha256, supplement)
    enable_supplements(db, version)
    db.execute(f"UPDATE {catalog(version)} SET supplement=?,supplement_sha256=? WHERE seq=?",
               (memory.encode(supplement), checksum, entry.seq))
    return result(db, root, replace(entry, supplement=supplement, supplement_sha256=checksum))


def lesson_status(db, root, entry, change):
    if change and change["state"] != "active":
        return change["state"]
    published = (change and change["published_seq"]) or entry.lesson_seq
    if published is None:
        return None
    current = db.execute("""
        SELECT h.seq, h.status FROM events AS e JOIN heads AS h USING(scope,kind,name)
        WHERE e.seq=?
    """, (published,)).fetchone()
    if current is None:
        return "missing"
    if current[1] == "archived":
        return "archived"
    if current != (published, "active"):
        return "quarantined"
    threshold = change["revision"] if change and change["published_seq"] else 0
    if learning_state.blocked_by(db, content_fingerprint(entry), entry.event["id"], threshold):
        return "duplicate-blocked"
    if change and learning_state.dependency_failure(root, change["dependencies"]):
        return "dependency-stale"
    return "active"


def result(db, root, entry):
    status = "approved" if entry.review is not None else "candidate" if entry.proposal else "recorded"
    change = learning_state.latest(db, entry.event["id"])
    current = lesson_status(db, root, entry, change)
    publication = (change and change["published_seq"]) or entry.lesson_seq
    return {"seq": entry.seq, "id": entry.event["id"], "sha256": entry.sha256, "status": status,
            "lesson_seq": entry.lesson_seq, "lesson_status": current,
            "lifecycle_revision": change["revision"] if change else 0,
            "current_lesson_seq": publication if current == "active" else None}


def review_candidate(root, entry, review, *, allow_replacement=False):
    allowed = {"dependencies", "replaces"} if allow_replacement else {"dependencies"}
    require(isinstance(review, dict) and REVIEW_FIELDS <= review.keys() <= REVIEW_FIELDS | allowed,
            "invalid review fields")
    require(review["candidate_sha256"] == entry.sha256, "review is for a different candidate")
    for key in ("reviewer", "authorization"):
        identifier(review[key], key)
    submitters = {entry.event["submitted_by"].casefold()}
    if entry.supplement is not None:
        submitters.add(entry.supplement["submitted_by"].casefold())
    require(review["reviewer"].casefold() not in submitters,
            "reviewer must be independent of the submitter")
    bounded_text(review["conclusion"], "review conclusion", 600)
    items = review["evidence"]
    require(isinstance(items, list) and 1 <= len(items) <= 8, "supply reviewed evidence")
    seen = set()
    for item in items:
        exact_fields(item, EVIDENCE_FIELDS, "evidence")
        require(item["kind"] in EVIDENCE_KINDS, "unsupported evidence kind")
        identifier(item["producer"], "evidence producer")
        require(item["producer"].casefold() not in submitters,
                "evidence producer must be independent of the submitter")
        bounded_text(item["file"], "evidence file", 512)
        name = PurePosixPath(item["file"])
        require(name.as_posix() == item["file"] and not name.is_absolute() and ".." not in name.parts
                and "\\" not in item["file"] and ":" not in item["file"], "use a project-relative evidence path")
        path = (root / item["file"]).resolve(strict=True)
        require(path.is_relative_to(root) and path.is_file(), "evidence file must stay in the project")
        require(isinstance(item["sha256"], str) and re.fullmatch("[a-f0-9]{64}", item["sha256"]),
                "invalid evidence digest")
        require(path.stat().st_size > 0 and file_digest(path) == item["sha256"], "evidence changed or empty")
        require(path not in seen and item["sha256"] not in seen, "duplicate evidence")
        seen.update((path, item["sha256"]))


def lesson_record(event, proposal):
    return {
        "kind": "lesson", "status": "active", "name": memory.LEARNING_PREFIX + event["id"],
        "scope": proposal["scope"], "version": proposal["version"],
        "source": f"learning/{event['id']} ({event['source']})",
        "summary": (f"{proposal['lesson']}\n"
                    f"适用条件：{proposal['applies_when']}\n"
                    f"反例：{proposal['counterexample']}"),
    }


def content_fingerprint(entry):
    return learning_state.fingerprint(lesson_record(entry.event, entry.proposal))


def publish(db, entry, policy, revision=None):
    lesson = lesson_record(entry.event, entry.proposal)
    if revision is not None:
        lesson["lifecycle_revision"] = revision
    expected = memory.head_revision(db, lesson["scope"], lesson["kind"], lesson["name"])
    return memory.save(db, lesson, policy, expected, learning_action="approve")


def enable_lifecycle(db, version):
    if version < LIFECYCLE_FORMAT:
        enable_supplements(db, version)
        learning_state.install(db)
    if version < ISOLATED_FORMAT:
        # v11 hides learning lessons only when it cannot find its original approval table.
        db.execute("ALTER TABLE learning_events RENAME TO learning_publications")
        db.execute("UPDATE learning_format SET version=?", (ISOLATED_FORMAT,))
    return ISOLATED_FORMAT


def save_decision(db, entry, state, body, dependencies):
    return learning_state.append(db, entry.event["id"], state, content_fingerprint(entry),
                                 memory.encode(body), memory.encode(dependencies))


def checked_reference(db, reference, version):
    exact_fields(reference, {"id", "expected_revision"}, "lesson reference")
    identifier(reference["id"], "event ID")
    entry = lookup(db, reference["id"], version)
    require(entry.proposal is not None, "feedback has no candidate")
    change = learning_state.latest(db, reference["id"])
    require_revision(reference["expected_revision"], change)
    return entry, change


def require_revision(expected, change):
    require(type(expected) is int and expected == (change["revision"] if change else 0),
            "lifecycle revision changed: show the current decision")


def check_restore_history(db, entry, authorization, version):
    original = json.loads(entry.review) if entry.review else None
    require(not original or authorization != original["authorization"],
            "restoration requires a new review authorization")
    key = entry.event["id"]
    used = db.execute("""SELECT 1 FROM learning_changes WHERE event_id=?
        AND json_extract(body,'$.action')='restore' AND json_extract(body,'$.review.authorization')=?""",
                      (key, authorization)).fetchone()
    require(not used, "restoration requires a new review authorization")
    relatives = db.execute("""WITH RECURSIVE
        replacements(predecessor, successor) AS (
            SELECT event_id, json_extract(body,'$.successor') FROM learning_changes
            WHERE state='replaced'
        ),
        links(origin, destination) AS (
            SELECT predecessor, successor FROM replacements
            UNION ALL SELECT successor, predecessor FROM replacements
        ),
        related(id) AS (
            SELECT ? UNION SELECT links.destination FROM links JOIN related ON links.origin=related.id
        )
        SELECT id FROM related WHERE id<>?""", (key, key))
    for other_id, in relatives:
        other = lookup(db, other_id, version)
        current = learning_state.latest(db, other_id)
        stopped = current and current["state"] in {"review", "revoked", "replaced"}
        require(stopped or archived_publication(db, other, current),
                f"pause or withdraw related lesson {other_id} before restoring")


def archived_publication(db, entry, change):
    published = (change and change["published_seq"]) or entry.lesson_seq
    row = db.execute("""SELECT h.status FROM events AS e JOIN heads AS h USING(scope,kind,name)
        WHERE e.seq=?""", (published,)).fetchone()
    return row == ("archived",)


def approve(db, root, entry, review, policy, version):
    require(entry.proposal is not None, "feedback has no candidate")
    if entry.review is not None:
        require(json.loads(entry.review) == review, "feedback already reviewed with a different decision")
        return result(db, root, entry)
    key = entry.event["id"]
    require(learning_state.latest(db, key) is None, "candidate is paused or revoked: use an explicit lifecycle decision")
    blocker = learning_state.blocked_by(db, content_fingerprint(entry), key)
    require(blocker is None, f"identical lesson was previously paused or withdrawn: {blocker}")
    review_candidate(root, entry, review, allow_replacement=True)
    dependencies = review.get("dependencies", [])
    problem = learning_state.dependency_failure(root, dependencies)
    require(problem is None, problem)
    replacement = None
    if "replaces" in review:
        replacement, previous = checked_reference(db, review["replaces"], version)
        require(replacement.event["id"] != key and replacement.proposal["scope"] == entry.proposal["scope"]
                and content_fingerprint(replacement) != content_fingerprint(entry),
                "replacement must be distinct and belong to the same module")
        require(replacement.lesson_seq is not None and lesson_status(db, root, replacement, previous)
                in {"active", "review", "dependency-stale"}, "replacement target must be an approved current lesson")
    if replacement or dependencies:
        version = enable_lifecycle(db, version)
    if replacement:
        save_decision(db, replacement, "replaced", {"action": "replace", "successor": key,
                      "authorization": review["authorization"], "actor": review["reviewer"],
                      "reason": review["conclusion"]}, previous["dependencies"] if previous else [])
    lesson_seq = publish(db, entry, policy)
    if dependencies or replacement:
        body = {"action": "approve", "authorization": review["authorization"],
                "actor": review["reviewer"], "reason": review["conclusion"]}
        if replacement:
            body["predecessor"] = replacement.event["id"]
        save_decision(db, entry, "active", body, dependencies)
    saved_review = memory.encode(review)
    db.execute(f"UPDATE {catalog(version)} SET review=?,lesson_seq=? WHERE seq=?",
               (saved_review, lesson_seq, entry.seq))
    return result(db, root, replace(entry, review=saved_review, lesson_seq=lesson_seq))


def decide(db, root, entry, action, decision, version):
    allowed = {"related"} if action == "flag" else {"review"} if action == "restore" else set()
    required = DECISION_FIELDS | ({"review"} if action == "restore" else set())
    require(isinstance(decision, dict) and required <= decision.keys() <= DECISION_FIELDS | allowed,
            "invalid lifecycle decision fields")
    for key in ("actor", "authorization"):
        identifier(decision[key], key)
    bounded_text(decision["reason"], "decision reason", 600)
    require(entry.proposal is not None, "feedback has no candidate")
    entry_id = entry.event["id"]
    change = learning_state.latest(db, entry_id)
    require_revision(decision["expected_revision"], change)
    dependencies = change["dependencies"] if change else []
    body = {"action": action, **decision}
    if action == "restore":
        state = lesson_status(db, root, entry, change)
        require(state in {"archived", "review", "revoked", "replaced", "dependency-stale", "duplicate-blocked"}
                or (state is None and learning_state.blocked_by(db, content_fingerprint(entry), entry_id)),
                "only a stopped lesson can be restored")
        review = decision["review"]
        review_candidate(root, entry, review)
        version = enable_lifecycle(db, version)
        check_restore_history(db, entry, review["authorization"], version)
        require(not dependencies or bool(review.get("dependencies")),
                "review must explicitly recheck the tracked dependencies")
        dependencies = review.get("dependencies", [])
        problem = learning_state.dependency_failure(root, dependencies)
        require(problem is None, problem)
        revision = save_decision(db, entry, "active", body, dependencies)
        lesson_seq = publish(db, entry, load_policy(root), revision)
        db.execute("UPDATE learning_changes SET lesson_seq=? WHERE revision=?", (lesson_seq, revision))
        if entry.review is None:
            saved = memory.encode(review)
            db.execute(f"UPDATE {catalog(version)} SET review=?,lesson_seq=? WHERE seq=?",
                       (saved, lesson_seq, entry.seq))
            entry = replace(entry, review=saved, lesson_seq=lesson_seq)
        return result(db, root, entry)

    targets = [(entry, change)]
    related = decision.get("related", [])
    require(isinstance(related, list) and len(related) <= 8, "use up to 8 related lesson references")
    targets.extend(checked_reference(db, item, version) for item in related)
    ids = [target.event["id"] for target, _ in targets]
    require(len(ids) == len(set(ids)), "duplicate related lesson")
    for target, previous in targets:
        state = lesson_status(db, root, target, previous)
        allowed_states = {None, "active", "dependency-stale", "duplicate-blocked"}
        if action == "revoke":
            allowed_states.update({"review", "archived"})
        require(state in allowed_states, f"cannot {action} lesson in state {state}: {target.event['id']}")
    enable_lifecycle(db, version)
    state = "review" if action == "flag" else "revoked"
    for target, previous in targets:
        save_decision(db, target, state, {**body, "affected": ids},
                      previous["dependencies"] if previous else [])
    return result(db, root, entry)


def list_events(db, root, args, version):
    require(1 <= args.limit <= 50 and args.before > 0, "limit must be 1..50 and before must be positive")
    proposal_type = "json_type(body,'$.proposal')"
    if version >= SUPPLEMENT_FORMAT:
        proposal_type = f"coalesce(json_type(supplement, '$.proposal'), {proposal_type})"
    rows = db.execute(select_feedback(version) + f"""
        WHERE seq < ? AND (
          ? = 'all'
          OR (? = 'approved' AND review IS NOT NULL)
          OR (? = 'candidate' AND review IS NULL AND {proposal_type} = 'object')
          OR (? = 'recorded' AND {proposal_type} = 'null'))
        ORDER BY seq DESC LIMIT ?
    """, (args.before, args.status, args.status, args.status, args.status, args.limit))
    return [result(db, root, decode_feedback(row)) for row in rows]


def run(db, root, args):
    version = read_format(db, create=args.action == "record")
    if args.action == "list":
        return list_events(db, root, args, version) if version else []
    require(version, "no learning events for this project")
    if args.action == "upgrade":
        return {"previous_format": version, "format": enable_lifecycle(db, version)}
    if version == LIFECYCLE_FORMAT and args.action not in ("show", "history"):
        version = enable_lifecycle(db, version)
    if args.action == "record":
        return record(db, root, read_json(args.input), version)
    identifier(args.id, "event ID")
    entry = lookup(db, args.id, version)
    if args.action == "propose":
        return propose(db, root, entry, read_json(args.input), version)
    if args.action in {"approve", "flag", "revoke", "restore"}:
        require(db.execute("SELECT dirty FROM integrity_flag").fetchone() == (0,), "head index changed: rebuild")
        data = read_json(args.input)
        if args.action == "approve":
            return approve(db, root, entry, data, load_policy(root), version)
        return decide(db, root, entry, args.action, data, version)
    if args.action == "history":
        require(1 <= args.limit <= 50 and args.before > 0, "limit must be 1..50 and before must be positive")
        return learning_state.history(db, args.id, args.before, args.limit)
    return {**result(db, root, entry), "event": entry.event, "feedback_sha256": entry.feedback_sha256,
            "supplement": entry.supplement, "review": json.loads(entry.review) if entry.review else None,
            "lifecycle": learning_state.latest(db, args.id)}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("project", type=Path)
    sub = parser.add_subparsers(dest="action", required=True)
    sub.add_parser("record").add_argument("input", type=Path)
    sub.add_parser("upgrade")
    sub.add_parser("show").add_argument("id")
    for name in ("propose", "approve", "flag", "revoke", "restore"):
        command = sub.add_parser(name)
        command.add_argument("id")
        command.add_argument("input", type=Path)
    listing = sub.add_parser("list")
    listing.add_argument("--status", choices=("all", "candidate", "recorded", "approved"), default="all")
    listing.add_argument("--limit", type=int, default=10)
    listing.add_argument("--before", type=int, default=2**63-1)
    history = sub.add_parser("history")
    history.add_argument("id")
    history.add_argument("--limit", type=int, default=10)
    history.add_argument("--before", type=int, default=2**63-1)
    args = parser.parse_args()
    try:
        root = args.project.resolve(strict=True)
        journal = root / ".ai" / "memory.sqlite"
        policy = journal.with_name("policy.json")
        require(journal.resolve().is_relative_to(root) and policy.resolve().is_relative_to(root)
                and journal.is_file(),
                "initialize .ai/memory.sqlite inside the project first")
        write = args.action not in ("list", "show", "history")
        mode = "rw" if write else "ro"
        with closing(sqlite3.connect(journal.as_uri() + "?mode=" + mode, uri=True, timeout=10)) as db, db:
            db.execute("PRAGMA foreign_keys=ON")
            db.execute("BEGIN IMMEDIATE" if write else "BEGIN")
            answer = run(db, root, args)
        print(memory.encode(answer))
    except (OSError, ValueError, KeyError, TypeError, sqlite3.Error) as error:
        parser.exit(1, f"learning: {error}\n")


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    main()
