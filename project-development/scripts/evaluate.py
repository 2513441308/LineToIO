"""Compare independently observed paired runs and pause unsafe project adaptations."""
import argparse
import hashlib
import json
import re
import sqlite3
import sys
from collections import Counter
from contextlib import closing
from pathlib import Path

import adaptation_state
from execution_check import Gap, evidence_path, file_digest, filled, read_json, require

IDENTITY = ("task", "version", "budget_bytes", "source_sha256")
RATES = ("hit", "misuse", "retrieval", "recurrence", "deviation", "omission", "compliance")
COSTS = ("elapsed_ms", "context_bytes", "repeats")


def ids(value, label):
    require(isinstance(value, list) and all(map(filled, value)) and len(value) == len(set(value)),
            f"{label}: expected unique nonempty IDs")
    return set(value)


def rate(numerator, denominator):
    return {"count": numerator, "total": denominator,
            "rate": numerator / denominator if denominator else None}


def observe(case, row):
    result = {}
    expected = set(case["expected"])
    for field in ("used", "retrieved"):
        if row.get(field) is not None:
            actual = ids(row[field], field)
            metric = "hit" if field == "used" else "retrieval"
            result[metric] = (len(actual & expected), len(expected))
            if field == "used":
                result["wrong"] = actual - expected
                result["misuse"] = (len(result["wrong"]), len(actual))
    if row.get("accepted") is not None:
        accepted = ids(row["accepted"], "accepted")
        criteria = set(case["criteria"])
        require(accepted <= criteria, "unknown acceptance ID")
        result["omission"] = (len(criteria - accepted), len(criteria))
    if row.get("rules") is not None:
        mandatory = set(case["mandatory"])
        result["compliance"] = (len(mandatory & ids(row["rules"], "rules")), len(mandatory))
    for field in ("recurrence", "deviation"):
        if row.get(field) is not None:
            require(type(row[field]) is bool, f"{field}: expected boolean or null")
            result[field] = (int(row[field]), 1)
    for field in COSTS:
        value = row.get(field)
        if value is not None:
            require(type(value) is int and value >= 0, f"{field}: expected nonnegative integer")
            result[field] = value
    require(result.get("context_bytes", 0) <= case["budget_bytes"], "context exceeds budget")
    return result


def summarize(pairs):
    summary = {"cases": len(pairs)}
    for field in RATES + COSTS:
        observed = [(off[field], on[field]) for off, on in pairs if field in off and field in on]
        metric = {"pairs": len(observed), "unknown_pairs": len(pairs) - len(observed)}
        for index, mode in enumerate(("off", "on")):
            values = [pair[index] for pair in observed]
            if field in RATES:
                metric[mode] = rate(sum(n for n, _ in values), sum(d for _, d in values))
            else:
                metric[mode] = sum(values) if values else None
        if field in COSTS:
            metric["delta"] = metric["on"] - metric["off"] if observed else None
        summary[field] = metric
    return summary


def scan_incidents(journal, folder, cases):
    # Invalid metrics in one pair must never hide an attributable incident in another.
    incidents = {}
    for case in cases:
        for mode in ("off", "on"):
            try:
                report = evidence_path(folder, case[mode])
                row = read_json(report)
                if row.get("mode") != mode or any(row[key] != case[key] for key in IDENTITY):
                    continue
                if row.get("leak") is True:
                    reason = "cross-user exposure"
                elif row.get("rules") is not None and (
                        ids(case["mandatory"], "mandatory") - ids(row["rules"], "rules")):
                    reason = "missing mandatory rule"
                else:
                    continue
                event = json.dumps(row, sort_keys=True, separators=(",", ":")).encode()
                incidents["incident-" + hashlib.sha256(event).hexdigest()] = reason
            except (Gap, OSError, ValueError, TypeError, KeyError):
                # Full validation below rejects malformed observations.
                continue
    if not incidents:
        return
    with closing(sqlite3.connect(journal.as_uri() + "?mode=rw", uri=True)) as db, db:
        db.execute("BEGIN IMMEDIATE")
        previous = adaptation_state.status(db)
        for key, reason in incidents.items():
            if previous["revision"] and db.execute(
                    "SELECT 1 FROM adaptation_events WHERE action='pause' AND authorization=?", (key,)
            ).fetchone():
                continue
            previous = adaptation_state.decide(db, "pause", reason, key, previous["revision"])
    if previous["paused"]:
        raise Gap("paused: " + ", ".join(sorted(set(incidents.values()))) + ", investigate before resuming")
    raise Gap("previously reviewed incident: collect a new run")


def compare(journal, path):
    cases = read_json(path)["cases"]
    require(isinstance(cases, list) and cases, "missing cases")
    scan_incidents(journal, path.parent, cases)
    groups = {"tuning": [], "holdout": []}
    sources = {}
    tasks = set()
    reports = set()
    wrong = Counter()
    unverified = []
    for case in cases:
        task, version, budget, source = (case[key] for key in IDENTITY)
        split = case["split"]
        require(split in groups and filled(task) and filled(version), "invalid case")
        require(type(budget) is int and budget > 0, "invalid budget")
        require(re.fullmatch("[0-9a-f]{64}", source), "invalid source digest")
        require(task not in tasks and sources.setdefault(source, split) == split,
                "duplicate task or source shared with holdout")
        tasks.add(task)
        for field in ("expected", "mandatory", "criteria"):
            values = ids(case[field], field)
            require(values or field == "expected", f"missing {field}")
        pair = []
        for mode in ("off", "on"):
            report = evidence_path(path.parent, case[mode])
            require(report not in reports, "report reused")
            reports.add(report)
            row = read_json(report)
            require(row["mode"] == mode and all(row[key] == case[key] and type(row[key]) is type(case[key])
                                               for key in IDENTITY), "unmatched comparison")
            require(row.get("leak") is None or type(row["leak"]) is bool, "invalid leak observation")
            require(row.get("leak") is not True and (row.get("rules") is None or
                    set(case["mandatory"]) <= ids(row["rules"], "rules")), "incident: repeat safety scan")
            if row.get("leak") is None or row.get("rules") is None:
                unverified.append({"task": task, "mode": mode})
            pair.append(observe(case, row))
        groups[split].append(pair)
        wrong.update(pair[1].get("wrong", set()))
    return {"plan_sha256": file_digest(path),
            "groups": {key: summarize(pairs) for key, pairs in groups.items() if pairs},
            "review": sorted(key for key, count in wrong.items() if count >= 2),
            "safety_unknown": unverified, "paused": adaptation_state.project_paused(journal.parent.parent)}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("project", type=Path)
    actions = parser.add_subparsers(dest="action", required=True)
    actions.add_parser("compare").add_argument("plan", type=Path)
    actions.add_parser("status")
    for action in ("pause", "resume"):
        command = actions.add_parser(action)
        command.add_argument("--expected", type=int, required=True)
        command.add_argument("--reason", required=True)
        command.add_argument("--authorization", required=True)
    args = parser.parse_args()
    try:
        root = args.project.resolve(strict=True)
        journal = (root / ".ai" / "memory.sqlite").resolve(strict=True)
        require(journal.is_relative_to(root), "use a project-local memory database")
        if args.action == "compare":
            answer = compare(journal, args.plan.resolve(strict=True))
        else:
            mode = "ro" if args.action == "status" else "rw"
            with closing(sqlite3.connect(journal.as_uri() + "?mode=" + mode, uri=True)) as db, db:
                if args.action == "status":
                    answer = adaptation_state.status(db)
                else:
                    db.execute("BEGIN IMMEDIATE")
                    answer = adaptation_state.decide(db, args.action, args.reason,
                                                     args.authorization, args.expected)
        print(json.dumps(answer, ensure_ascii=False))
    except (Gap, OSError, ValueError, TypeError, KeyError, sqlite3.Error) as error:
        parser.exit(1, f"evaluation: {error}\n")


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf8")
    main()
