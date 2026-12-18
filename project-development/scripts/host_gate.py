"""Trusted host checks for a single Git task. Keep audit files outside the candidate."""
import argparse
import hashlib
import json
import sqlite3
import subprocess
import sys
from contextlib import closing
from pathlib import Path
from types import SimpleNamespace

import ledger
import skill_identity
from execution_check import (Gap, check_path, check_plan, check_report, evidence_path,
                             file_digest, filled, git, read_json, require, snapshot)


def load_rules(repo, rules, deliver, *, session, baseline_sha256):
    """Deliver exact rule bytes to the active host context and return acknowledged digests."""
    root = Path(repo).resolve(strict=True)
    require(filled(session) and filled(baseline_sha256), "rules: supply session and baseline")
    installed = skill_identity.identity(skill_identity.ROOT)
    entry = skill_identity.ROOT / "SKILL.md"
    require(deliver(str(entry), entry.read_bytes()) is True, "rules: delivery failed for SKILL.md")
    loaded = {}
    for name in rules:
        path = check_path(root, name, rules)
        content = path.read_bytes()
        digest = hashlib.sha256(content).hexdigest()
        require(content and deliver(name, content) is True, f"rules: delivery failed for {name}")
        require(file_digest(path) == digest, f"rules: changed during delivery: {name}")
        loaded[name] = digest
    require(skill_identity.identity(skill_identity.ROOT) == installed, "rules: skill changed during delivery")
    return {"session": session, "repo": str(root), "files": loaded,
            "skill": installed, "baseline_sha256": baseline_sha256}


def check_context(audit, session, action):
    baseline = evidence_path(audit, "baseline.json")
    plan = read_json(baseline)
    state = read_json(evidence_path(audit, "state.json"))
    require(filled(session) and state.get("session") == session, "recover: wrong session")
    require(state.get("baseline_sha256") == file_digest(baseline), "confirm: changed baseline")
    check_plan(plan, state, "finish" if action == "commit" else action)
    repo = Path(plan["repo"])
    require(repo.is_absolute(), "scope: use an absolute repository path")
    repo = repo.resolve(strict=True)
    require(not audit.is_relative_to(repo), "scope: keep audit files outside the repository")
    rules = plan["rules"]
    require(isinstance(rules, list) and rules and all(map(filled, rules)), "rules: missing required files")
    loaded = state.get("loaded", {})
    require(loaded.get("session") == session and loaded.get("repo") == str(repo)
            and loaded.get("baseline_sha256") == state["baseline_sha256"],
            "rules: reload for this session and repository")
    installed = skill_identity.identity(skill_identity.ROOT)
    require(loaded.get("skill") == installed and plan.get("skill") == installed,
            "rules: verify skill copy and reload")
    require(set(loaded.get("files", {})) == set(rules), "rules: reload required set")
    for name in rules:
        path = check_path(repo, name, rules)
        require(path.is_file() and path.stat().st_size and loaded["files"].get(name) == file_digest(path),
                f"rules: reload {name} for this session")
    for stage in state["completed"]:
        receipt = state.get("stages", {}).get(stage)
        require(isinstance(receipt, dict), f"stage: supply evidence for {stage}")
        path = evidence_path(audit, receipt["file"])
        require(path.stat().st_size and file_digest(path) == receipt["sha256"],
                f"stage: recheck evidence for {stage}")
    return repo, plan, state


def check_ledger(audit, plan, candidate, report=None, build=None):
    scope_path = evidence_path(audit, "scope.json")
    require(file_digest(scope_path) == plan["scope_sha256"], "scope: changed ledger plan")
    scope = read_json(scope_path)
    criteria = {key: item["criterion"] for key, item in scope["items"].items()}
    require(criteria == plan["requirements"], "scope: ledger requirements differ")
    for field in ("repairs", "outcomes", "kind"):
        if field in plan:
            require(ledger.fingerprint(plan[field]) == ledger.fingerprint(scope.get(field)),
                    f"scope: inconsistent {field}")
    parts = ledger.source_pages(scope, audit)
    links, order = ledger.graph(scope, audit)
    database = evidence_path(audit, "work.db")
    args = SimpleNamespace(action="finish" if report else "next", candidate=candidate,
                           report=report, build=build)
    with closing(sqlite3.connect(database.as_uri() + "?mode=ro", uri=True)) as db:
        db.execute("BEGIN")
        result = ledger.advance(db, args, scope, parts, links, order)
    require("token" not in result, "recover: unread source pages")
    if report:
        require(result["status"] == "COMPLETED", "verify: incomplete ledger")


def gate(audit, session, action, targets=(), *, repository=None):
    audit = Path(audit).resolve(strict=True)
    repo, plan, state = check_context(audit, session, action)
    if repository is not None:
        require(Path(repository).resolve(strict=True) == repo, "scope: wrong repository")
    require(bool(targets) == (action == "write"), "scope: supply actual targets only for writes")
    candidate = snapshot(repo, plan, list(targets))
    if "scope_sha256" in plan and action in ("write", "verify"):
        check_ledger(audit, plan, candidate)
    if action in ("finish", "commit"):
        if action == "commit":
            require(Path.cwd().resolve() == repo, "scope: commit from the approved repository")
            require(not git(repo, "diff", "--name-only", "-z") and
                    not git(repo, "ls-files", "--others", "--exclude-standard", "-z"),
                    "verify: review and stage the exact tested files")
        report = evidence_path(audit, "report.json")
        require(state.get("report_sha256") == file_digest(report), "verify: untrusted report")
        build = None
        if "build_sha256" in state:
            build = evidence_path(audit, "build.json")
            require(state["build_sha256"] == file_digest(build), "verify: changed build manifest")
        if "scope_sha256" in plan:
            check_ledger(audit, plan, candidate, report, build)
        else:
            check_report(report, candidate, plan["requirements"], plan, build)
        require(candidate == snapshot(repo, plan, []), "verify: candidate changed during review")
    return candidate


def dispatch_write(audit, session, repository, edits, apply):
    """The host owns apply and supplies the exact path-to-content mapping it will execute."""
    pending = dict(edits)
    gate(audit, session, "write", pending.keys(), repository=repository)
    return apply(pending)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("audit", type=Path)
    parser.add_argument("action", choices=("write", "verify", "finish", "commit"))
    parser.add_argument("--session", required=True)
    parser.add_argument("--target", action="append", default=[])
    args = parser.parse_args()
    try:
        candidate = gate(args.audit, args.session, args.action, args.target)
    except (Gap, OSError, ValueError, TypeError, KeyError, AttributeError, IndexError,
            RuntimeError, sqlite3.Error, subprocess.CalledProcessError) as error:
        parser.exit(1, f"blocked: {error}\n")
    print(json.dumps({"action": args.action, "candidate": candidate}))


if __name__ == "__main__":
    sys.exit(main())
