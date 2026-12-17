#!/usr/bin/env bash
# 安装 Git 钩子。克隆仓库后运行一次即可。
set -u
cd "$(dirname "$0")/.." || exit 1

if [ ! -d .git ]; then
  echo "这不是 Git 仓库，无法安装钩子。"
  exit 1
fi

cp scripts/pre-commit .git/hooks/pre-commit || exit 1
chmod +x .git/hooks/pre-commit 2>/dev/null
echo "已安装 .git/hooks/pre-commit"
echo "跳过检查：git commit --no-verify"
