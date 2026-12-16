"""Check evidence for each required acceptance ID in a UTF-8 CSV."""
import argparse
import csv
from pathlib import Path

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('file', type=Path)
parser.add_argument('required', nargs='+')
args = parser.parse_args()
seen = set()
failures = []
try:
    with args.file.open(encoding='utf-8-sig', newline='') as source:
        rows = csv.DictReader(source, strict=True)
        if rows.fieldnames != ['id', 'action', 'expected', 'status', 'evidence']:
            parser.error('Expected id,action,expected,status,evidence')
        for row in rows:
            key = (row['id'] or '').strip()
            if (None in row or key in seen or row['status'] != 'pass'
                    or not all(value and value.strip() for value in row.values())):
                failures.append(f'line {rows.line_num}: incomplete, duplicate or unpassed')
            seen.add(key)
except (OSError, UnicodeError, csv.Error) as error:
    parser.error(str(error))
for key in sorted(set(args.required) - seen):
    failures.append('missing: ' + key)
print(f'{len(seen)} IDs, {len(failures)} issues')
for issue in failures:
    print(issue)
raise SystemExit(int(bool(failures)))
