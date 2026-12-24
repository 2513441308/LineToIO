#!/usr/bin/env bash
# 检查 crate 分层：下层不得依赖上层，且 ui 是唯一允许依赖 egui 的 crate。
set -u
cd "$(dirname "$0")/.." || exit 1
fail=0

# 允许的依赖方向：crate -> 它允许依赖的 crate 列表
# lineto-theme 是最底层的纯数据 crate，任何 crate 都可以依赖它。
declare -A allowed
allowed[lineto-theme]=""
allowed[lineto-geom]=""
allowed[lineto-doc]="lineto-geom"
allowed[lineto-render]="lineto-geom lineto-doc lineto-theme"
allowed[lineto-io]="lineto-geom lineto-doc lineto-render lineto-theme lineto-log"
# 日志上下文与格式化只依赖 tracing，不依赖任何业务 crate。
allowed[lineto-log]=""
allowed[lineto-automation]="lineto-doc lineto-engine lineto-geom lineto-io lineto-log lineto-render"
allowed[lineto-cli]="lineto-automation lineto-log"
allowed[lineto-engine]="lineto-geom lineto-doc lineto-render lineto-theme lineto-log"
allowed[lineto-ui]="lineto-geom lineto-doc lineto-render lineto-engine lineto-io lineto-theme lineto-log"
allowed[lineto]="lineto-geom lineto-doc lineto-render lineto-io lineto-engine lineto-ui lineto-theme lineto-log lineto-automation"

for crate in "${!allowed[@]}"; do
  if ! tree=$(cargo tree --locked -p "$crate" --depth 1 --prefix none); then
    echo "FAIL  $crate 无法解析依赖，分层检查未完成"
    fail=$((fail+1))
    continue
  fi
  deps=$(printf '%s\n' "$tree" | grep -oE '^lineto-[a-z]+|^lineto v' | sed 's/ v$//' | sort -u)
  for dep in $deps; do
    [ "$dep" = "$crate" ] && continue
    case " ${allowed[$crate]} " in
      *" $dep "*) ;;
      *)
        echo "FAIL  $crate 依赖了不允许的 $dep"
        fail=$((fail+1))
        ;;
    esac
  done
done

# 除 ui 和 apps/lineto 外，任何 crate 都不应引入 egui。
for crate in lineto-log lineto-theme lineto-geom lineto-doc lineto-render lineto-io lineto-engine lineto-automation lineto-cli; do
  if ! tree=$(cargo tree --locked -p "$crate"); then
    echo "FAIL  $crate 无法解析依赖，egui 隔离检查未完成"
    fail=$((fail+1))
    continue
  fi
  if printf '%s\n' "$tree" | grep -qE '^\W*egui v'; then
    echo "FAIL  $crate 引入了 egui，只有 lineto-ui 可以使用"
    fail=$((fail+1))
  fi
done

echo "---"
echo "$fail 处分层问题"
exit "$([ "$fail" -eq 0 ] && echo 0 || echo 1)"
