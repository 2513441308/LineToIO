"""Read-only checks for an approved Git task, its proposed writes and evidence."""
import argparse
import hashlib
import json
import subprocess
from pathlib import Path, PurePosixPath


class Gap(Exception):
    """A task condition is unmet."""


def require(condition, message):
    if not condition:
        raise Gap(message)


def unique_keys(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError(f"duplicate key: {key}")
        result[key] = value
    return result


def read_json(path):
    obj = json.loads(path.read_text(encoding="utf-8-sig"), object_pairs_hook=unique_keys)
    if not isinstance(obj, dict):
        raise ValueError(f"expected JSON object: {path}")
    return obj


def filled(value):
    return isinstance(value, str) and bool(value.strip())


def git(root, *args):
    return subprocess.check_output(["git", "-C", str(root), *args])


def check_plan(plan, state, action):
    require(filled(plan["task"]) and state["task"] == plan["task"], "confirm: task mismatch")
    require(filled(plan["request"]) and filled(plan["confirmation"]), "confirm: missing decision")
    rules = plan["requirements"]
    if not isinstance(rules, dict) or not rules or not all(
        filled(key) and filled(value) for key, value in rules.items()
    ):
        raise ValueError("expected nonempty requirement IDs and criteria")
    require(rules == state["requirements"], "confirm: restore original requirements")
    steps = ["investigate", "design", "implement", "verify"]
    expected = {"write": 2, "verify": 3, "finish": 4}[action]
    require(state["completed"] == steps[:expected], f"stage: expected {steps[:expected]}")
    require(state["open"] == [], "recover: resolve blockers before advancing")


def check_path(root, name, allowed):
    path = PurePosixPath(name)
    require(filled(name) and name == path.as_posix() and ".." not in path.parts
            and not path.is_absolute() and ":" not in name and "\\" not in name
            and ".git" not in (part.lower() for part in path.parts) and name != ".",
            f"scope: invalid path {name}")
    require(name in allowed, f"scope: unexpected path {name}")
    target = root / name
    require(target.resolve().is_relative_to(root)
            and all(not node.is_symlink() and not node.is_junction()
                    for node in [target, *target.parents] if node.is_relative_to(root)),
            f"scope: linked path {name}")
    require(not target.exists() or target.is_file(), f"scope: expected regular file {name}")
    return target


def snapshot(root, plan, proposed):
    root = root.resolve(strict=True)
    require(not git(root, "rev-parse", "--show-prefix").strip(), "scope: use repository root")
    base = plan["base"]
    if not filled(base) or len(base) not in (40, 64) or any(c not in "0123456789abcdef" for c in base):
        raise ValueError("base must be a full lowercase commit ID")
    git(root, "merge-base", "--is-ancestor", base, "HEAD")
    allowed = plan["paths"]
    if not isinstance(allowed, list) or not allowed or not all(map(filled, allowed)):
        raise ValueError("paths must list exact repository-relative files")
    for name in allowed + proposed:
        check_path(root, name, allowed)
    require(not git(root, "ls-files", "-u"), "scope: unresolved conflicts")
    options = ["--no-ext-diff", "--no-textconv", "--no-renames", "--name-only", "-z"]
    changed = git(root, "diff", *options, base, "--")
    staged = git(root, "diff", "--cached", *options, base, "--")
    extra = git(root, "ls-files", "--others", "--exclude-standard", "-z")
    names = sorted(set((changed + staged + extra).decode("utf8").split("\0")) - {""})
    digest = hashlib.sha256(json.dumps(plan, sort_keys=True).encode())
    digest.update(git(root, "rev-parse", "HEAD"))
    digest.update(git(root, "ls-files", "--stage", "-z"))
    for name in names:
        path = check_path(root, name, allowed)
        digest.update(name.encode() + b"\0")
        if path.exists():
            digest.update(f"file:{path.stat().st_mode}:".encode())
            with path.open("rb") as stream:
                digest.update(hashlib.file_digest(stream, "sha256").digest())
        else:
            digest.update(b"deleted")
    return digest.hexdigest()


def evidence_path(root, name):
    require(filled(name), "missing evidence path")
    path = (root / name).resolve()
    require(path.is_relative_to(root) and path.is_file(), f"missing evidence: {name}")
    return path


def file_digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def compare_effect(root, mode, path, expected, label):
    artifact = evidence_path(root, path)
    if mode == "sha256":
        actual = file_digest(artifact)
    elif mode == "json":
        require(isinstance(expected, dict) and expected, "empty expected observation")
        actual = read_json(artifact)
    else:
        raise ValueError("expected sha256 or json")
    # JSON equality in Python treats true as 1. Preserve the observed types.
    require(json.dumps(actual, sort_keys=True, allow_nan=False)
            == json.dumps(expected, sort_keys=True, allow_nan=False),
            f"{label}: effect mismatch")


def check_repair(root, key, spec, observation, build, review=None):
    cases = spec["cases"]
    require(isinstance(cases, dict) and cases and isinstance(observation, dict)
            and cases.keys() == observation.keys(), f"{key}: replay cases differ")
    require(filled(spec["basis"]), f"{key}: missing independent criterion")
    old = spec["old_runtime"]
    new = build["runtime"]
    require(old != new, f"{key}: old runtime still in use")
    roles = set()
    for case_id, case in cases.items():
        label = f"{key}/{case_id}"
        role = case["role"]
        require(role in ("defect", "control"), f"{label}: unknown role")
        roles.add(role)
        previous = json.dumps(case["before"], sort_keys=True, allow_nan=False)
        target_value = json.dumps(case["expected"], sort_keys=True, allow_nan=False)
        require((previous != target_value) == (role == "defect"),
                f"{label}: invalid positive/negative pair")
        pair = observation[case_id]
        for phase, runtime in (("before", old), ("after", new)):
            run = pair[phase]
            if review is not None and phase == "after":
                require(run.get("review") == review, f"{label}: stale repair observation")
            require(run.get("status", "observed") == "observed", f"{label}: run not observed")
            for field in ("entry", "environment", "input_sha256"):
                require(filled(case[field]) and run[field] == case[field],
                        f"{label}: {phase} {field} differs")
            require(file_digest(evidence_path(root, run["input"])) == case["input_sha256"],
                    f"{label}: input changed")
            require(file_digest(evidence_path(root, run["runtime"])) == runtime,
                    f"{label}: {phase} runtime mismatch")
            route = case[phase + "_route"]
            require(filled(route) and isinstance(run["trace"], list) and route in run["trace"],
                    f"{label}: {phase} route not reached")
            target = case["before"] if phase == "before" else case["expected"]
            compare_effect(root, case["mode"], run["output"], target, f"{label} {phase}")
    require(roles == {"defect", "control"}, f"{key}: require defect and normal control")


def check_outcome(root, artifact, key, spec, candidate, review):
    require(isinstance(spec, dict) and isinstance(spec.get("steps"), list)
            and spec["steps"] and all(map(filled, spec["steps"]))
            and filled(spec.get("environment")), f"{key}: missing original scenario")
    observed = read_json(artifact)
    require(observed.get("id") == key and observed.get("candidate") == candidate
            and observed.get("review") == review, f"{key}: stale observation")
    require(observed.get("status") == "observed" and observed.get("steps") == spec["steps"]
            and observed.get("environment") == spec["environment"], f"{key}: scenario not exercised")
    output = evidence_path(root, observed["output"])
    require(output != artifact and file_digest(output) == observed["output_sha256"],
            f"{key}: changed observation")
    compare_effect(root, spec["mode"], observed["output"], spec["expected"], key)
    return observed["output_sha256"]


def check_report(path, candidate, rules, plan=None, manifest=None, report=None):
    if report is None:
        report = read_json(path)
    report_root = path.parent.resolve()
    repairs = {}
    if plan is not None and ("repairs" in plan or plan.get("kind") == "repair"):
        repairs = plan.get("repairs")
        require(isinstance(repairs, dict) and repairs and repairs.keys() <= rules.keys()
                and "GLOBAL" not in repairs,
                "missing or invalid repair IDs")
        if plan.get("kind") == "repair":
            require(repairs.keys() == rules.keys() - {"GLOBAL"}, "incomplete repair coverage")
        require(manifest is not None, "supply independent --build manifest")
        build = read_json(manifest)
        require(build["candidate"] == candidate, "wrong build candidate")
    require(report["candidate"] == candidate, "verify: stale candidate")
    outcomes = (plan or {}).get("outcomes", {})
    require(isinstance(outcomes, dict) and outcomes.keys() == rules.keys() - repairs.keys(),
            "verify: define outcomes for every non-repair criterion, including GLOBAL")
    observed_hashes = {}
    results = report["results"]
    require(isinstance(results, dict) and results.keys() == rules.keys(),
            "verify: evidence IDs differ")
    for key, result in results.items():
        require(isinstance(result, dict) and type(result["exit_code"]) is int
                and result["exit_code"] == 0 and type(result["checked"]) is int
                and result["checked"] > 0 and result["passed"] is True
                and result.get("status", "passed") == "passed",
                f"verify: failed or empty check {key}")
        artifact = evidence_path(report_root, result["artifact"])
        require(artifact.stat().st_size > 0 and file_digest(artifact) == result["sha256"],
                f"verify: evidence changed {key}")
        if key in repairs:
            require(result["checked"] >= len(repairs[key]["cases"]), f"{key}: partial repair checks")
            check_repair(report_root, key, repairs[key], read_json(artifact), build, report.get("review"))
        else:
            observed_hashes[key] = check_outcome(report_root, artifact, key, outcomes[key],
                                                 candidate, report.get("review"))
    if "GLOBAL" in observed_hashes:
        overall = observed_hashes.pop("GLOBAL")
        require(overall not in observed_hashes.values(), "use independent global output")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=["write", "verify", "finish"])
    parser.add_argument("baseline", type=Path)
    parser.add_argument("state", type=Path)
    parser.add_argument("--repo", type=Path, required=True)
    parser.add_argument("--target", action="append", default=[])
    parser.add_argument("--report", type=Path)
    parser.add_argument("--build", type=Path)
    args = parser.parse_args()
    if args.action == "write" and not args.target:
        parser.error("write requires --target")
    if args.action == "finish" and not args.report:
        parser.error("finish requires --report")
    try:
        plan = read_json(args.baseline)
        require("scope_sha256" not in plan, "scope: use host_gate.py to check the linked ledger")
        check_plan(plan, read_json(args.state), args.action)
        candidate = snapshot(args.repo, plan, args.target)
        if args.action == "finish":
            check_report(args.report, candidate, plan["requirements"], plan, args.build)
    except Gap as error:
        print(error)
        return 1
    except (OSError, ValueError, TypeError, KeyError, subprocess.CalledProcessError, RuntimeError) as error:
        parser.error(str(error))
    print(candidate)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
