"""Check local Markdown links, skill metadata, route coverage and Python syntax."""
import ast
import re
from pathlib import Path

root = Path(__file__).resolve().parents[1]
main = (root / 'SKILL.md').read_text(encoding='utf8')
errors = []
entries = list(root.rglob('SKILL.md'))
for path in root.rglob('*.md'):
    text = path.read_text(encoding='utf8')
    if path.name == 'SKILL.md':
        if not text.startswith(f'---\nname: {path.parent.name}\ndescription: ') or '\n---\n' not in text:
            errors.append(f'Invalid metadata: {path}')
        if path.parent != root and path.relative_to(root).as_posix() not in main:
            errors.append(f'Unlisted skill: {path}')
    for link in re.findall(r'\]\(([^)]+)\)', text):
        target = (path.parent / link.split('#')[0]).resolve()
        if not target.is_relative_to(root) or not target.is_file():
            errors.append(f'{path}: {link}')
for path in root.rglob('*.py'):
    ast.parse(path.read_text(encoding='utf8'), filename=str(path))
print(f'{len(entries)} skill entries, {len(errors)} issues')
for issue in errors:
    print(issue)
raise SystemExit(int(bool(errors)))
