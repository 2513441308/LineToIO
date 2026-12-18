#!/usr/bin/env bash
# 提交前门禁：依次运行全部项目检查，任一项失败即中止。
set -u
cd "$(dirname "$0")/.." || exit 1
fail=0
step=0

run() {
  local name="$1"
  shift
  step=$((step + 1))
  echo "==> [$step] $name"
  if "$@"; then
    echo "    PASS  $name"
  else
    echo "    FAIL  $name"
    fail=$((fail + 1))
  fi
  echo
}

run "cargo fmt"        cargo fmt --all --check
run "cargo clippy"     cargo clippy --quiet --all-targets
run "cargo test"       cargo test --quiet
run "crate 分层"       bash -c 'bash scripts/check-layers-test.sh && bash scripts/check-layers.sh'
run "docs 文档"        python scripts/check-docs.py
run "流程文档"         python project-development/scripts/check_skill.py

echo "---"
if [ "$fail" -eq 0 ]; then
  echo "全部通过（$step 项）"
  exit 0
fi
echo "$fail/$step 项失败"
exit 1
