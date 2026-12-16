"""Inspect project markers and local Git state without reading configuration values."""
import argparse
import json
import os
import platform
import subprocess
from pathlib import Path

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('root', type=Path, nargs='?', default=Path.cwd())
parser.add_argument('--depth', type=int, default=2)
args = parser.parse_args()
root = args.root.resolve()
if not root.is_dir() or args.depth < 0:
    parser.error('Expected a directory and non-negative depth')
markers = {'Cargo.toml', 'package.json', 'pyproject.toml', 'go.mod', 'pom.xml', 'CMakeLists.txt',
           'requirements.txt', 'build.gradle', 'Makefile', 'AGENTS.md', 'PROGRESS.md', 'README.md',
           'Cargo.lock', 'package-lock.json', 'pnpm-lock.yaml', 'uv.lock', 'build.gradle.kts'}
ignore = {'node_modules', 'target', 'dist', 'build', 'vendor', '__pycache__'}
files = []
errors = []
for base, dirs, names in os.walk(root, onerror=lambda error: errors.append(str(error))):
    folder = Path(base)
    rel = folder.relative_to(root)
    dirs[:] = [d for d in dirs if len(rel.parts) < args.depth and d not in ignore
               and not d.startswith('.') and not (folder / d).is_symlink()
               and not getattr(folder / d, 'is_junction', lambda: False)()]
    files.extend((rel / n).as_posix() for n in names if n in markers or n.endswith(('.csproj', '.sln')))
report = {'os': platform.system(), 'python': platform.python_version(), 'markers': sorted(files), 'errors': errors}
if (root / '.git').exists():
    for key, command in [('head', ['rev-parse', '--short', 'HEAD']), ('changes', ['status', '-sb'])]:
        try:
            result = subprocess.run(['git', '--no-optional-locks', *command], cwd=root,
                                    capture_output=True, timeout=20)
            report[key] = result.stdout.decode('utf8', 'replace').splitlines() if not result.returncode else 'unavailable'
        except (OSError, subprocess.TimeoutExpired):
            report[key] = 'unavailable'
else:
    report['git'] = 'no .git at selected root'
print(json.dumps(report, indent=2))
raise SystemExit(int(bool(errors)))
