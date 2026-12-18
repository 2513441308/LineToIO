"""Exercise the real dispatch boundary and Git pre-commit in a disposable repository."""
import hashlib
import json
import shutil
import sqlite3
import subprocess
import sys
from contextlib import closing
from pathlib import Path
from tempfile import TemporaryDirectory
from types import SimpleNamespace
from unittest.mock import patch

import ledger
import skill_identity
from execution_check import Gap, file_digest, git
from host_gate import dispatch_write, gate, load_rules

ROOT = Path(__file__).resolve().parents[1]


def save(path, data):
    path.write_text(json.dumps(data), encoding="utf8")
    return file_digest(path)


def reject(operation, reason):
    try:
        operation()
    except Gap as error:
        assert reason in str(error), error
    else:
        raise AssertionError(f"expected rejection: {reason}")


def exercise(folder):
    assert skill_identity.ROOT == folder / "adapter" and skill_identity.ROOT != ROOT
    repo = folder / "project"
    audit = folder / "host records"
    repo.mkdir()
    audit.mkdir()
    git(repo, "init", "-q")
    rule = repo / "rules.md"
    rule.write_text("Confirm before writing.", encoding="utf8")
    git(repo, "add", "rules.md")
    identity = ["-c", "user.name=Fixture", "-c", "user.email=fixture@example.invalid",
                "-c", "commit.gpgSign=false"]
    git(repo, *identity, "-c", "core.hooksPath=" + audit.as_posix(), "commit", "-qm", "initial")
    head = git(repo, "rev-parse", "HEAD").decode().strip()
    plan = {"task": "example", "repo": str(repo), "base": head, "request": "Write result",
            "skill": skill_identity.identity(skill_identity.ROOT),
            "rules": ["rules.md"], "paths": ["result.txt"], "requirements": {"R1": "exact result"},
            "confirmation": ""}
    state = {"task": plan["task"], "requirements": plan["requirements"], "session": "s1",
             "open": [], "completed": [], "stages": {}, "loaded": {}}
    baseline = audit / "baseline.json"
    current = audit / "state.json"

    def confirm():
        state["baseline_sha256"] = save(baseline, plan)
        save(current, state)

    def complete(stage):
        evidence = audit / (stage + ".txt")
        evidence.write_text("reviewed " + stage, encoding="utf8")
        state["stages"][stage] = {"file": evidence.name, "sha256": file_digest(evidence)}
        state["completed"].append(stage)
        save(current, state)

    output = repo / "result.txt"

    def apply(edits):
        for name, value in edits.items():
            (repo / name).write_bytes(value)

    def write():
        dispatch_write(audit, "s1", repo, {"result.txt": b"ok"}, apply)

    confirm()
    reject(write, "missing decision")
    plan["confirmation"] = "D1"
    confirm()
    reject(write, "stage")
    complete("investigate")
    complete("design")
    reject(write, "reload")

    def deliver(name, raw):
        path = skill_identity.ROOT / "SKILL.md" if name != rule.name else rule
        return name in (str(path), rule.name) and raw == path.read_bytes()

    def load(callback):
        return load_rules(repo, plan["rules"], callback, session="s1", baseline_sha256=state["baseline_sha256"])

    reject(lambda: load(lambda name, raw: False), "delivery failed")
    state["loaded"] = load(deliver)
    save(current, dict(state, session="s2"))
    reject(lambda: dispatch_write(audit, "s2", repo, {"result.txt": b"ok"}, apply), "reload")
    save(current, dict(state, loaded=state["loaded"]["files"]))
    reject(write, "reload")
    version = skill_identity.ROOT / "VERSION"
    original = version.read_bytes()
    version.write_bytes(b"old")
    save(current, state)
    reject(write, "skill copy")
    version.write_bytes(original)
    save(current, state)
    reject(lambda: dispatch_write(audit, "s2", repo, {"result.txt": b"ok"}, apply), "session")
    reject(lambda: dispatch_write(audit, "s1", repo, {"result.txt": b"ok", "other": b""}, apply),
           "unexpected path")
    assert not output.exists() and not (repo / "other").exists()
    source = audit / "request.md"
    source.write_bytes(b"# Tasks\n|R1|exact result|\n")
    selector = {"heading": "# Tasks", "pattern": "R[0-9]+", "column": 2, "dependency": 0}
    scope = {"approval": "D1", "global_check": "read back", "selector": selector,
             "items": ledger.extract(source, **selector), "page_bytes": 512,
             "sources": [{"path": source.name, "sha256": file_digest(source)}]}
    scope["outcomes"] = {
        "R1": {"steps": ["write result", "read file"], "environment": "workspace",
               "mode": "sha256", "expected": hashlib.sha256(b"ok").hexdigest()},
        "GLOBAL": {"steps": ["read index"], "environment": "git",
                   "mode": "sha256", "expected": hashlib.sha256(b"ok from index").hexdigest()}}
    plan["scope_sha256"] = save(audit / "scope.json", scope)
    confirm()
    reject(write, "reload")
    state["loaded"] = load(deliver)
    save(current, state)
    parts = ledger.source_pages(scope, audit)
    links, order = ledger.graph(scope, audit)
    with closing(sqlite3.connect(audit / "work.db")) as db:
        with db:
            ledger.start(db, scope, len(parts))
        reject(write, "unread source pages")
        assert not output.exists()
        page = ledger.advance(db, SimpleNamespace(action="next"), scope, parts, links, order)
        with db:
            ack = SimpleNamespace(action="ack", token=page["token"], note="Mapped R1")
            ledger.advance(db, ack, scope, parts, links, order)
    write()
    assert output.read_bytes() == b"ok"
    git(repo, "add", "result.txt")
    complete("implement")
    candidate = gate(audit, "s1", "verify")
    complete("verify")
    evidence = audit / "actual.txt"
    evidence.write_bytes(output.read_bytes())
    report = {"candidate": candidate, "results": {"R1": {
        "artifact": evidence.name, "sha256": file_digest(evidence), "checked": 1,
        "passed": evidence.read_bytes() == b"ok", "exit_code": 0}}}
    with closing(sqlite3.connect(audit / "work.db")) as db, db:
        mark = SimpleNamespace(action="mark", id="R1", state="VERIFIED", note="Exact bytes matched")
        summary = ledger.advance(db, mark, scope, parts, links, order)
    report.update(baseline=summary["baseline"], review=summary["review"])
    global_evidence = audit / "global.txt"
    global_evidence.write_bytes(git(repo, "show", ":result.txt") + b" from index")
    report["results"]["GLOBAL"] = {"artifact": global_evidence.name, "sha256": file_digest(global_evidence),
                                   "checked": 1, "passed": global_evidence.read_bytes() == b"ok from index",
                                   "exit_code": 0}
    for key, item in report["results"].items():
        spec = scope["outcomes"][key]
        observation = audit / (key + ".json")
        item["sha256"] = save(observation, dict(id=key, candidate=candidate, review=summary["review"],
            steps=spec["steps"], environment=spec["environment"], status="observed",
            output=item["artifact"], output_sha256=item["sha256"]))
        item["artifact"] = observation.name
    report_path = audit / "report.json"
    state["report_sha256"] = save(report_path, report)
    save(current, state)
    assert gate(audit, "s1", "finish") == candidate

    # Use a private copy so the test never changes executable bits on the installed hook.
    adapter = skill_identity.ROOT
    hooks = adapter / "assets" / "hooks"
    hook = hooks / "pre-commit"
    hook.chmod(0o755)

    def commit():
        return subprocess.run(["git", "-C", str(repo), *identity, "-c", "core.hooksPath=" + hooks.as_posix(),
                               "-c", "workflow.audit=" + audit.as_posix(), "-c", "workflow.session=s1",
                               "-c", "workflow.python=" + Path(sys.executable).as_posix(),
                               "commit", "-qm", "test"], capture_output=True)

    save(report_path, dict(report, results={}))
    blocked = commit()
    assert blocked.returncode and b"untrusted report" in blocked.stderr, blocked
    assert git(repo, "rev-parse", "HEAD").decode().strip() == head
    save(report_path, report)
    evidence.write_bytes(b"changed")
    reject(lambda: gate(audit, "s1", "finish"), "changed observation")
    evidence.write_bytes(b"ok")
    output.write_bytes(b"other")
    reject(lambda: gate(audit, "s1", "finish"), "stale candidate")
    output.write_bytes(b"ok")
    with closing(sqlite3.connect(audit / "work.db")) as db, db:
        ledger.advance(db, SimpleNamespace(action="feedback", id="R1", note="wrong result"),
                       scope, parts, links, order)
    blocked = commit()
    assert blocked.returncode and b"open tasks" in blocked.stderr, blocked
    with closing(sqlite3.connect(audit / "work.db")) as db, db:
        summary = ledger.advance(db, mark, scope, parts, links, order)
    report["review"] = summary["review"]
    state["report_sha256"] = save(report_path, report)
    save(current, state)
    reject(lambda: gate(audit, "s1", "finish"), "stale observation")
    for item in report["results"].values():
        path = audit / item["artifact"]
        data = json.loads(path.read_text(encoding="utf8"))
        data["review"] = summary["review"]
        item["sha256"] = save(path, data)
    state["report_sha256"] = save(report_path, report)
    save(current, state)
    accepted = commit()
    assert accepted.returncode == 0, accepted
    assert git(repo, "show", "HEAD:result.txt") == b"ok"


if __name__ == "__main__":
    with TemporaryDirectory() as directory:
        adapter = shutil.copytree(ROOT, Path(directory) / "adapter", ignore=shutil.ignore_patterns("__pycache__"))
        with patch.object(skill_identity, "ROOT", adapter):
            exercise(Path(directory))
    print("Controlled writes and real Git pre-commit checks passed")
