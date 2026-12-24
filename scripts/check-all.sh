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

ALL=0
RUST_FILES=()
for f in "${FILES[@]}"; do
  case "$f" in
    Cargo.toml|Cargo.lock|.cargo/*|rust-toolchain*|crates/*/Cargo.toml|apps/*/Cargo.toml)
      # 依赖清单变化可能改变分层与影响范围，保守走全量。
      ALL=1
      ;;
    crates/*/*.md|apps/*/*.md)
      ;;
    crates/*/*|apps/*/*|assets/*)
      RUST_FILES+=("$f")
      ;;
  esac
done

AFFECTED_LIST=()
if [ "$FULL" -eq 0 ] && [ "$ALL" -eq 0 ] && [ "${#RUST_FILES[@]}" -gt 0 ]; then
  if ! packages=$(python -I scripts/affected-packages.py "${RUST_FILES[@]}"); then
    echo "FAIL  无法确定受影响的 Cargo 包" >&2
    exit 1
  fi
  if [ -n "$packages" ]; then
    # Windows Python 的标准输出可能使用 CRLF，Cargo 包名只保留正文。
    packages=${packages//$'\r'/}
    mapfile -t AFFECTED_LIST <<< "$packages"
  fi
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
if [ "$FULL" -eq 1 ] || [ "$ALL" -eq 1 ] || [ "${#FILES[@]}" -eq 0 ]; then
  run "Rust 行数" bash scripts/check-rust-length.sh
else
  run "Rust 行数" bash scripts/check-rust-length.sh --paths "${FILES[@]}"
fi
case " ${FILES[*]} " in
  *" scripts/rust-length/"*|*" scripts/check-rust-length.sh "*)
    run "Rust 行数检查自测" bash scripts/check-rust-length.sh --self-test
    ;;
esac

if [ "$FULL" -eq 1 ] || [ "$ALL" -eq 1 ]; then
  run "cargo clippy" cargo clippy --locked --quiet --all-targets
  run "cargo test" cargo test --locked --quiet
elif [ "${#AFFECTED_LIST[@]}" -eq 0 ]; then
  skip "cargo clippy" "未涉及 Rust 包"
  skip "cargo test" "未涉及 Rust 包"
else
  run "cargo clippy" cargo clippy --locked --quiet --all-targets "${CARGO_SCOPE[@]}"
  run "cargo test" cargo test --locked --quiet "${CARGO_SCOPE[@]}"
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
