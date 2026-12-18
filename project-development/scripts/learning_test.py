"""Exercise feedback retention, evidence review, and project isolation via the CLIs."""
import json
import sqlite3
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor
from contextlib import closing
from pathlib import Path

import memory
from execution_check import file_digest

HERE = Path(__file__).resolve().parent


def call(script, *args, error=None):
    run = subprocess.run([sys.executable, "-B", HERE / script, *args],
                         capture_output=True, encoding="utf8")
    if error is not None:
        assert run.returncode == 1 and error in run.stderr, run
        return
    assert run.returncode == 0, run
    return json.loads(run.stdout)


def write(path, value):
    path.write_text(memory.encode(value), encoding="utf8")
    return path


def exercise(root):
    a, b = root / "a", root / "b"
    for project in (a, b):
        call("memory.py", project / ".ai", "init")
        call("memory.py", project / ".ai", "put", memory.POLICY.with_name("task.json"))
    name = "export-v1"
    pack = call("memory.py", a / ".ai", "checkpoint", name)
    assert call("learning.py", a, "list") == []
    index = HERE.parent / "assets" / "learning"
    example = memory.load(index / "feedback.json")
    feedback = a / "event.json"
    key = example["id"]
    write(feedback, example)
    with ThreadPoolExecutor(max_workers=2) as pool:
        calls = [pool.submit(call, "learning.py", a, "record", feedback) for _ in range(2)]
        created, retry = (run.result() for run in calls)
    assert created == retry and created["status"] == "candidate"
    assert len(call("learning.py", a, "list", "--status", "candidate")) == 1
    altered = a / "altered.json"
    call("learning.py", a, "record", write(altered, dict(example, observation="changed")),
         error="different contents")
    call("learning.py", a, "record", write(altered, dict(example, id="different")),
         error="source already registered")
    call("learning.py", a, "record", write(altered, dict(example, kind="temporary")),
         error="only project correction")
    call("learning.py", a, "record", write(altered, dict(example, user="private")),
         error="invalid shared feedback fields")
    call("learning.py", a, "record", write(altered, dict(example, kind="preference")),
         error="only project correction")
    feedback_only = dict(example, id="follow-up", source="second", proposal=None)
    assert call("learning.py", a, "record", write(altered, feedback_only))["status"] == "recorded"
    assert len(call("learning.py", a, "list", "--status", "recorded")) == 1
    assert call("learning.py", a, "list", "--before", "2") == [created]
    assert call("learning.py", b, "list") == []
    call("learning.py", b, "show", key, error="no learning events")
    assert call("memory.py", a / ".ai", "recover", name) == pack
    before = a / "before.jsonl"
    call("memory.py", a / ".ai", "export", name, before)
    assert "learning." + key not in before.read_text(encoding="utf8")
    evidence = a / "outcome.json"
    write(evidence, {"rows_expected": 4, "rows_written": 4, "version": "v2"})
    item = {"kind": "independent-check", "producer": "runner", "file": evidence.name,
            "sha256": file_digest(evidence)}
    review = dict(memory.load(index / "review.json"), candidate_sha256=created["sha256"], evidence=[item])
    path = a / "review.json"

    def approve(value, error=None):
        return call("learning.py", a, "approve", key, write(path, value), error=error)

    approve(dict(review, evidence=[]), error="reviewed evidence")
    approve(dict(review, candidate_sha256="a" * 64), error="different candidate")
    approve(dict(review, reviewer=example["submitted_by"]), error="reviewer must be independent")
    approve(dict(review, evidence=[dict(item, producer=example["submitted_by"])]),
            error="producer must be independent")
    approve(dict(review, evidence=[dict(item, file="../other")]), error="project-relative")
    approve(dict(review, evidence=[dict(item, sha256="a" * 64)]), error="changed or empty")
    approve(dict(review, evidence=[item, item]), error="duplicate evidence")
    call("learning.py", a, "approve", feedback_only["id"], path, error="no candidate")
    assert call("memory.py", a / ".ai", "recover", name) == pack
    # A failing publication must leave the candidate unchanged, even after inserting a lesson.
    store = a / ".ai" / "memory.sqlite"
    trigger = "CREATE TRIGGER simulate_error BEFORE UPDATE ON learning_events BEGIN SELECT RAISE(ABORT,'interrupted'); END"
    with closing(sqlite3.connect(store)) as db, db:
        db.execute(trigger)
    approve(review, error="interrupted")
    assert call("memory.py", a / ".ai", "recover", name) == pack
    assert call("learning.py", a, "show", key)["status"] == "candidate"
    with closing(sqlite3.connect(store)) as db, db:
        db.execute("DROP TRIGGER simulate_error")
    published = approve(review)
    assert published["status"] == "approved" and approve(review) == published
    assert call("learning.py", a, "show", key)["review"] == review
    assert call("learning.py", a, "list", "--status", "approved") == [published]
    assert call("learning.py", a, "list", "--status", "candidate") == []
    call("memory.py", a / ".ai", "recover", name, error="stale checkpoint")
    built = call("memory.py", a / ".ai", "checkpoint", name)
    assert all(built[field] == pack[field] for field in ("core", "task", "required"))
    assert [entry["kind"] for entry in built["optional"]] == ["lesson"]
    assert published["lesson_status"] == "active"
    assert built == call("memory.py", a / ".ai", "recover", name)
    assert call("memory.py", b / ".ai", "build", name)["optional"] == []
    after = a / "after.jsonl"
    call("memory.py", a / ".ai", "export", name, after)
    assert "learning." + key in after.read_text(encoding="utf8")
    state = dict(built["task"], version="v3")
    with closing(sqlite3.connect(store)) as db, db:
        current = db.execute("SELECT seq FROM heads WHERE kind='task'").fetchone()[0]
        memory.save(db, state, memory.load(a / ".ai" / "policy.json"), current)
    assert call("memory.py", a / ".ai", "build", name)["optional"] == []


def legacy_write(store, record):
    fields = tuple(record[key] for key in ("scope", "kind", "name", "status"))
    with closing(sqlite3.connect(store)) as db, db:
        seq = db.execute("INSERT INTO events VALUES(NULL,?,?,?,?,?,?,?)",
                         ("2026-01", *fields, memory.encode(record), memory.digest(record))).lastrowid
        db.execute("INSERT OR REPLACE INTO heads VALUES(?,?,?,?,?)", (*fields, seq))
        db.execute("UPDATE integrity_flag SET dirty=0")
    return seq


def approval_boundary(project):
    folder = project / ".ai"
    store = folder / "memory.sqlite"
    call("memory.py", folder, "init")
    task = memory.POLICY.with_name("task.json")
    call("memory.py", folder, "put", task)
    task_id = memory.load(task)["name"]
    assets = HERE.parent / "assets" / "learning"
    feedback = memory.load(assets / "feedback.json")
    key = feedback["id"]
    proposal = feedback["proposal"]
    forged = {"kind": "lesson", "status": "active", "name": "learning." + key,
              "scope": proposal["scope"], "version": proposal["version"],
              "source": "manual", "summary": "unreviewed"}
    draft = write(project / "lesson.json", forged)
    ordinary = dict(forged, name="ordinary-lesson")
    call("memory.py", folder, "put", write(project / "ordinary.json", ordinary))
    call("memory.py", folder, "put", draft, error="reserved learning lesson")

    # Simulate a database written by a version that did not reserve learning names.
    preempted = legacy_write(store, forged)
    for i in range(8):
        legacy_write(store, dict(forged, name=f"learning.unlinked-{i}"))
    assert call("memory.py", folder, "build", task_id)["optional"] == [ordinary]
    found = call("memory.py", folder, "search", "export", "lesson", "--limit", "1")
    assert [row["record"] for row in found] == [ordinary]
    historical = call("memory.py", folder, "search", "export", "lesson", "--period", "2026-01")
    assert len(historical) == 9 and {row["seq"] for row in historical if row["record"] == forged} == {preempted}
    with closing(sqlite3.connect(store)) as db, db:
        db.execute("DROP INDEX optional_version")
    assert call("memory.py", folder, "build", task_id)["optional"] == [ordinary]
    call("memory.py", folder, "optimize")

    candidate = call("learning.py", project, "record", write(project / "feedback.json", feedback))
    evidence = write(project / "outcome.json", {"rows_written": 4})
    review = dict(memory.load(assets / "review.json"), candidate_sha256=candidate["sha256"], evidence=[
        {"kind": "independent-check", "producer": "runner", "file": evidence.name,
         "sha256": file_digest(evidence)}])
    review_path = write(project / "review.json", review)
    call("memory.py", folder, "put", draft, "--expected", str(preempted), error="reserved learning lesson")
    before = project / "before.jsonl"
    call("memory.py", folder, "export", task_id, before)
    assert [row for row in map(json.loads, before.read_text(encoding="utf8").splitlines())
            if row.get("kind") == "lesson"] == [ordinary]
    published = call("learning.py", project, "approve", key, review_path)
    approved_seq = published["lesson_seq"]
    assert published["lesson_status"] == "active" and approved_seq > preempted
    assert call("memory.py", folder, "get", str(preempted)) == forged
    approved = call("memory.py", folder, "get", str(approved_seq))
    assert call("memory.py", folder, "checkpoint", task_id)["optional"] == [approved, ordinary]
    call("memory.py", folder, "put", draft, "--expected", str(approved_seq), error="reserved learning lesson")
    archived = call("memory.py", folder, "archive", str(approved_seq))["seq"]
    call("memory.py", folder, "put", draft, "--expected", str(archived), error="reserved learning lesson")
    call("memory.py", folder, "recover", task_id, error="stale checkpoint")
    assert call("memory.py", folder, "build", task_id)["optional"] == [ordinary]
    approval = call("learning.py", project, "approve", key, review_path)
    assert approval["status"] == "approved" and approval["lesson_status"] == "archived"

    legacy_write(store, forged)
    looked_up = call("learning.py", project, "show", key)
    assert looked_up["lesson_seq"] == approved_seq and looked_up["lesson_status"] == "quarantined"
    assert call("memory.py", folder, "build", task_id)["optional"] == [ordinary]
    found = call("memory.py", folder, "search", "export", "lesson")
    assert [row["record"] for row in found] == [ordinary]
    after = project / "after.jsonl"
    call("memory.py", folder, "export", task_id, after)
    assert before.read_bytes() == after.read_bytes()


def supplemental_proposal(project):
    folder = project / ".ai"
    store = folder / "memory.sqlite"
    call("memory.py", folder, "init")
    call("memory.py", folder, "put", memory.POLICY.with_name("task.json"))
    assets = HERE.parent / "assets" / "learning"
    feedback = memory.load(assets / "feedback.json")
    original = dict(feedback, proposal=None)
    key = original["id"]
    supplement = memory.load(assets / "supplement.json")
    oversized = {"scope": '"' * 360, "version": "\\" * 360, "lesson": '"' * 600,
                 "applies_when": "\\" * 600, "counterexample": '"\\' * 300}
    direct = project / "feedback.json"
    call("learning.py", project, "record", write(direct, dict(original, proposal=oversized)),
         error="record too large")
    assert call("learning.py", project, "list") == []
    recorded = call("learning.py", project, "record", write(direct, original))
    before = call("learning.py", project, "show", key)
    submission = project / "supplement.json"
    call("learning.py", project, "propose", key, write(submission, dict(supplement, proposal=oversized)),
         error="record too large")
    assert call("learning.py", project, "show", key) == before
    with closing(sqlite3.connect(store)) as db:
        assert db.execute("SELECT version FROM learning_format").fetchall() == [(1,)]
    write(submission, supplement)
    with ThreadPoolExecutor(max_workers=2) as pool:
        runs = [pool.submit(call, "learning.py", project, "propose", key, submission) for _ in range(2)]
        candidate, retry = (run.result() for run in runs)
    assert candidate == retry and candidate["status"] == "candidate" and candidate["seq"] == recorded["seq"]
    assert candidate["sha256"] != recorded["sha256"]
    current = call("learning.py", project, "show", key)
    assert current["event"] == original and current["supplement"] == supplement
    assert current["feedback_sha256"] == recorded["sha256"]
    assert call("learning.py", project, "record", direct) == candidate
    assert call("learning.py", project, "list", "--status", "recorded") == []
    assert call("learning.py", project, "list", "--status", "candidate") == [candidate]
    changed = write(project / "changed.json", dict(supplement, authorization="D10"))
    call("learning.py", project, "propose", key, changed, error="different supplemental proposal")
    assert call("memory.py", folder, "build", "export-v1")["optional"] == []

    evidence = write(project / "outcome.json", {"rows_written": 4})
    item = {"kind": "independent-check", "producer": "runner", "file": evidence.name,
            "sha256": file_digest(evidence)}
    review = dict(memory.load(assets / "review.json"), candidate_sha256=candidate["sha256"], evidence=[item])
    review_file = project / "review.json"
    call("learning.py", project, "approve", key,
         write(review_file, dict(review, candidate_sha256=recorded["sha256"])), error="different candidate")
    call("learning.py", project, "approve", key,
         write(review_file, dict(review, reviewer=supplement["submitted_by"].upper())), error="independent")
    call("learning.py", project, "approve", key,
         write(review_file, dict(review, evidence=[dict(item, producer=supplement["submitted_by"])])),
         error="independent")
    config = folder / "policy.json"
    policy = memory.load(config)
    write(config, dict(policy, record_bytes=1))
    call("learning.py", project, "approve", key, write(review_file, review), error="record too large")
    assert call("learning.py", project, "list", "--status", "candidate") == [candidate]
    write(config, policy)
    published = call("learning.py", project, "approve", key, review_file)
    assert published["status"] == "approved"
    assert call("learning.py", project, "propose", key, submission) == published
    pack = call("memory.py", folder, "build", "export-v1")
    assert [lesson["summary"].splitlines()[0] for lesson in pack["optional"]] == [supplement["proposal"]["lesson"]]
    assert call("learning.py", project, "upgrade") == {"previous_format": 2, "format": 4}
    assert call("learning.py", project, "propose", key, submission) == published
    assert call("learning.py", project, "show", key)["supplement"] == supplement
    assert call("memory.py", folder, "build", "export-v1") == pack


def upgrade_existing_lifecycle(project, key):
    journal = project / ".ai" / "memory.sqlite"
    with closing(sqlite3.connect(journal)) as db, db:
        # Recreate the original v12 layout with real approvals and decisions.
        db.execute("ALTER TABLE learning_publications RENAME TO learning_events")
        db.execute("UPDATE learning_format SET version=3")
        db.execute("""CREATE TRIGGER fail_upgrade BEFORE UPDATE ON learning_format
                      BEGIN SELECT RAISE(ABORT,'upgrade interrupted'); END""")
    before = call("learning.py", project, "show", key)
    history = call("learning.py", project, "history", key)
    call("learning.py", project, "upgrade", error="upgrade interrupted")
    with closing(sqlite3.connect(journal)) as db, db:
        assert db.execute("SELECT version FROM learning_format").fetchall() == [(3,)]
        assert db.execute("SELECT count(*) FROM learning_events").fetchone()[0] > 0
        db.execute("DROP TRIGGER fail_upgrade")
    assert call("learning.py", project, "show", key) == before
    with ThreadPoolExecutor(max_workers=2) as pool:
        upgrades = [pool.submit(call, "learning.py", project, "upgrade") for _ in range(2)]
        results = [job.result() for job in upgrades]
    assert sorted(result["previous_format"] for result in results) == [3, 4]
    assert all(result["format"] == 4 for result in results)
    with closing(sqlite3.connect(journal)) as db:
        # The v11 reader requires this exact table before it will select learning.*.
        assert not db.execute("SELECT 1 FROM sqlite_master WHERE name='learning_events'").fetchone()
        assert db.execute("PRAGMA foreign_key_check").fetchall() == []
    assert call("learning.py", project, "show", key) == before
    assert call("learning.py", project, "history", key) == history


def lifecycle(project):
    folder = project / ".ai"
    journal = folder / "memory.sqlite"
    task = "export-v1"
    call("memory.py", folder, "init")
    call("memory.py", folder, "put", memory.POLICY.with_name("task.json"))
    assets = HERE.parent / "assets" / "learning"
    feedback = memory.load(assets / "feedback.json")
    review = memory.load(assets / "review.json")
    dependency = project / "format.json"
    evidence = write(project / "outcome.json", {"verified_rows": 4})
    review["evidence"][0].update(file=evidence.name, sha256=file_digest(evidence))

    def learn(action, *args, error=None):
        return call("learning.py", project, action, *args, error=error)

    def record(key, lesson):
        event = dict(feedback, id=key, source=key, proposal=dict(feedback["proposal"], lesson=lesson))
        candidate = learn("record", write(project / "event.json", event))
        return dict(review, candidate_sha256=candidate["sha256"], authorization=f"approve-{key}")

    def change(action, key, data, error=None):
        return learn(action, key, write(project / "decision.json", data), error=error)

    def decision(publication, **fields):
        return {"expected_revision": publication["lifecycle_revision"], "authorization": "decision-1",
                "actor": "maintainer", "reason": "Observed conflicting output", **fields}

    def ref(publication):
        return {"id": publication["id"], "expected_revision": publication["lifecycle_revision"]}

    def pack(*keys):
        lessons = call("memory.py", folder, "build", task)["optional"]
        assert {row["name"] for row in lessons} == {f"learning.{key}" for key in keys}, lessons

    write(dependency, {"format": "original"})
    dependencies = [{"file": dependency.name, "sha256": file_digest(dependency)}]
    first_review = dict(record("first", "First lesson"), dependencies=dependencies)
    first = change("approve", "first", first_review)
    assert first["lesson_seq"] == first["current_lesson_seq"]
    call("memory.py", folder, "checkpoint", task)
    write(dependency, {"format": "changed"})
    assert learn("show", "first")["lesson_status"] == "dependency-stale"
    pack()
    with closing(sqlite3.connect(journal)) as db, db:
        db.execute("DROP INDEX optional_version")
    pack()
    call("memory.py", folder, "optimize")
    run_export = project / "stale.jsonl"
    call("memory.py", folder, "export", task, run_export)
    assert "learning.first" not in run_export.read_text(encoding="utf8")
    assert call("memory.py", folder, "search", "export", "lesson") == []
    call("memory.py", folder, "recover", task, error="stale checkpoint")
    dependency.unlink()
    pack()
    write(dependency, {"format": "original"})
    pack("first")

    identical = change("approve", "copy", record("copy", "First lesson"))
    conflicting = change("approve", "conflict", record("conflict", "Conflicting lesson"))
    paused = change("flag", "first", decision(first, related=[ref(conflicting)]))
    assert learn("show", "conflict")["lesson_status"] == paused["lesson_status"] == "review"
    assert learn("show", identical["id"])["lesson_status"] == "duplicate-blocked"
    pack()
    change("revoke", "first", decision(first), error="revision changed")
    revoked = change("revoke", "first", decision(paused))
    upgrade_existing_lifecycle(project, "first")
    pack()
    assert change("approve", "first", first_review)["lesson_status"] == "revoked"
    change("approve", "retry", record("retry", "First lesson"), error="identical lesson")
    restore_review = dict(first_review, authorization="restore-first")
    change("restore", "first", decision(revoked, review=first_review), error="new review authorization")
    restored = change("restore", "first", decision(revoked, review=restore_review))
    assert restored["lesson_seq"] == first["lesson_seq"] < restored["current_lesson_seq"]
    assert learn("show", "first")["review"] == first_review
    pack("first")
    paused_again = change("flag", "first", decision(restored))
    change("restore", "first", decision(paused_again, review=restore_review), error="new review authorization")

    second_review = dict(record("second", "Second lesson"), replaces=ref(paused_again))
    with closing(sqlite3.connect(journal)) as db, db:
        db.execute("""CREATE TRIGGER simulated BEFORE UPDATE OF review ON learning_publications
                      BEGIN SELECT RAISE(ABORT,'interrupted'); END""")
    change("approve", "second", second_review, error="interrupted")
    assert learn("show", "first")["lifecycle_revision"] == paused_again["lifecycle_revision"]
    assert learn("show", "second")["status"] == "candidate"
    with closing(sqlite3.connect(journal)) as db, db:
        db.execute("DROP TRIGGER simulated")
    second = change("approve", "second", second_review)
    third = change("approve", "third", dict(record("third", "Third lesson"), replaces=ref(second)))
    pack("third")
    replaced = learn("show", "first")
    again = decision(replaced, review=dict(restore_review, authorization="restore-first-again"))
    change("restore", "first", again, error="pause or withdraw related lesson third")
    change("revoke", "third", decision(third))
    second_restore = change("restore", "first", again)
    pack("first")
    assert [item["action"] for item in learn("history", "first")] == [
        "restore", "replace", "flag", "restore", "revoke", "flag", "approve"]
    assert learn("history", "first", "--before", str(second_restore["lifecycle_revision"]), "--limit", "1")[0][
        "state"] == "replaced"


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory)
        exercise(root)
        approval_boundary(root / "approval-boundary")
        supplemental_proposal(root / "supplemental-proposal")
        lifecycle(root / "lifecycle")
    print("learning feedback, capacity, approval, dependency and lifecycle exercises passed")
