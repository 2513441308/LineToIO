"""Replay a reviewed plan in temporary storage. All verification results are synthetic."""
import argparse
import hashlib
import json
import sqlite3
from contextlib import closing
from pathlib import Path
from tempfile import TemporaryDirectory
from types import SimpleNamespace

import ledger


def rejected(call, reason):
    try:
        call()
    except ledger.Gap as error:
        if reason not in str(error):
            raise
        return
    raise AssertionError("expected rejection: " + reason)


def replay(path, folder):
    plan = ledger.read_json(path)
    ledger.require("repairs" not in plan and plan.get("kind") != "repair",
                   "synthetic replay requires a general plan; run repair_test.py for repair checks")
    parts = ledger.source_pages(plan, path.parent)
    links, order = ledger.graph(plan, path.parent)
    plan["outcomes"] = {key: {"steps": ["read " + key], "environment": "simulation",
                              "mode": "sha256", "expected": hashlib.sha256(key.encode()).hexdigest()}
                        for key in [*order, "GLOBAL"]}
    database = folder / "replay.db"
    db = sqlite3.connect(database)
    with db:
        ledger.start(db, plan, len(parts))
    db.close()

    def run(action, **options):
        connection = sqlite3.connect(database)
        try:
            with connection:
                args = SimpleNamespace(action=action, **options)
                return ledger.advance(connection, args, plan, parts, links, order)
        finally:
            connection.close()

    result = run("next")
    rejected(lambda: run("finish"), "unread")
    restored = bytearray()
    for index, (source, part) in enumerate(parts, 1):
        if result != run("next") or result["page"] != index or result["text"] != part:
            raise AssertionError("resume mismatch")
        restored.extend(part.encode())
        result = run("ack", token=result["token"], note=f"byte replay {index}")
    original = b"".join((path.parent / item["path"]).read_bytes() for item in plan["sources"])
    if restored != original:
        raise AssertionError("source mismatch")

    run("mark", id=order[0], state="BLOCKED", note="permission denied: repeat original action")
    resumed = run("resume", offset=0)
    assert resumed["corrections"][0][2] == "BLOCKED"
    rejected(lambda: run("mark", id=order[0], state="VERIFIED", note="skip"), "reopen")
    run("feedback", id=order[0], note="still fails")
    assert run("resume", offset=0)["counts"]["BLOCKED"] == 1
    run("mark", id=order[0], state="REOPENED", note="permission restored; replay original steps")
    for key in order:
        rejected(lambda: run("finish"), "open tasks")
        result = run("mark", id=key, state="VERIFIED", note="simulated local evidence")
    candidate = hashlib.sha256(original).hexdigest()
    results = {}
    report = folder / "report.json"
    for i, key in enumerate([*order, "GLOBAL"]):
        artifact = folder / f"evidence-{i}.txt"
        artifact.write_bytes(key.encode())
        observation = folder / f"observation-{i}.json"
        observation.write_text(json.dumps(dict(id=key, candidate=candidate, review=result["review"],
            steps=["read " + key], environment="simulation", status="observed", output=artifact.name,
            output_sha256=hashlib.sha256(artifact.read_bytes()).hexdigest())), encoding="utf8")
        results[key] = {"passed": True, "checked": 1, "exit_code": 0, "artifact": observation.name,
                        "sha256": hashlib.sha256(observation.read_bytes()).hexdigest()}
    data = {"baseline": result["baseline"], "review": result["review"],
            "candidate": candidate, "results": results}
    report.write_text(json.dumps(data), encoding="utf8")

    def finish():
        return run("finish", report=report, candidate=candidate)

    if finish()["status"] != "COMPLETED":
        raise AssertionError("complete report rejected")
    with closing(sqlite3.connect(database)) as check, check:
        check.execute("UPDATE readings SET page=? WHERE page=1", (len(parts) + 1,))
    rejected(finish, "missing page records")
    with closing(sqlite3.connect(database)) as check, check:
        check.execute("UPDATE readings SET page=1 WHERE page=?", (len(parts) + 1,))
    run("feedback", id=order[-1], note="new observation")
    rejected(finish, "open tasks")
    with closing(sqlite3.connect(database)) as check, check:
        check.execute("UPDATE work SET state='VERIFIED' WHERE id=?", (order[-1],))
    rejected(finish, "work differs from history")
    with closing(sqlite3.connect(database)) as check, check:
        check.execute("UPDATE work SET state='REOPENED' WHERE id=?", (order[-1],))
    run("mark", id=order[-1], state="VERIFIED", note="simulated recheck")
    rejected(finish, "stale scope")
    print(f"Simulation passed: {len(order)} tasks, {len(parts)} pages, {len(original)} bytes")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("plan", type=Path)
    with TemporaryDirectory() as temp:
        replay(parser.parse_args().plan, Path(temp))
