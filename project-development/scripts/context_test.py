"""Run isolated long-history, recovery and conflict exercises for memory.py."""
import json
import sqlite3
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from time import perf_counter

import memory


def cli(folder, *args, fails=False):
    result = subprocess.run([sys.executable, "-X", "utf8", memory.__file__, folder, *args],
                            capture_output=True, encoding="utf8")
    if fails:
        assert result.returncode == 1, result
        return result.stderr
    assert result.returncode == 0, result
    return json.loads(result.stdout)


def exercise(folder):
    cli(folder, "init")
    assets = memory.POLICY.parent
    task = memory.load(assets / "task.json")
    rule = memory.load(assets / "rule.json")
    policy = memory.load(folder / "policy.json")
    name = task["name"]
    cli(folder, "put", assets / "task.json")
    first = cli(folder, "put", assets / "rule.json")["seq"]
    cli(folder, "checkpoint", name)
    journal = folder / "memory.sqlite"
    db = sqlite3.connect(journal)
    with db:
        for i in range(1000):
            old = dict(task, name=f"old-{i}", status="archived", pending=[])
            seq = memory.save(db, dict(old, status="active"), policy, 0)
            memory.save(db, old, policy, seq)
            if i+1 in (10, 100, 1000):
                print("historical tasks", i+1, len(memory.encode(memory.build(db, name, policy)).encode()))
        previous = 0
        for i in range(10000):
            decision = dict(rule, kind="decision", name="overwrite", summary=f"decision-{i}")
            previous = memory.save(db, decision, policy, previous)
    cli(folder, "checkpoint", name)
    sizes = []
    last_count = 0
    for count in (0, 1000, 10000, 100000):
        with db:
            for i in range(last_count, count):
                record = dict(rule, kind="fact", scope="unrelated", name=f"{count}-{i}")
                memory.save(db, record, policy, 0)
        last_count = count
        start = perf_counter()
        for _ in range(50):
            pack = memory.recover(db, name, policy)
        elapsed = (perf_counter() - start) * 1000 / 50
        assert pack["task"] == task and len(pack["required"]) == 2
        assert {r["summary"] for r in pack["required"]} == {rule["summary"], "decision-9999"}
        sizes.append((count, len(memory.encode(pack).encode())))
        print("noise, bytes, average recovery ms", *sizes[-1], round(elapsed, 3))
    assert len({size for _, size in sizes}) == 1
    assert "conflict" in cli(folder, "put", assets / "rule.json", fails=True)
    assert cli(folder, "recover", name) == pack
    memory.save(db, dict(rule, summary="interrupted"), policy, first)
    db.close()
    assert cli(folder, "recover", name) == pack

    def change(index):
        path = folder / f"agent-{index}.json"
        path.write_text(memory.encode(dict(rule, summary=f"revision-{index}")), encoding="utf8")
        return subprocess.run([sys.executable, memory.__file__, folder, "put", path, "--expected", str(first)],
                              capture_output=True)

    with ThreadPoolExecutor(2) as pool:
        results = list(pool.map(change, range(2)))
    assert sorted(p.returncode for p in results) == [0, 1]
    assert any(b"conflict" in p.stderr for p in results)
    assert "stale" in cli(folder, "recover", name, fails=True)
    updated = cli(folder, "checkpoint", name)
    assert updated != pack
    db = sqlite3.connect(journal)
    with db:
        db.execute("DELETE FROM heads WHERE kind='rule'")
    assert "index changed" in cli(folder, "build", name, fails=True)
    assert "index mismatch" in cli(folder, "health", fails=True)
    cli(folder, "rebuild")
    assert cli(folder, "recover", name) == updated
    with db:
        db.execute("UPDATE checkpoints SET body='{}'")
    assert "damaged" in cli(folder, "recover", name, fails=True)
    row = cli(folder, "search", "export", "rule")[0]
    cli(folder, "archive", str(row["seq"]))
    assert cli(folder, "search", "export", "rule") == []
    assert cli(folder, "get", str(row["seq"])) == row["record"]
    with db:
        for i in range(12):
            memory.save(db, dict(rule, kind="fact", name=f"fact-{i}", version="v2"), policy, 0)
        memory.save(db, dict(rule, kind="lesson", name="outdated", version="v1"), policy, 0)
        memory.save(db, dict(rule, kind="assumption", name="guess"), policy, 0)
        limited = memory.build(db, name, policy)
        assert len(limited["optional"]) == policy["recent"]
        assert all(r["kind"] == "fact" for r in limited["optional"])
        size = len(memory.encode(dict(limited, optional=[])).encode())
        tight = dict(policy, budget_bytes=policy["reserve_bytes"] + size)
        assert memory.build(db, name, tight)["optional"] == []
        memory.save(db, dict(rule, status="review", name="unclear"), policy, 0)
    assert "resolve" in cli(folder, "build", name, fails=True)
    with db:
        try:
            memory.build(db, name, dict(policy, budget_bytes=policy["reserve_bytes"]+1))
        except ValueError as error:
            assert "budget" in str(error)
        else:
            raise AssertionError("mandatory context truncated")
    db.close()


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as directory:
        exercise(Path(directory))
    print("memory exercises passed")
