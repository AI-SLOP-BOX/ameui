#!/bin/sh
# Check that every stand-alone `.ame` application example compiles.
# Module files without an `app` declaration (for example `theme.ame`) are
# validated transitively by the examples that `import` them, because
# `amec check` requires a full app source.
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
