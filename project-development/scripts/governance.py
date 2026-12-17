"""Compare one independently discovered population against per-dimension evidence."""
import argparse
import csv
from collections import Counter
from pathlib import Path

DIMENSIONS = (
    "declared", "rules", "wired", "executed", "enforced", "trace",
    "effect", "feedback", "tested", "independent", "future",
)
COLUMNS = ["unit", "id", "dimension", "status", "evidence"]


def read_evidence(path, unit):
    records = {}
    with path.open(encoding="utf-8-sig", newline="") as stream:
        rows = csv.DictReader(stream, strict=True)
        if rows.fieldnames != COLUMNS:
            raise ValueError("expected " + ",".join(COLUMNS))
        for row in rows:
            if None in row or None in row.values():
                raise ValueError(f"line {rows.line_num}: invalid column count")
            kind, item, dimension, status, evidence = (row[key].strip() for key in COLUMNS)
            if kind != unit or not item or dimension not in DIMENSIONS:
                raise ValueError(f"line {rows.line_num}: check unit, id and dimension")
            if status not in {"pass", "fail", "unknown", "na"} or not evidence:
                raise ValueError(f"line {rows.line_num}: check status and evidence")
            key = (item, dimension)
            if key in records:
                raise ValueError(f"line {rows.line_num}: duplicate {item} {dimension}")
            records[key] = status
    return records


def compare(items, records):
    extra = sorted({item for item, _ in records} - items)
    for item in extra:
        print("extra:", item)
    gaps = bool(extra)
    applicable = set()
    for dimension in DIMENSIONS:
        counts = Counter()
        for item in sorted(items):
            status = records.get((item, dimension), "missing")
            counts[status] += 1
            if status != "na":
                applicable.add(item)
            if status not in {"na", "pass"}:
                print(f"{status}: {item} {dimension}")
                gaps = True
        total = len(items) - counts["na"]
        ratio = f"{counts['pass']}/{total}" if total else "n/a"
        print(f"{dimension}: {ratio} fail={counts['fail']} "
              f"unknown={counts['unknown'] + counts['missing']} na={counts['na']}")
    for item in sorted(items - applicable):
        print("no applicable dimension:", item)
        gaps = True
    return int(gaps)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("inventory", type=Path)
    parser.add_argument("matrix", type=Path)
    parser.add_argument("--unit", required=True, help="one population, e.g. entry or field")
    args = parser.parse_args()
    try:
        lines = args.inventory.read_text(encoding="utf-8-sig").splitlines()
        items = [line.strip() for line in lines if line.strip()]
        if not items or len(items) != len(set(items)) or not args.unit.strip():
            parser.error("require a unit and a non-empty inventory with unique IDs")
        records = read_evidence(args.matrix, args.unit)
    except (OSError, UnicodeError, csv.Error, ValueError) as error:
        parser.error(str(error))
    print(f"unit={args.unit} discovered={len(items)}")
    return compare(set(items), records)


if __name__ == "__main__":
    raise SystemExit(main())
