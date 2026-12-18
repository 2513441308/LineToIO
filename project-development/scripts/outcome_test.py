"""Replay an observed tool-switch failure through the public finish command."""
import json
import subprocess
import sys
from pathlib import Path
from tempfile import TemporaryDirectory

from execution_check import file_digest, git
from host_gate_test import save


def exercise(folder):
    repo = folder / "repo"
    repo.mkdir()
    git(repo, "init", "-q")
    git(repo, "-c", "user.name=Fixture", "-c", "user.email=test@example.invalid",
        "-c", "commit.gpgSign=false", "-c", "core.hooksPath=" + folder.as_posix(),
        "commit", "-qm", "start", "--allow-empty")
    steps = ["select ellipse", "switch to arrow", "inspect sidebar"]
    spec = {"steps": steps, "environment": "desktop-100", "mode": "json",
            "expected": {"panel": "arrow", "fill_visible": False}}
    plan = {"base": git(repo, "rev-parse", "HEAD").decode().strip(), "task": "switch",
            "paths": ["panel.txt"], "requirements": {"R1": "follow the current tool"},
            "request": "update sidebar", "confirmation": "D1", "outcomes": {"R1": spec}}
    state = {"task": "switch", "requirements": plan["requirements"], "open": [],
             "completed": ["investigate", "design", "implement"]}
    baseline = folder / "baseline.json"
    current = folder / "state.json"
    report = folder / "report.json"
    observation = folder / "observation.json"
    actual = folder / "actual.json"
    save(baseline, plan)
    save(current, state)
    (repo / "panel.txt").write_text("candidate", encoding="utf8")

    def run(action, *args, error=None):
        tool = Path(__file__).with_name("execution_check.py")
        result = subprocess.run([sys.executable, "-B", tool, action, baseline, current,
                                 "--repo", repo, *args], capture_output=True, encoding="utf8")
        if error:
            assert result.returncode == 1 and error in result.stdout, result
        else:
            assert result.returncode == 0, result
        return result.stdout.strip()

    candidate = run("verify")
    state["completed"].append("verify")
    save(current, state)
    observed = {"steps": steps, "id": "R1", "candidate": candidate, "status": "observed",
                "environment": spec["environment"], "output": actual.name}

    def replay(error=None, **changes):
        digest = save(observation, dict(observed, output_sha256=file_digest(actual), **changes))
        result = dict(checked=1, passed=True, exit_code=0, artifact=observation.name, sha256=digest)
        save(report, dict(candidate=candidate, results={"R1": result}))
        run("finish", "--report", report, error=error)

    save(actual, {"panel": "ellipse", "fill_visible": True})
    replay("effect mismatch")
    save(actual, {"panel": "arrow", "fill_visible": 0})
    replay("effect mismatch")
    save(actual, {"panel": "arrow", "fill_visible": False})
    replay("scenario not exercised", steps=["inspect first frame"])
    replay("scenario not exercised", status="blocked")
    replay("scenario not exercised", environment="simulator")
    replay("stale observation", candidate="old")
    replay()
    plan["scope_sha256"] = "0" * 64
    save(baseline, plan)
    run("finish", "--report", report, error="linked ledger")
    del plan["scope_sha256"]
    del plan["outcomes"]
    save(baseline, plan)
    state["completed"].pop()
    save(current, state)
    candidate = run("verify")
    state["completed"].append("verify")
    save(current, state)
    run("finish", "--report", report, error="stale candidate")
    legacy = json.loads(report.read_text(encoding="utf8"))
    legacy["candidate"] = candidate
    save(report, legacy)
    run("finish", "--report", report, error="define outcomes")


if __name__ == "__main__":
    with TemporaryDirectory() as workspace:
        exercise(Path(workspace))
    print("Original scenario, stale evidence and blocked checks passed")
