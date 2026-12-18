"""Inspect an installed skill against a trusted directory or local Git revision."""
import argparse
import hashlib
import json
import subprocess
import sys
from pathlib import Path

from execution_check import Gap, git, require

ROOT = Path(__file__).resolve().parents[1]


def files(root):
    root = root.resolve(strict=True)
    require((root / "SKILL.md").is_file(), "missing SKILL.md")
    result = {}
    for file in sorted(root.rglob("*")):
        relative = file.relative_to(root)
        if ".git" in relative.parts or "__pycache__" in relative.parts or file.suffix == ".pyc":
            continue
        require(not file.is_symlink() and not file.is_junction(), f"linked skill file: {relative}")
        if file.is_file():
            data = file.read_bytes()
            result[relative.as_posix()] = data if b"\0" in data else data.replace(b"\r\n", b"\n")
    return result


def identity(root, contents=None):
    contents = files(root) if contents is None else contents
    manifest = {name: hashlib.sha256(raw).hexdigest() for name, raw in contents.items()}
    return {"root": str(root.resolve()), "version": contents.get("VERSION", b"").decode().strip() or None,
            "sha256": hashlib.sha256(json.dumps(manifest, sort_keys=True).encode()).hexdigest()}


def compare(root, reference, revision=None):
    actual = files(root)
    result = identity(root, actual)
    if revision:
        commit = git(reference, "rev-parse", "--verify", "--end-of-options",
                     revision + "^{commit}").decode().strip()
        entries = git(reference, "ls-tree", "-rz", commit + ":project-development")
        expected = {}
        for entry in entries.split(b"\0"):
            if entry:
                meta, name = entry.split(b"\t", 1)
                expected[name.decode()] = meta.split()[2].decode()
        require("SKILL.md" in expected, "missing reference entry")
        algorithm = "sha1" if len(commit) == 40 else "sha256"
        actual = {name: hashlib.new(algorithm, f"blob {len(raw)}\0".encode() + raw).hexdigest()
                  for name, raw in actual.items()}
        result["reference_commit"] = commit
    else:
        expected = files(reference)
    result["missing"] = sorted(expected.keys() - actual.keys())
    result["extra"] = sorted(actual.keys() - expected.keys())
    result["changed"] = sorted(key for key in actual.keys() & expected.keys() if actual[key] != expected[key])
    result["matches"] = actual == expected
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directories", nargs="+", type=Path)
    parser.add_argument("--reference", type=Path, default=ROOT)
    parser.add_argument("--revision")
    args = parser.parse_args()
    try:
        results = [compare(path, args.reference, args.revision) for path in args.directories]
    except (Gap, ValueError, OSError, subprocess.CalledProcessError) as error:
        parser.exit(2, f"identity: {error}\n")
    print(json.dumps(results, ensure_ascii=True))
    sys.exit(0 if all(item["matches"] for item in results) else 1)
