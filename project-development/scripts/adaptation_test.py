"""Exercise project routing, personal isolation, and shared memory through their CLIs."""
import json
import sqlite3
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor
from contextlib import closing
from pathlib import Path

import memory

HERE = Path(__file__).resolve().parent


def invoke(script, *args, error=None):
    result = subprocess.run([sys.executable, "-B", HERE / script, *args],
                            capture_output=True, encoding="utf-8")
    if error is not None:
        assert result.returncode == 1 and error in result.stderr, result
        return
    assert result.returncode == 0, result
    return json.loads(result.stdout)


def exercise(folder):
    project = folder / "project-a"
    other = folder / "project-b"
    project.mkdir()
    other.mkdir()
    assert invoke("inspect_project.py", project)["markers"] == []
    (project / "Cargo.toml").touch()
    (project / "package.json").touch()
    assert invoke("inspect_project.py", project)["markers"] == ["Cargo.toml", "package.json"]
    route = invoke("adapt.py", "route", "change")
    assert [row["name"] for row in route["specialists"]] == ["incremental-delivery"]
    route = invoke("adapt.py", "route", "defect", "--trigger", "shared-mechanism")
    assert {"troubleshooting", "impact-analysis", "repair-effectiveness"} <= {
        row["name"] for row in route["specialists"]
    }
    assert all((HERE.parent / "skills" / row["name"] / "SKILL.md").is_file() for row in route["specialists"])

    def adapt(action, *args, user="A", target=project, identity="project-a", error=None):
        return invoke("adapt.py", action, target, *args, "--user", user,
                      "--private-dir", folder / user, "--project", identity, error=error)

    assert invoke("adapt.py", "resolve", project)["personalization"] == "unavailable"
    assert adapt("init")["initialized"]
    adapt("init", error="already exists")
    adapt("init", user="B")
    invoke("adapt.py", "init", project, "--user", "C", "--private-dir", project / "local",
           error="outside the project")
    invoke("adapt.py", "resolve", project, "--user", "B", "--private-dir", folder / "A",
           error="does not match")
    adapt("set", "language", "zh-CN", "--expected", "0", "--source", "D1", identity="project-a")
    invoke("adapt.py", "set", project, "report_order", "conclusion-first", "--user", "A",
           "--private-dir", folder / "A", "--expected", "0", "--source", "D2")
    adapt("set", "report_order", "risks-first", "--expected", "0", "--source", "D3")
    adapt("set", "language", "en-US", "--expected", "0", "--source", "B1", user="B")
    assert adapt("resolve")["settings"]["report_order"]["value"] == "risks-first"
    personal = adapt("resolve", target=other, identity="project-b")["settings"]
    assert personal["report_order"]["value"] == "conclusion-first" and "language" not in personal
    assert adapt("resolve", user="B")["settings"] == {
        "language": {"scope": "project", "value": "en-US", "revision": 1}
    }
    assert adapt("resolve", "--session", "detail=detailed")["settings"]["detail"]["scope"] == "session"
    assert "detail" not in adapt("resolve")["settings"]
    adapt("resolve", "--session", "skip_confirmation=true", error="invalid preference")
    adapt("withdraw", "report_order", "--expected", "1", "--source", "D4")
    assert adapt("resolve")["settings"]["report_order"]["value"] == "conclusion-first"
    adapt("set", "report_order", "risks-first", "--expected", "1", "--source", "D5",
          error="latest revision")
    stored = {row["name"]: row for row in adapt("list", user="B")}
    assert stored["language"]["source"] == "B1"
    with ThreadPoolExecutor(max_workers=2) as pool:
        futures = [pool.submit(invoke, "adapt.py", "set", project, "detail", "brief",
                               "--user", "A", "--private-dir", folder / "A", "--expected", "0",
                               "--source", "PARALLEL") for _ in range(2)]
    assert sum(f.exception() is None for f in futures) == 1
    failure = next(f.exception() for f in futures if f.exception() is not None)
    assert isinstance(failure, AssertionError) and "latest revision" in str(failure)
    journal = folder / "B" / "preferences.sqlite"
    with closing(sqlite3.connect(journal)) as db, db:
        db.execute("PRAGMA user_version = 999")
    before = journal.read_bytes()
    adapt("resolve", user="B", error="unsupported preference store format")
    adapt("init", user="B", error="already exists")
    assert journal.read_bytes() == before

    shared = project / ".ai"

    def shared_cli(*args, error=None):
        return invoke("memory.py", shared, *args, error=error)

    shared_cli("init")
    assets = memory.POLICY.parent
    task = memory.load(assets / "task.json")
    name = task["name"]
    shared_cli("put", assets / "task.json")
    policy = memory.load(shared / "policy.json")
    model = memory.load(assets / "rule.json")
    raw = folder / "legacy.json"
    legacy = dict(model, name="private", summary="private-marker-from-v9", user="A")
    raw.write_text(memory.encode(legacy), encoding="utf-8")
    shared_cli("put", raw, error="private preference store")
    with closing(sqlite3.connect(shared / "memory.sqlite")) as db, db:
        memory.save(db, model, policy, 0)
        memory.save(db, dict(model, kind="lesson", name="useful", version="v2"), policy, 0)
        for index in range(200):
            memory.save(db, dict(model, kind="lesson", name=f"stale-{index}", version="v1"), policy, 0)
        assert [row["name"] for row in memory.build(db, name, policy)["optional"]] == ["useful"]
        for index in range(10):
            memory.save(db, dict(model, kind="fact", scope="*", name=f"global-{index}"), policy, 0)
        memory.save(db, dict(model, kind="lesson", name="newest"), policy, 0)
        # Insert a row as v9 did, including its checksum and current head.
        fields = (legacy["scope"], legacy["kind"], legacy["name"], legacy["status"])
        seq = db.execute("INSERT INTO events(period,scope,kind,name,status,body,checksum) VALUES(?,?,?,?,?,?,?)",
                         ("2026-01", *fields, memory.encode(legacy), memory.digest(legacy))).lastrowid
        db.execute("INSERT INTO heads VALUES(?,?,?,?,?)", (*fields, seq))
        db.execute("UPDATE integrity_flag SET dirty=0")
    pack = shared_cli("checkpoint", name)
    assert pack["optional"][0]["name"] == "newest" and pack["optional"][2]["name"] == "useful"
    assert pack == shared_cli("recover", name)
    assert "private-marker" not in memory.encode(pack) and len(pack["required"]) == 1
    shared_cli("get", str(seq), error="quarantined")
    assert len(shared_cli("search", "export", "rule")) == 1
    assert shared_cli("search", "export", "rule", "--period", "2026-01") == []
    assert shared_cli("health")["quarantined_events"] == 1
    export = project / "context.jsonl"
    shared_cli("export", name, export)
    contents = export.read_text(encoding="utf-8")
    assert "private-marker" not in contents and "risks-first" not in contents
    assert "useful" in contents and "stale-0" not in contents
    assert b"en-US" not in (shared / "memory.sqlite").read_bytes()
    with closing(sqlite3.connect(shared / "memory.sqlite")) as db, db:
        for index in range(12):
            memory.save(db, dict(model, name=f"required-{index}", summary=("rule " * 400).strip()), policy, 0)
    shared_cli("build", name, error="mandatory context exceeds budget")
    assert shared_cli("export", name, project / "all.jsonl")["records"] == 27


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as directory:
        exercise(Path(directory))
    print("adaptation, scope isolation and shared memory exercises passed")
