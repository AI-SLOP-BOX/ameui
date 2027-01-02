#!/bin/sh
# Check that every stand-alone `.ame` application example compiles, and also
# validate that the Rust examples build cleanly. Rust examples are not
# referenced by any lib test (they are entry points), so this script is the
# only gate that catches bitrot there.
set -eu
cd "$(dirname "$0")/.."

# REQ-...: environment health is checked and remediated before every example
# gate, so a full disk or a dead SSH relay is reported (and cleaned) before it
# can masquerade as a compile failure. Set AMEUI_PREFLIGHT=0 to opt out.
if [ "${AMEUI_PREFLIGHT:-1}" = "1" ] && [ -x scripts/preflight.sh ]; then
    scripts/preflight.sh || true
fi

if [ -n "${AMEC:-}" ]; then
    amec_path="$AMEC"
else
    # Build once, then reuse the cached binary for every example. On hosts
    # without network access (for example a headless sandbox) fall back to
    # --offline so the build still produces a usable amec.
    # Honor cargo's configured target dir so hosts that redirect builds out
    # of the project (e.g. Mac ~/.cargo config) produce a path that exists.
    amec_path="$(cargo metadata --no-deps --format-version 1 2>/dev/null \
        | python3 -c 'import json, sys; print(json.load(sys.stdin)["target_directory"] + "/debug/amec")' \
        || echo target/debug/amec)"
    if cargo build --locked --offline -p amec --bin amec >/dev/null 2>&1; then
        cargo build --locked --offline -p amec --bin amec
    elif cargo build --locked -p amec --bin amec >/dev/null 2>&1; then
        cargo build --locked -p amec --bin amec
    else
        echo "check_examples.sh: could not build amec; set AMEC=/path/to/amec" >&2
        exit 1
    fi
    # Use the freshly built binary directly instead of `cargo run`, which
    # would re-evaluate the fingerprint and may recompile inside every
    # example iteration on hosts with unstable target dirs.
fi

failed=0
for file in examples/*.ame; do
    grep -qE '^app ' "$file" || continue
    if ! "$amec_path" check "$file" >/dev/null 2>&1; then
        echo "amec check failed: $file"
        failed=$((failed + 1))
    fi
done

if [ "$failed" -ne 0 ]; then
    echo "$failed example(s) failed amec check"
    exit 1
fi
echo "All stand-alone examples pass amec check"

# Headless measure is stricter than amec check: it catches lazy-host contract
# issues, invalid RelativeFrame fractions, and widget combinations the checker
# cannot diagnose statically. Lazy virtual lists require a host-pushed window
# before their tree can be built, so skip them; everything else must measure
# cleanly or CI is red.
# Measure twice: once at the authored viewport, once in a narrow viewport to
# pin regressions in the REQ-199/200 overflow class. Some examples truncate
# at very narrow sizes; only ones fully exercisable headless are kept.
measure_failed=0
for file in examples/*.ame; do
    grep -qE '^app ' "$file" || continue
    if grep -qE '(lazy: *true)' "$file"; then
        # LazyVirtualList / HorizontalVirtualList rely on a host-pushed
        # window; measure cannot run without the host, so skip.
        continue
    fi
    err_file="$(mktemp)"
    for args in "" "--width 400 --height 240"; do
        out=""
        if out="$("$amec_path" measure "$file" $args 2>"$err_file")" \
            && [ -n "$out" ] \
            && printf '%s' "$out" | python3 -c 'import json, sys; d = json.load(sys.stdin); assert isinstance(d, dict); assert d.get("overflow_assertions_passed") and d.get("paint_clip_assertions_passed"), "layout-overflow regression at %s" % d.get("window_title")' 2>/dev/null; then
            continue
        fi
        echo "amec measure failed (at $args): $file" >&2
        printf '%s\n' "$out" >&2
        cat "$err_file" >&2
        measure_failed=$((measure_failed + 1))
    done
    rm -f "$err_file"
done
if [ "$measure_failed" -ne 0 ]; then
    echo "$measure_failed example(s) failed amec measure"
    exit 1
fi
echo "All stand-alone examples pass amec measure"

# REQ-385 phase 1 — keep the wasm32-unknown-unknown compilation gate green.
# The Linux CI box and linked development hosts both need the wasm-std target;
# install it on demand so a fresh box passes without a manual step.
echo "Checking wasm32-unknown-unknown compilation"
if ! rustup target list --installed 2>/dev/null | grep -q '^wasm32-unknown-unknown$'; then
    if ! rustup target add wasm32-unknown-unknown >/dev/null 2>&1; then
        echo "WARN: wasm32-unknown-unknown target not installed and could not be fetched; skipping wasm check" >&2
    else
        cargo check --locked --offline --target wasm32-unknown-unknown --lib >/dev/null 2>&1 || { echo "cargo check --target wasm32-unknown-unknown (lib) failed" >&2; exit 1; }
        cargo check --locked --offline --target wasm32-unknown-unknown --examples >/dev/null 2>&1 || { echo "cargo check --target wasm32-unknown-unknown (examples) failed" >&2; exit 1; }
        echo "cargo check --target wasm32-unknown-unknown passed"
    fi
else
    cargo check --locked --offline --target wasm32-unknown-unknown --lib >/dev/null 2>&1 || { echo "cargo check --target wasm32-unknown-unknown (lib) failed" >&2; exit 1; }
    cargo check --locked --offline --target wasm32-unknown-unknown --examples >/dev/null 2>&1 || { echo "cargo check --target wasm32-unknown-unknown (examples) failed" >&2; exit 1; }
    echo "cargo check --target wasm32-unknown-unknown passed"
fi

# A-12: guard against doc references to schema files that no longer exist.
# Docs that pin a `vNN.schema.json` version name must keep pointing at the real
# file; CI fails if a doc drifts from the implementation.
echo "Checking doc references to versioned schema files"
doc_bad=0
for doc in docs/*.md README.md kotlin/README.md; do
    [ -f "$doc" ] || continue
    for ref in $(grep -oE 'ame-view-tree-v[0-9]+\.schema\.json' "$doc" | sort -u); do
        if [ ! -f "schemas/$ref" ] && [ ! -f "schemas/archive/$ref" ] && [ ! -f "docs/history/schemas/$ref" ]; then
            echo "  stale schema reference in $doc: $ref" >&2
            doc_bad=$((doc_bad + 1))
        fi
    done
done
if [ "$doc_bad" -ne 0 ]; then
    echo "$doc_bad doc schema reference(s) point at missing files" >&2
    exit 1
fi

# The six shipped host adapters (JS, Go, Java, Kotlin, Swift, Python) each keep
# their own copy of `ViewTree::CURRENT_VERSION` and `HOST_PROTOCOL_VERSION`.
# They live outside the cargo workspace, so no Rust test can see them drift; a
# stale copy makes the adapter reject every real runtime handshake. Every one of
# them was stuck on tree v77 when the engine moved to v80, so this gate is not
# theoretical.
echo "Checking host adapter wire versions"
python3 scripts/check_adapter_versions.py --self-test >/dev/null
python3 scripts/check_adapter_versions.py

# Rust examples are not referenced by lib tests, so they can silently break
# unless this script builds them too.
cargo check --locked --examples >/dev/null 2>&1 || { echo "cargo check --examples failed"; exit 1; }
echo "cargo check --examples passed"

# Rust examples also carry their own unit tests (host protocol round trips,
# host-side harness flows). Clippy and cargo check never execute them, so a
# bitrotten fixture or validator regression used to go unnoticed until
# someone ran `cargo test --examples` locally. Run them here; keep the
# online fallback for hosts whose registry cache is incomplete.
if ! cargo test --locked --offline --examples >/dev/null 2>&1; then
    if ! cargo test --locked --examples; then
        echo "cargo test --examples failed" >&2
        exit 1
    fi
fi
echo "cargo test --examples passed"

# The six `#[cfg(test)]` modules under src/bin (34 tests as of REQ-716) and
# the `amec` binary crate's unit tests are neither `--lib` nor `--examples`,
# so without this gate they never run in CI.
if ! cargo test --locked --offline --workspace --bins >/dev/null 2>&1; then
    if ! cargo test --locked --workspace --bins; then
        echo "cargo test --bins failed" >&2
        exit 1
    fi
fi
echo "cargo test --bins passed"

# The integration test targets are neither --lib, --examples nor --bins, so a
# struct field addition (TextSpan.color) broke `measurement` for weeks while
# CI stayed green. C2 in ACCEPTANCE.md names these targets explicitly; run the
# same set here so push and acceptance cannot disagree.
for test_target in measurement acceptance_dead_capability; do
    if ! cargo test --locked --offline --test "$test_target" >/dev/null 2>&1; then
        if ! cargo test --locked --test "$test_target"; then
            echo "cargo test --test $test_target failed" >&2
            exit 1
        fi
    fi
done
for test_target in codegen_cli cli_e2e cli_ime_escape; do
    if ! cargo test --locked --offline -p amec --test "$test_target" >/dev/null 2>&1; then
        if ! cargo test --locked -p amec --test "$test_target"; then
            echo "cargo test -p amec --test $test_target failed" >&2
            exit 1
        fi
    fi
done
echo "cargo test integration targets passed"

# REQ-716: a failing quality audit must name itself. The probe deliberately
# has an unlabeled Slider, so `--assert-a11y-complete` must fail and report
# "a11y_complete" rather than blaming --max-changed-ratio.
qerr="$(mktemp)"
if "$amec_path" measure tests/fixtures/quality_audit_probe.ame \
    --assert-a11y-complete >/dev/null 2>"$qerr"; then
    echo "quality audit probe unexpectedly passed" >&2
    rm -f "$qerr"
    exit 1
fi
if ! grep -q "a11y_complete" "$qerr"; then
    echo "quality audit failure was not reported by name" >&2
    cat "$qerr" >&2
    rm -f "$qerr"
    exit 1
fi
rm -f "$qerr"
echo "quality audit failures name the failing audit"

# REQ-717: the negative probe above proves failures are named; this positive
# pin proves a real example can pass `--assert-a11y-complete`. REQ-714 added
# three sliders without accessible names, and no gate noticed.
if ! "$amec_path" measure examples/slider_style.ame \
    --assert-a11y-complete >/dev/null 2>&1; then
    echo "slider_style example failed the a11y completeness audit" >&2
    exit 1
fi
echo "slider_style example passes the a11y completeness audit"

# REQ-717: jitter is a passive re-measurement. Running it after --sweep-scroll
# compared pre-scroll bounds with post-scroll bounds, so every scrollable
# example falsely failed when both flags were set. This example passed
# --assert-no-jitter alone but fails the combination before the fix.
if ! "$amec_path" measure examples/table_column_widths.ame \
    --sweep-scroll --assert-no-jitter >/dev/null 2>&1; then
    echo "combined scroll-sweep and jitter audit failed" >&2
    exit 1
fi
echo "scroll sweep and jitter audits compose correctly"

# REQ-718: the remaining audit flags had no end-to-end pin at all. These two
# fixtures make the contrast floor and missing-glyph budget deterministic:
# both fail with a budget of zero, pass with an allowance, and the contrast
# floor can be relaxed explicitly. `--dump-a11y` must put the audit in the
# JSON report; `--gpu` is covered by src/testing/gpu_probe.rs unit tests.
qerr="$(mktemp)"
if "$amec_path" measure tests/fixtures/quality_contrast_probe.ame \
    --max-low-contrast-texts 0 >/dev/null 2>"$qerr"; then
    echo "contrast probe unexpectedly passed" >&2
    rm -f "$qerr"
    exit 1
fi
if ! grep -q "text_contrast" "$qerr"; then
    echo "contrast failure was not reported by name" >&2
    cat "$qerr" >&2
    rm -f "$qerr"
    exit 1
fi
if ! "$amec_path" measure tests/fixtures/quality_contrast_probe.ame \
    --max-low-contrast-texts 1 >/dev/null 2>&1; then
    echo "contrast allowance was not honoured" >&2
    rm -f "$qerr"
    exit 1
fi
if ! "$amec_path" measure tests/fixtures/quality_contrast_probe.ame \
    --max-low-contrast-texts 0 --min-contrast-ratio 1.0 >/dev/null 2>&1; then
    echo "custom contrast ratio was not honoured" >&2
    rm -f "$qerr"
    exit 1
fi

if "$amec_path" measure tests/fixtures/quality_glyph_probe.ame \
    --assert-no-missing-glyphs >/dev/null 2>"$qerr"; then
    echo "missing-glyph probe unexpectedly passed" >&2
    rm -f "$qerr"
    exit 1
fi
if ! grep -q "missing_glyphs" "$qerr"; then
    echo "missing-glyph failure was not reported by name" >&2
    cat "$qerr" >&2
    rm -f "$qerr"
    exit 1
fi
if ! "$amec_path" measure tests/fixtures/quality_glyph_probe.ame \
    --max-missing-glyphs 3 >/dev/null 2>&1; then
    echo "missing-glyph allowance was not honoured" >&2
    rm -f "$qerr"
    exit 1
fi
rm -f "$qerr"

if ! "$amec_path" measure examples/slider_style.ame --dump-a11y 2>/dev/null \
    | python3 -c 'import json, sys; assert json.load(sys.stdin).get("a11y_audit")'; then
    echo "--dump-a11y did not record the accessibility audit" >&2
    exit 1
fi
echo "contrast, glyph and a11y dump flags are pinned"

# REQ-559: `amec record` must produce a real, lossless frame sequence from a
# headless `.ame` render. Two frames keep this gate cheap while still proving
# the recorder, harness and PNG writer are wired end to end.
record_dir="$(mktemp -d)"
if ! "$amec_path" record examples/ameui_showcase.ame --out-dir "$record_dir" \
    --fps 30 --frames 2 --width 320 --height 200 >/dev/null 2>&1; then
    echo "amec record failed" >&2
    rm -rf "$record_dir"
    exit 1
fi
record_count="$(find "$record_dir" -maxdepth 1 -name 'frame_*.png' | wc -l | tr -d ' ')"
rm -rf "$record_dir"
if [ "$record_count" != "2" ]; then
    echo "amec record produced $record_count frames, expected 2" >&2
    exit 1
fi
echo "amec record produces real PNG frame sequences"
