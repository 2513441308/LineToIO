"""Paired evaluation, failure containment and recovery in disposable projects."""
import hashlib
import json
from pathlib import Path
from tempfile import TemporaryDirectory

import memory
from adaptation_test import invoke


def save(path, value):
    path.write_text(json.dumps(value, ensure_ascii=False), encoding="utf8")
    return path


def exercise(folder):
    root = folder / "project"
    shared = root / ".ai"
    assets = memory.POLICY.parent
    plan = folder / "plan.json"

    def evaluate(*args, error=None):
        return invoke("evaluate.py", root, *args, error=error)

    def store(*args, error=None):
        return invoke("memory.py", shared, *args, error=error)

    def personal(action, *args):
        return invoke("adapt.py", action, root, "--private-dir", folder / "private", "--user", "A", *args)

    store("init")
    store("put", assets / "task.json")
    store("put", assets / "rule.json")
    rule = memory.load(assets / "rule.json")
    for kind in ("fact", "lesson"):
        store("put", save(folder / "item.json", dict(rule, kind=kind, name=kind)))
    personal("init")
    personal("set", "detail", "brief", "--source", "D1", "--expected", "0")
    task = "export-v1"
    before = store("checkpoint", task)
    control = store("build", task, "--without-lessons")
    assert control["required"] == before["required"] == [rule]
    assert [item["kind"] for item in control["optional"]] == ["fact"]
    assert store("recover", task) == before
    cases = []
    for index, split in enumerate(("tuning", "holdout", "holdout")):
        key = f"T{index}"
        identity = dict(task=key, version="v2", budget_bytes=5000,
                        source_sha256=hashlib.sha256(key.encode()).hexdigest())
        case = dict(identity, split=split, expected=["lesson"], mandatory=["retain"], criteria=["A", "B"])
        for mode in ("off", "on"):
            enabled = mode == "on"
            case[mode] = f"{key}-{mode}.json"
            pack = before if enabled else control
            observation = dict(identity, mode=mode, used=["lesson", "wrong"] if enabled else [],
                               retrieved=[item["name"] for item in pack["optional"] if item["kind"] == "lesson"],
                               accepted=["A", "B"] if enabled else ["A"], leak=False,
                               rules=[item["name"] for item in pack["required"]],
                               context_bytes=len(memory.encode(pack).encode()), elapsed_ms=12 if enabled else 10,
                               recurrence=None, deviation=False, repeats=0 if enabled else 1)
            save(folder / case[mode], observation)
        cases.append(case)
    save(plan, {"cases": cases})
    result = evaluate("compare", plan)
    holdout = result["groups"]["holdout"]
    assert result["review"] == ["wrong"] and holdout["cases"] == 2
    assert holdout["hit"]["on"] == {"count": 2, "total": 2, "rate": 1}
    assert holdout["misuse"]["off"]["rate"] is None and holdout["misuse"]["on"]["rate"] == 0.5
    assert holdout["omission"]["off"]["count"] == 2 and holdout["omission"]["on"]["count"] == 0
    assert holdout["recurrence"]["unknown_pairs"] == 2 and holdout["elapsed_ms"]["delta"] == 4
    assert holdout["repeats"]["delta"] == -2 and holdout["context_bytes"]["delta"] > 0
    overlap = dict(cases[1], source_sha256=cases[0]["source_sha256"])
    evaluate("compare", save(plan, {"cases": [cases[0], overlap]}), error="shared with holdout")
    save(plan, {"cases": cases})
    example = folder / cases[1]["on"]
    valid = memory.load(example)
    for bad, message in ((dict(version="v1"), "unmatched"), (dict(budget_bytes=99), "unmatched"),
                         (dict(accepted=["A", "A"]), "unique"), (dict(context_bytes=5001), "budget")):
        save(example, dict(valid, **bad))
        evaluate("compare", plan, error=message)
    save(example, dict(valid, rules=None, leak=None, repeats=None))
    unknown = evaluate("compare", plan)
    assert unknown["safety_unknown"] == [{"task": "T1", "mode": "on"}]
    assert unknown["groups"]["holdout"]["repeats"]["pairs"] == 1
    for index, risk in enumerate((dict(rules=[]), dict(leak=True))):
        save(example, dict(valid, **risk))
        evaluate("compare", plan, error="paused")
        evaluate("compare", plan, error="paused")
        status = evaluate("status")
        assert status["paused"] and status["revision"] == 1 + index * 2
        assert store("build", task) == control
        assert store("search", "export", "lesson") == []
        store("recover", task, error="stale checkpoint")
        target = folder / f"snapshot-{index}.jsonl"
        store("export", task, target)
        assert all(json.loads(line).get("kind") != "lesson" for line in target.read_text("utf8").splitlines())
        assert personal("resolve")["settings"] == {}
        assert personal("resolve", "--session", "detail=detailed")["settings"]["detail"]["value"] == "detailed"
        decision = ("--authorization", "D2", "--reason", "independent retest")
        evaluate("resume", "--expected", "0", *decision, error="decision changed")
        evaluate("resume", "--expected", str(status["revision"]), *decision)
        evaluate("compare", plan, error="previously reviewed incident")
        assert not evaluate("status")["paused"]
        assert store("build", task) == before
        assert personal("resolve")["settings"]["detail"]["value"] == "brief"
    first = folder / cases[0]["off"]
    save(first, dict(memory.load(first), context_bytes=9999))
    save(example, dict(valid, leak=True, run_id="new-run"))
    evaluate("compare", plan, error="paused")
    assert evaluate("status")["paused"]


if __name__ == "__main__":
    with TemporaryDirectory() as directory:
        exercise(Path(directory))
    print("Paired metrics, unknowns, project pause and recovery passed")
