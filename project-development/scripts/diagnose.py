"""Collect tracked source candidates and compare incident evidence. Read-only."""
import argparse
import csv
import json
import re
import subprocess
import sys
from collections import Counter, defaultdict
from pathlib import Path


def git(root, *args):
    result = subprocess.run(['git', '-C', root, *args], stdout=subprocess.PIPE, check=True)
    return result.stdout.decode('utf8')


def inventory(args):
    if not args.symbol.isidentifier():
        raise ValueError('Use a single identifier')
    pattern = re.compile(r'\b' + re.escape(args.symbol) + r'\s*\(')
    blocks = defaultdict(list)
    matches = []
    skipped = []
    paths = git(args.root, 'ls-files', '-z', '--', *args.glob).split('\0')
    root = args.root.resolve(strict=True)
    for name in filter(None, paths):
        path = root / name
        if path.is_symlink() or not path.resolve().is_relative_to(root) or not path.is_file():
            skipped.append(name)
            continue
        try:
            text = path.read_text(encoding='utf8')
        except UnicodeError:
            skipped.append(name)
            continue
        if '\x00' in text:
            skipped.append(name)
            continue
        offset = 0
        line_number = 1
        for match in pattern.finditer(text):
            line_number += text.count('\n', offset, match.start())
            matches.append([name, line_number])
            offset = match.start()
        # Compare short blocks after abstracting local identifiers and whitespace.
        lines = []
        for number, line in enumerate(text.splitlines(), 1):
            if re.search(r'\w', line):
                lines.append((number, ''.join(re.sub(r'\w+', 'ID', line).split())))
        for start in range(len(lines) - 2):
            key = tuple(row[1] for row in lines[start:start + 3])
            blocks[key].append([name, lines[start][0]])
    return {'tracked': len(paths) - 1, 'skipped': skipped, 'matches': matches,
            'similar_blocks': [group for group in blocks.values() if len(group) > 1]}


def read_rows(path, required, *, allow_empty=False):
    with path.open(encoding='utf-8-sig', newline='') as stream:
        reader = csv.DictReader(stream, strict=True)
        fields = reader.fieldnames or []
        if len(set(fields)) != len(fields) or not required.issubset(fields):
            raise ValueError(f'{path}: required columns {sorted(required)}')
        count = 0
        for row in reader:
            if None in row or None in row.values() or any(not row[key].strip() for key in required):
                raise ValueError(f'{path}: incomplete line {reader.line_num}')
            count += 1
            yield {key: value.strip() for key, value in row.items()}
        if not count and not allow_empty:
            raise ValueError(f'{path}: empty inventory')


def reconcile(args):
    counts = Counter()
    operations = Counter()
    seen = set()
    issues = []
    for row in read_rows(args.file, {'operation', 'attempt', 'status', 'expected', 'affected'}):
        key = (row['operation'], row['attempt'])
        status = row['status']
        counts[status] += 1
        expected, actual = int(row['expected']), int(row['affected'])
        if min(expected, actual) < 0:
            raise ValueError('Counts must be nonnegative')
        if key in seen:
            issues.append([*key, 'duplicate attempt'])
        else:
            operations[row['operation']] += 1
            seen.add(key)
        if status not in {'success', 'failure'}:
            raise ValueError(f"invalid status for {key[0]}: {status}")
        if status == 'success':
            if actual != expected:
                issues.append([*key, 'unexpected count'])
            if row.get('expected_targets') != row.get('actual_targets'):
                issues.append([*key, 'target difference'])
        elif actual:
            issues.append([*key, 'failure with writes'])
    retry_operations = sum(count > 1 for count in operations.values())
    return {'attempt_rows': counts, 'logical_operations': len(operations),
            'operations_with_retries': retry_operations, 'issues': issues}


def check_family(args):
    issues = []
    registered = Counter(line.strip() for line in args.entries.read_text(encoding='utf-8-sig').splitlines() if line.strip())
    risks = {}
    for row in read_rows(args.impact, {'id', 'entry'}):
        if row['id'] in risks:
            issues.append('duplicate risk: ' + row['id'])
        risks[row['id']] = row['entry']
    mapped = set(risks.values())
    for entry in sorted(set(registered) | mapped):
        if registered[entry] != 1 or entry not in mapped:
            issues.append('unmapped, duplicate or stale entry: ' + entry)
    if issues:
        return {'issues': issues}
    results = list(read_rows(args.family, {'id'}, allow_empty=True))
    for key in sorted({row['id'] for row in results} - risks.keys()):
        issues.append('stale check: ' + key)
    if issues:
        return {'issues': issues}
    return {'ids': sorted(risks)}


parser = argparse.ArgumentParser(description=__doc__)
commands = parser.add_subparsers(dest='command', required=True)
scan = commands.add_parser('scan')
scan.add_argument('root', type=Path)
scan.add_argument('symbol')
scan.add_argument('glob', nargs='+')
history = commands.add_parser('history')
history.add_argument('root', type=Path)
history.add_argument('term')
outcomes = commands.add_parser('outcomes')
outcomes.add_argument('file', type=Path)
family = commands.add_parser('family')
for field in ('entries', 'impact', 'family'):
    family.add_argument(field, type=Path)
args = parser.parse_args()
try:
    if args.command == 'history':
        if not args.term.strip():
            parser.error('Expected a search term')
        print(git(args.root, 'log', '--format=%h %cs %s', '-S' + args.term, '--'), end='')
    else:
        result = {'scan': inventory, 'outcomes': reconcile, 'family': check_family}[args.command](args)
        if 'ids' in result:
            checker = Path(__file__).with_name('coverage_check.py')
            raise SystemExit(subprocess.call([sys.executable, checker, args.family, '--', *result['ids']]))
        print(json.dumps(result, ensure_ascii=False, indent=2))
        raise SystemExit(int(bool(result.get('issues') or result.get('skipped'))))
except (OSError, ValueError, csv.Error, subprocess.CalledProcessError) as error:
    parser.error(str(error))
