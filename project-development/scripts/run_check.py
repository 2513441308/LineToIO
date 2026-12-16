"""Run one explicitly supplied project command and report exit status and time."""
import argparse
import json
import subprocess
import time

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('--cwd', default='.')
parser.add_argument('command', nargs=argparse.REMAINDER)
args = parser.parse_args()
command = args.command
if command[:1] == ['--']:
    command = command[1:]
if not command:
    parser.error('Supply -- executable arguments')
start = time.monotonic()
try:
    result = subprocess.run(command, cwd=args.cwd, shell=False)
except OSError as error:
    parser.error(str(error))
print(json.dumps({'exit_code': result.returncode, 'seconds': round(time.monotonic() - start, 3)}))
raise SystemExit(int(result.returncode != 0))
