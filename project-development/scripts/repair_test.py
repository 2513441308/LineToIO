"""Exercise repair evidence with unchanged green test flags and changing observations."""
import hashlib
import json
import tempfile
from pathlib import Path

from execution_check import Gap, check_report, file_digest


def write(path, obj):
    path.write_text(json.dumps(obj), encoding="utf8")


def exercise(root):
    for name in ("old", "new", "input", "normal"):
        (root / name).write_bytes(name.encode())
    candidate = hashlib.sha256(b"source").hexdigest()
    build = root / "build.json"
    report = root / "report.json"
    write(build, {"candidate": candidate, "runtime": file_digest(root / "new")})
    cases = {}
    observations = {}
    for role, source in (("defect", "input"), ("control", "normal")):
        signature = file_digest(root / source)
        cases[role] = {
            "role": role, "mode": "sha256", "entry": "export", "environment": "profile-A",
            "input_sha256": signature, "before_route": "write", "after_route": "write",
            "before": hashlib.sha256(b"").hexdigest() if role == "defect" else signature,
            "expected": signature,
        }
        observations[role] = {}
        for phase, runtime in (("before", "old"), ("after", "new")):
            output = f"{role}-{phase}"
            (root / output).write_bytes(b"" if role == "defect" and phase == "before" else source.encode())
            observations[role][phase] = {
                "entry": "export", "environment": "profile-A", "input_sha256": signature,
                "input": source, "runtime": runtime, "trace": ["write"], "output": output,
            }
    spec = {"basis": "preserve input bytes", "old_runtime": file_digest(root / "old"), "cases": cases}
    plan = {"kind": "repair", "repairs": {"R1": spec}}

    def verify(review=None):
        evidence = root / "pair.json"
        write(evidence, observations)
        result = {"exit_code": 0, "passed": True, "checked": 2,
                  "artifact": evidence.name, "sha256": file_digest(evidence)}
        write(report, {"candidate": candidate, "results": {"R1": result}, "review": review})
        check_report(report, candidate, {"R1": "preserve"}, plan, build)

    def reject(reason):
        try:
            verify()
        except Gap as error:
            if reason in str(error):
                return
            raise
        raise AssertionError("accepted invalid evidence: " + reason)

    verify()
    try:
        check_report(report, candidate, {"R1": "preserve", "R2": "notify"}, plan, build)
    except Gap as error:
        if "incomplete repair coverage" not in str(error):
            raise
    else:
        raise AssertionError("accepted partial repair plan")
    after = observations["defect"]["after"]
    for field, value, reason in (
        ("output", "defect-before", "effect mismatch"),
        ("runtime", "old", "runtime mismatch"),
        ("trace", ["other"], "route not reached"),
        ("entry", "other", "entry differs"),
        ("input", "normal", "input changed"),
        ("environment", "profile-B", "environment differs"),
    ):
        original = after[field]
        after[field] = value
        reject(reason)
        after[field] = original
    frozen = cases["defect"]["expected"]
    cases["defect"]["expected"] = cases["defect"]["before"]
    reject("invalid positive/negative pair")
    cases["defect"]["expected"] = frozen
    control = observations.pop("control")
    reject("cases differ")
    observations["control"] = control
    control["after"]["output"] = "defect-before"
    reject("effect mismatch")
    control["after"]["output"] = "control-after"
    observations["defect"]["before"]["output"] = "defect-after"
    reject("effect mismatch")
    observations["defect"]["before"]["output"] = "defect-before"
    cases["defect"].update(mode="json", before={"visible": False}, expected={"visible": True})
    write(root / "defect-before", {"visible": False})
    write(root / "defect-after", {"visible": False})
    reject("effect mismatch")
    write(root / "defect-after", {"visible": 1})
    reject("effect mismatch")
    write(root / "defect-after", {"visible": True})
    verify()
    for pair in observations.values():
        pair["after"]["review"] = "old"
    try:
        verify("new")
    except Gap as error:
        assert "stale repair observation" in str(error)
    else:
        raise AssertionError("accepted pre-feedback repair evidence")
    for pair in observations.values():
        pair["after"]["review"] = "new"
    verify("new")
    print("repair checks passed")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as directory:
        exercise(Path(directory))
