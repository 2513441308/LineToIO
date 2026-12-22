"""根据 Cargo 工作区声明选择改动包及其下游包。"""
import json
from pathlib import Path
import subprocess
import sys


def affected_packages(metadata, files, root):
    members = set(metadata["workspace_members"])
    packages = {
        Path(package["manifest_path"]).parent.resolve(): package
        for package in metadata["packages"]
        if package["id"] in members
    }
    dependencies = {
        folder: {Path(dep["path"]).resolve() for dep in package["dependencies"] if dep.get("path")}
        for folder, package in packages.items()
    }
    affected = set()
    for file in files:
        source = (root / file).resolve()
        affected.update(folder for folder in packages if source.is_relative_to(folder))
        # 随包资源由桌面入口布置，UI 读取字体目录约定。
        if source.is_relative_to(root / "assets"):
            affected.update(folder for folder in (root / "apps/lineto", root / "crates/ui")
                            if folder in packages)
    while True:
        dependents = {folder for folder, upstream in dependencies.items() if upstream & affected}
        if dependents <= affected:
            return sorted(packages[folder]["name"] for folder in affected)
        affected.update(dependents)


def main():
    root = Path(__file__).resolve().parent.parent
    output = subprocess.check_output(
        ["cargo", "metadata", "--locked", "--format-version", "1", "--no-deps"], cwd=root,
    )
    for name in affected_packages(json.loads(output), sys.argv[1:], root):
        print(name)


if __name__ == "__main__":
    main()
