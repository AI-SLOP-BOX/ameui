#!/bin/sh
# Check that every stand-alone `.ame` application example compiles, and also
# validate that the Rust examples build cleanly. Rust examples are not
# referenced by any lib test (they are entry points), so this script is the
# only gate that catches bitrot there.
set -e
cd "$(dirname "$0")/.."

if [ -n "$AMEC" ]; then
    amec_cmd="$AMEC"
else
    # Build once, then reuse the cached binary for every example.
    cargo build --locked --quiet --bin amec
    amec_cmd="cargo run --locked --quiet --bin amec"
fi

failed=0
for file in examples/*.ame; do
    grep -qE '^app ' "$file" || continue
    if ! $amec_cmd check "$file" >/dev/null 2>&1; then
        echo "amec check failed: $file"
        failed=$((failed + 1))
    fi
done

if [ "$failed" -ne 0 ]; then
    echo "$failed example(s) failed amec check"
    exit 1
fi
echo "All stand-alone examples pass amec check"
# Rust examples are not referenced by lib tests, so they can silently break
# unless this script builds them too.
cargo check --locked --examples >/dev/null 2>&1 || { echo "cargo check --examples failed"; exit 1; }
echo "cargo check --examples passed"
