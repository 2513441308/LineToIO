#!/usr/bin/env bash
# 分层门禁的离线回归：只替换 cargo 边界，不改真实清单。
set -eu
cd "$(dirname "$0")/.."
cargo() {
  if [ "$LAYER_CASE" = resolution-error ]; then
    echo 'injected dependency resolution error' >&2
    return 101
  fi
  local package=""
  while [ "$#" -gt 0 ]; do
    if [ "$1" = -p ]; then package="$2"; break; fi
    shift
  done
  printf '%s v0.0.1\n' "$package"
  if [ "$LAYER_CASE" = forbidden-layer ] && [ "$package" = lineto-geom ]; then
    echo 'lineto-engine v0.0.1'
  elif [ "$LAYER_CASE" = forbidden-egui ] && [ "$package" = lineto-theme ]; then
    echo '└── egui v0.36.2'
  fi
}
export -f cargo
fail=0
for LAYER_CASE in clean resolution-error forbidden-layer forbidden-egui; do
  export LAYER_CASE
  status=0
  output=$(bash scripts/check-layers.sh 2>&1) || status=$?
  if { [ "$LAYER_CASE" = clean ] && [ "$status" -eq 0 ]; } ||
     { [ "$LAYER_CASE" != clean ] && [ "$status" -ne 0 ]; }; then
    echo "PASS $LAYER_CASE"
  else
    echo "FAIL $LAYER_CASE (exit $status)"
    echo "$output"
    fail=$((fail + 1))
  fi
done
exit "$fail"
