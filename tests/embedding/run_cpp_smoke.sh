#!/bin/sh
set -eu

repo=$(CDPATH= cd -- "$(dirname -- "$0")/../.." && pwd)
cargo build --manifest-path "$repo/Cargo.toml" --lib
cargo_target_dir=${CARGO_TARGET_DIR:-$repo/target}

case "$(uname -s)" in
  Darwin)
    c++ -std=c++17 -I"$repo/include" "$repo/tests/embedding/cpp_smoke.cpp" \
      -L"$cargo_target_dir/debug" -lame_ui -Wl,-rpath,"$cargo_target_dir/debug" \
      -o "$cargo_target_dir/debug/ame_cpp_smoke"
    ;;
  Linux)
    c++ -std=c++17 -I"$repo/include" "$repo/tests/embedding/cpp_smoke.cpp" \
      -L"$cargo_target_dir/debug" -lame_ui -Wl,-rpath,"$cargo_target_dir/debug" \
      -o "$cargo_target_dir/debug/ame_cpp_smoke"
    ;;
  *) echo "Set up the platform linker invocation for this OS." >&2; exit 2 ;;
esac
"$cargo_target_dir/debug/ame_cpp_smoke"
