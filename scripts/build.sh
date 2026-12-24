#!/usr/bin/env bash
# 编译 LineToIO 桌面程序（Windows 使用 Git Bash）。
set -euo pipefail

status() {
  local color=$1 label=$2
  shift 2
  if [[ -t 2 && ${TERM:-} != dumb && ! -v NO_COLOR ]]; then
    printf '\e[%sm[%s]\e[0m %s\n' "$color" "$label" "$*" >&2
  else
    printf '[%s] %s\n' "$label" "$*" >&2
  fi
}

choose_profile() {
  local title=$1 default=$2 key highlight
  shift 2
  if (( $# )); then
    if (( $# == 1 )) && [[ $1 == debug || $1 == release ]]; then
      profile=$1
      return
    fi
    status 31 失败 '请输入 debug 或 release，使用 --help 查看用法。'
    return 2
  fi

  profile=$default
  if [[ ! -t 0 || ! -t 1 || ${TERM:-} == dumb ]]; then return; fi

  printf '\n%s\n用 ↑ / ↓ 或数字选择，Enter 执行，0 / Esc 退出。\n' "$title"
  while true; do
    highlight='  '
    if [[ $profile == debug ]]; then highlight='› '; fi
    printf '%s1  Debug\n' "$highlight"
    highlight='  '
    if [[ $profile == release ]]; then highlight='› '; fi
    printf '%s2  Release\n' "$highlight"

    if ! IFS= read -rsn1 key; then key=0; fi
    case $key in
      ''|$'\r') return ;;
      0) profile=''; return ;;
      1) profile=debug ;;
      2) profile=release ;;
      $'\e')
        if ! IFS= read -rsn2 -t 0.15 key; then profile=''; return; fi
        case $key in
          '[A'|'[B'|'OA'|'OB')
            if [[ $profile == debug ]]; then profile=release; else profile=debug; fi
            ;;
        esac ;;
    esac
    printf '\e[2A'
  done
}

prepare_build() {
  local required
  for required in cargo python; do
    if ! command -v "$required" >/dev/null; then
      status 31 失败 "找不到 $required，请先按 README 配置开发环境。"
      return 1
    fi
  done
  cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.."
  mkdir -p -- .tmp
  TMPDIR=$PWD/.tmp
  if command -v cygpath >/dev/null; then TMPDIR=$(cygpath -m "$TMPDIR"); fi
  export TMPDIR TEMP="$TMPDIR" TMP="$TMPDIR"
}

# Cargo 报告实际生成的位置，支持自定义 target 目录和编译目标。
build_executable() {
  local profile=$1 binary=${2:-lineto} executable code
  local -a command=(cargo build --locked -p "$binary" --bin "$binary" --message-format=json-render-diagnostics)
  if [[ $profile == release ]]; then command+=(--release); fi
  status 33 提示 "正在编译 $profile。"
  printf '[命令]' >&2
  printf ' %q' "${command[@]}" >&2
  printf '\n' >&2

  if executable=$("${command[@]}" | python -I -X utf8 -c '
import json
from pathlib import Path
import sys

executable = None
for line in sys.stdin:
    message = json.loads(line)
    if message.get("reason") == "compiler-artifact" and message.get("executable"):
        executable = Path(message["executable"])
if executable and executable.is_file():
    sys.stdout.write(str(executable))
'); then
    if [[ -z $executable ]]; then
      status 31 失败 'Cargo 没有报告可执行文件。'
      return 1
    fi
    printf '%s\n' "$executable"
  else
    code=$?
    status 31 失败 "编译失败（退出码 $code），请查看上方报错。"
    return "$code"
  fi
}

build_main() {
  local profile executable
  if (( $# == 1 )) && [[ $1 == --help || $1 == -h ]]; then
    printf '用法：bash scripts/build.sh [debug|release]\n无参数时打开菜单，默认选中 Debug。\n'
    return
  fi
  choose_profile '编译 LineToIO' debug "$@"
  if [[ -z $profile ]]; then status 33 取消 '已退出编译菜单。'; return; fi
  prepare_build
  executable=$(build_executable "$profile")
  status 32 成功 "编译完成：$executable"
}

if [[ ${BASH_SOURCE[0]} == "$0" ]]; then build_main "$@"; fi
