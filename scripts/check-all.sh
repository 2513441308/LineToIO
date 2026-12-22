#!/usr/bin/env bash
# 提交前门禁：格式、受影响包的 Clippy/测试、分层、docs、流程文档。
# 默认只跑受影响 crate（含依赖它的下游 crate）；--full 或依赖清单变化时跑工作区全量测试。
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

skip() {
  local name="$1" reason="$2"
  step=$((step + 1))
  echo "==> [$step] $name"
  echo "    SKIP  $reason"
  echo
}

FULL=0
FILES=()
for arg in "$@"; do
  case "$arg" in
    --full) FULL=1 ;;
    -*) echo "未知参数：$arg" >&2; exit 2 ;;
    *) FILES+=("$arg") ;;
  esac
done

# 未显式传入文件时，从工作区变更推断，便于直接运行脚本。
if [ "${#FILES[@]}" -eq 0 ]; then
  if git rev-parse --verify HEAD >/dev/null 2>&1; then
    while IFS= read -r f; do [ -n "$f" ] && FILES+=("$f"); done < <(git diff --name-only HEAD)
  else
    while IFS= read -r f; do [ -n "$f" ] && FILES+=("$f"); done < <(git diff --cached --name-only)
  fi
  while IFS= read -r f; do [ -n "$f" ] && FILES+=("$f"); done < <(git ls-files --others --exclude-standard)
fi

package_name() {
  local manifest="$1/Cargo.toml"
  [ -f "$manifest" ] || return 1
  awk -F'"' '/^name[[:space:]]*=/{print $2; exit}' "$manifest"
}

# 当前 workspace 的直接下游关系；新增 crate 或依赖变更时需同步维护。
direct_dependents() {
  case "$1" in
    lineto-log)    echo "lineto-engine lineto-ui lineto" ;;
    lineto-geom)   echo "lineto-doc lineto-render lineto-io lineto-engine lineto-ui lineto" ;;
    lineto-doc)    echo "lineto-render lineto-io lineto-engine lineto-ui lineto" ;;
    lineto-render) echo "lineto-io lineto-engine lineto-ui lineto" ;;
    lineto-theme)  echo "lineto-ui lineto" ;;
    lineto-io)     echo "lineto-ui lineto" ;;
    lineto-engine) echo "lineto-ui lineto" ;;
    lineto-ui)     echo "lineto" ;;
  esac
}

ALL=0
declare -A AFFECTED=()
for f in "${FILES[@]}"; do
  case "$f" in
    Cargo.toml|Cargo.lock|.cargo/*|rust-toolchain*)
      ALL=1
      ;;
    crates/*/Cargo.toml|apps/*/Cargo.toml)
      # 依赖清单变化可能改变分层与影响范围，保守走全量。
      ALL=1
      ;;
    crates/*/*.md|apps/*/*.md)
      ;;
    crates/*/*)
      rest=${f#crates/}
      crate_dir=${rest%%/*}
      pkg=$(package_name "crates/$crate_dir" || true)
      [ -n "$pkg" ] && AFFECTED["$pkg"]=1
      ;;
    apps/*/*)
      rest=${f#apps/}
      app_dir=${rest%%/*}
      pkg=$(package_name "apps/$app_dir" || true)
      [ -n "$pkg" ] && AFFECTED["$pkg"]=1
      ;;
  esac
done

# 向上游闭包补齐下游 crate，避免只测直接修改的包而漏掉集成方。
changed=1
while [ "$changed" -eq 1 ]; do
  changed=0
  for pkg in "${!AFFECTED[@]}"; do
    for dep in $(direct_dependents "$pkg"); do
      if [ -z "${AFFECTED[$dep]+x}" ]; then
        AFFECTED["$dep"]=1
        changed=1
      fi
    done
  done
done

AFFECTED_LIST=()
if [ "${#AFFECTED[@]}" -gt 0 ]; then
  mapfile -t AFFECTED_LIST < <(printf '%s\n' "${!AFFECTED[@]}" | sort)
fi
CARGO_SCOPE=()
for pkg in "${AFFECTED_LIST[@]}"; do
  [ -n "$pkg" ] && CARGO_SCOPE+=(-p "$pkg")
done

if [ "$FULL" -eq 1 ]; then
  echo "测试范围：全量（--full）"
elif [ "$ALL" -eq 1 ]; then
  echo "测试范围：全量（依赖清单变化）"
elif [ "${#AFFECTED_LIST[@]}" -eq 0 ]; then
  echo "测试范围：未涉及 Rust 包"
else
  echo "测试范围：${AFFECTED_LIST[*]}"
fi
echo

run "cargo fmt" cargo fmt --all --check

if [ "$FULL" -eq 1 ] || [ "$ALL" -eq 1 ]; then
  run "cargo clippy" cargo clippy --quiet --all-targets
  run "cargo test" cargo test --quiet
elif [ "${#AFFECTED_LIST[@]}" -eq 0 ]; then
  skip "cargo clippy" "未涉及 Rust 包"
  skip "cargo test" "未涉及 Rust 包"
else
  run "cargo clippy" cargo clippy --quiet --all-targets "${CARGO_SCOPE[@]}"
  run "cargo test" cargo test --quiet "${CARGO_SCOPE[@]}"
fi

run "crate 分层" bash -c 'bash scripts/check-layers-test.sh && bash scripts/check-layers.sh'
run "docs 文档" python scripts/check-docs.py
run "流程文档" python project-development/scripts/check_skill.py

echo "---"
if [ "$fail" -eq 0 ]; then
  echo "全部通过（$step 项）"
  exit 0
fi
echo "$fail/$step 项失败"
exit 1
