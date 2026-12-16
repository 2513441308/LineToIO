#!/usr/bin/env bash
# 检查开发环境是否满足构建要求。
set -u
fail=0

check() {
  local name="$1" cmd="$2"
  if output=$(eval "$cmd" 2>&1); then
    echo "OK    $name: $(echo "$output" | head -1)"
  else
    echo "FAIL  $name"
    fail=$((fail+1))
  fi
}

check "rustc"   "rustc --version"
check "cargo"   "cargo --version"
check "rustup"  "rustup show active-toolchain"
check "git"     "git --version"
check "python"  "python --version"

host=$(rustc -vV 2>/dev/null | awk '/^host:/ {print $2}')
echo "INFO  host triple: ${host:-unknown}"
case "$host" in
  *-msvc)
    if vswhere="/c/Program Files (x86)/Microsoft Visual Studio/Installer/vswhere.exe"; [ -f "$vswhere" ] || vswhere="D:/Program Files (x86)/Microsoft Visual Studio/Installer/vswhere.exe"; [ -f "$vswhere" ]; then
      path=$(MSYS_NO_PATHCONV=1 "$vswhere" -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath 2>/dev/null)
      if [ -n "$path" ]; then
        echo "OK    MSVC: $(echo "$path" | head -1)"
      else
        echo "FAIL  MSVC build tools not found"
        fail=$((fail+1))
      fi
    else
      echo "WARN  vswhere not found; cannot verify MSVC"
    fi
    ;;
esac

if cargo check --quiet >/dev/null 2>&1; then
  echo "OK    cargo check"
else
  echo "FAIL  cargo check"
  fail=$((fail+1))
fi

echo "---"
echo "$fail issue(s)"
exit "$([ "$fail" -eq 0 ] && echo 0 || echo 1)"
