#!/usr/bin/env bash
# 安全安装仓库自带的钩子，遇到不同内容的已有钩子则拒绝覆盖。
set -eu
cd "$(dirname "$0")/.."
hooks=$(git rev-parse --git-path hooks)
mkdir -p "$hooks"
for name in pre-commit post-commit; do
  if [ -f "$hooks/$name" ] && ! cmp -s "scripts/$name" "$hooks/$name"; then
    # 唯一允许自动升级的旧仓库版本。Git 按源文件规则归一化 Windows 换行。
    if [ "$name" = pre-commit ] &&
      [ "$(git hash-object --path=scripts/pre-commit "$hooks/$name")" = 16dd39b14013d6a42240bef2bbee8647325bfbd4 ]; then
      continue
    fi
    echo "拒绝覆盖已有钩子：$hooks/$name；请先人工核对并合并。" >&2
    exit 1
  fi
done
for name in pre-commit post-commit; do
  cp "scripts/$name" "$hooks/$name"
  chmod +x "$hooks/$name"
done
python -I scripts/auto-version.py init
echo "已安装提交门禁与每两次提交推送钩子；未改变其他 Git 配置。"
