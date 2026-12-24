#!/usr/bin/env bash
set -eu
cd "$(dirname "$0")/.."
mkdir -p .tmp
export TEMP="$PWD/.tmp" TMP="$PWD/.tmp" TMPDIR="$PWD/.tmp"
manifest=scripts/rust-length/Cargo.toml
if [ "${1:-}" = --self-test ] && [ "$#" -eq 1 ]; then
  cargo fmt --manifest-path "$manifest" --check
  exec cargo test --quiet --locked --manifest-path "$manifest" --target-dir .tmp/rust-length-target
fi
exec cargo run --quiet --locked --manifest-path "$manifest" \
  --target-dir .tmp/rust-length-target -- "$@"
