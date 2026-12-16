"""Print or verify a JSON SHA-256 file manifest for an unpacked directory."""
import argparse
import hashlib
import json
import os
from pathlib import Path

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('directory', type=Path)
parser.add_argument('--compare', type=Path)
args = parser.parse_args()
root = args.directory.resolve()
if not root.is_dir():
    parser.error('Expected a directory')

def fail(error):
    parser.error(str(error))

actual = {}
try:
    for base, dirs, files in os.walk(root, onerror=fail):
        for name in dirs + files:
            path = Path(base) / name
            if path.is_symlink() or getattr(path, 'is_junction', lambda: False)():
                parser.error('Linked path: ' + str(path))
        for name in files:
            path = Path(base) / name
            if not path.is_file():
                parser.error('Expected regular file: ' + str(path))
            with path.open('rb') as stream:
                actual[path.relative_to(root).as_posix()] = hashlib.file_digest(stream, 'sha256').hexdigest()
    if not args.compare:
        print(json.dumps(actual, sort_keys=True, indent=2))
        raise SystemExit(0)
    expected = json.loads(args.compare.read_text(encoding='utf-8-sig'))
    if not isinstance(expected, dict) or not expected:
        parser.error('Expected a nonempty JSON manifest')
except (OSError, ValueError) as error:
    fail(error)
diff = {'missing': sorted(expected.keys() - actual.keys()), 'extra': sorted(actual.keys() - expected.keys()),
        'changed': sorted(k for k in actual.keys() & expected.keys() if actual[k] != expected[k])}
print(json.dumps(diff, indent=2))
raise SystemExit(int(any(diff.values())))
