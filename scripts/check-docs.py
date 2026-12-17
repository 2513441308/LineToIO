"""检查 docs/ 的链接、命名、目录说明和索引一致性。

用法：
    python scripts/check-docs.py [--root 仓库根目录]

检查项：
    1. 相对链接可解析（支持 #锚点，忽略 http/https/mailto 等外部链接）
    2. 记录文件命名符合 YYYY-MM-DD-<主题>.md
    3. 每个文档子目录有 README.md
    4. docs/README.md 的索引表与实际文件双向一致

退出码 0 表示全部通过，1 表示发现问题，2 表示参数或路径错误。
"""
import argparse
import re
import sys
from pathlib import Path

# Windows 终端默认 GBK，强制 UTF-8 输出，避免中文变成乱码。
if hasattr(sys.stdout, 'reconfigure'):
    sys.stdout.reconfigure(encoding='utf-8', errors='replace')
    sys.stderr.reconfigure(encoding='utf-8', errors='replace')

# 这些子目录下的非 README 文档必须是 YYYY-MM-DD-<主题>.md
RECORD_DIRS = ['proposals', 'changes', 'issues', 'handoff']
RECORD_NAME = re.compile(r'^\d{4}-\d{2}-\d{2}-[^/]+\.md$')
LINK = re.compile(r'\[[^\]]*\]\(([^)]+)\)')
EXTERNAL = ('http://', 'https://', 'mailto:', 'tel:', '#')

# 索引表里用反引号包裹的记录文件名，例如 `2026-12-16-initial-vision.md`。
# 只认带日期前缀的名字，避免把命名规则示例、README.md 等当成索引项。
INDEXED = re.compile(r'`(\d{4}-\d{2}-\d{2}-[^`/]+\.md)`')


def rel(path: Path, root: Path) -> str:
    """相对路径，统一成 POSIX 分隔符。"""
    try:
        return path.relative_to(root).as_posix()
    except ValueError:
        return path.as_posix()


def strip_code(text):
    """去掉围栏代码块和行内代码，避免把示例语法当成真链接。"""
    text = re.sub(r'^```.*?^```', '', text, flags=re.S | re.M)
    text = re.sub(r'`[^`\n]*`', '', text)
    return text


def check_links(md_files, root, errors):
    """检查 Markdown 相对链接目标存在。"""
    for path in md_files:
        text = strip_code(path.read_text(encoding='utf8'))
        for target in LINK.findall(text):
            target = target.split('#', 1)[0].strip()
            if not target or target.startswith(EXTERNAL):
                continue
            # 去掉可选的 title，例如 (path "标题")
            target = target.split()[0]
            resolved = (path.parent / target).resolve()
            if not resolved.exists():
                errors.append(f'{rel(path, root)}: 链接目标不存在 -> {target}')
            elif not resolved.is_relative_to(root.resolve()):
                errors.append(f'{rel(path, root)}: 链接指向仓库外 -> {target}')


def check_naming(docs, root, errors):
    """检查记录文件命名。"""
    for dirname in RECORD_DIRS:
        folder = docs / dirname
        if not folder.is_dir():
            errors.append(f'{rel(folder, root)}: 目录不存在')
            continue
        for path in sorted(folder.glob('*.md')):
            if path.name == 'README.md':
                continue
            if not RECORD_NAME.match(path.name):
                errors.append(
                    f'{rel(path, root)}: 命名不符 YYYY-MM-DD-<主题>.md'
                )


def check_readmes(docs, root, errors):
    """每个文档子目录必须带 README.md。"""
    for folder in sorted(p for p in docs.rglob('*') if p.is_dir()):
        if (folder / 'README.md').is_file():
            continue
        # 只有含 Markdown 的目录才要求说明文件
        if any(folder.glob('*.md')):
            errors.append(f'{rel(folder, root)}: 缺少 README.md')


def check_index(docs, root, errors):
    """索引表与实际文件双向一致。"""
    index = docs / 'README.md'
    if not index.is_file():
        errors.append('docs/README.md: 文件不存在')
        return
    text = index.read_text(encoding='utf8')
    listed = set(INDEXED.findall(text))

    actual = set()
    for dirname in RECORD_DIRS:
        folder = docs / dirname
        if not folder.is_dir():
            continue
        for path in folder.glob('*.md'):
            if path.name != 'README.md':
                actual.add(path.name)

    for name in sorted(listed - actual):
        errors.append(f'docs/README.md: 索引列出了不存在的文件 -> {name}')
    for name in sorted(actual - listed):
        errors.append(f'docs/README.md: 实际文件未登记进索引 -> {name}')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--root', type=Path, default=Path(__file__).resolve().parents[1])
    args = parser.parse_args()

    root = args.root.resolve()
    docs = root / 'docs'
    if not docs.is_dir():
        print(f'找不到 docs 目录：{docs}')
        raise SystemExit(2)

    md_files = sorted(docs.rglob('*.md'))
    errors = []
    check_links(md_files, root, errors)
    check_naming(docs, root, errors)
    check_readmes(docs, root, errors)
    check_index(docs, root, errors)

    print(f'{len(md_files)} 个 Markdown，{len(errors)} 个问题')
    for issue in errors:
        print(issue)
    raise SystemExit(int(bool(errors)))


if __name__ == '__main__':
    try:
        main()
    except OSError as error:
        print(f'运行错误：{error}')
        raise SystemExit(2) from error
