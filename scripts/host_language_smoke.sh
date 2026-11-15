#!/bin/sh
set -eu

repo=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cargo build --manifest-path "$repo/Cargo.toml" --example json_host
# Honour an overridden target dir (ephemeral/CI build layouts).
cargo_target_dir=${CARGO_TARGET_DIR:-$repo/target}
host="$cargo_target_dir/debug/examples/json_host"
source="$repo/examples/host_bound_controls.ame"

(cd "$repo/go" && go test ./... && go run ./examples/roundtrip "$host" "$source")
(cd "$repo/javascript" && npm test && node example.mjs "$host" "$source")
if command -v javac >/dev/null 2>&1 && command -v java >/dev/null 2>&1 \
  && javac -version >/dev/null 2>&1 && java -version >/dev/null 2>&1; then
  classes=$(mktemp -d)
  trap 'rm -rf "$classes"' EXIT
  mkdir -p "$classes"
  javac -d "$classes" "$repo"/java/src/main/java/ui/ame/*.java
  java -cp "$classes" ui.ame.Example "$host" "$source"
else
  echo "Skipped Java adapter smoke: a JDK is not installed."
fi
