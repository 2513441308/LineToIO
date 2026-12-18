"""Run offline collaboration and recovery through disposable CLI projects."""
from pathlib import Path
from tempfile import TemporaryDirectory

import memory
from adaptation_test import invoke


def exercise(folder):
    left, right = folder / "left", folder / "right"
    task = memory.POLICY.with_name("task.json")
    actor = ("--actor", "owner", "--reason", "handoff")
    for project in (left, right):
        invoke("memory.py", project / ".ai", "init")
        invoke("memory.py", project / ".ai", "put", task)
        invoke("exchange.py", project, "bind", "demo", project.name)

    def exchange(project, *args, error=None):
        return invoke("exchange.py", project, *args, error=error)

    store = left / ".ai"
    exchange(left, "claim", "export-v1", "--expected", "1", *actor)
    changed = folder / "changed.json"
    changed.write_text(memory.encode(dict(memory.load(task), next="check export", pending=[])), encoding="utf8")
    update = ("put", changed, "--expected", "1")
    invoke("memory.py", store, *update, error="task claim changed")
    invoke("memory.py", store, *update, "--actor", "owner", "--claim", "1")
    invoke("memory.py", store, "archive", "2", error="task claim changed")
    exchange(left, "release", "1", *actor)
    pages = []
    for number in (1, 2):
        seq = str(number + 1)
        assert exchange(left, "share", seq, *actor)["number"] == number
        assert exchange(left, "share", seq, *actor)["number"] == number
        exchange(left, "share", seq, "--actor", "other", "--reason", "retry", error="already shared")
        page = folder / f"page-{number}.json"
        assert exchange(left, "export", page, "--after", str(number - 1))["count"] == 1
        pages.append(page)
        if number == 1:
            invoke("memory.py", store, "put", task, "--expected", "2")

    old = folder / "old"
    invoke("recovery.py", right, "backup", old)
    assert exchange(right, "import", pages[1])["received"] == 1
    assert exchange(right, "import", pages[1])["duplicates"] == 1
    exchange(right, "resolve", "1", "keep", "--expected", "1", *actor)
    exchange(right, "import", pages[0])
    item, = exchange(right, "pending")
    assert item["superseded"] and item["local_seq"] == 1 and item["conflict"]
    exchange(right, "resolve", "2", "accept", "--expected", "1", *actor, error="newer decision")
    private = right / "personal.json"
    private.write_text("personal-only", encoding="utf8")
    latest = folder / "latest"
    stamp = invoke("recovery.py", right, "backup", latest)["stamp"]
    assert not (latest / private.name).exists()
    target = folder / "recovered"
    invoke("recovery.py", target, "restore", old, "--stamp", stamp, error="stale backup")
    assert not (target / ".ai").exists()
    invoke("recovery.py", target, "restore", latest, "--stamp", stamp)
    assert exchange(target, "pending") == [item]
    invoke("recovery.py", target, "restore", latest, "--stamp", stamp, error="already exists")
    (latest / "policy.json").write_text("{}", encoding="utf8")
    invoke("recovery.py", target, "verify", latest, error="damaged backup")


if __name__ == "__main__":
    with TemporaryDirectory() as workspace:
        exercise(Path(workspace))
    print("Collaboration and recovery passed")
