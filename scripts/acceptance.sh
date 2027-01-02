#!/usr/bin/env bash
# Acceptance gate for AmeUI (see ACCEPTANCE.md). Every verification entrypoint
# starts with preflight; this script aggregates the full bar so a hand-off can
# be checked with one command.
set -u
REPO_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$REPO_ROOT"

LINUX_HOST="${AMEUI_LINUX_HOST:-aislopbox@192.168.0.21}"
LOCAL=0
[ "$(uname -s)" = "Linux" ] && [ "$(id -un)" = "aislopbox" ] && LOCAL=1
if [ "$LOCAL" = "1" ]; then
    REMOTE_DIR="${AMEUI_REMOTE_DIR:-$REPO_ROOT}"
else
    REMOTE_DIR="${AMEUI_REMOTE_DIR:-/home/aislopbox/work/ameui}"
fi
REMOTE_BIN="${REMOTE_DIR}/target/debug/examples"
case "$REMOTE_DIR" in
    '~/'*) REMOTE_DIR_Q="\"\$HOME/${REMOTE_DIR#\~/}\"" ;;
    *) REMOTE_DIR_Q=$(printf '%q' "$REMOTE_DIR") ;;
esac

fail=0
record() {
    if [ "$1" = "0" ]; then
        printf 'PASS  %s\n' "$2"
    else
        printf 'FAIL  %s\n' "$2"
        fail=1
    fi
}

printf '=== preflight ===\n'
scripts/preflight.sh || true

if [ "$LOCAL" = "1" ]; then
    run_cargo() { sh -c "cd $REMOTE_DIR_Q && $*"; }
else
    run_cargo() {
        timeout 600 ssh -o BatchMode=yes -o ConnectTimeout=15 \
            -o ServerAliveInterval=5 -o ServerAliveCountMax=3 "$LINUX_HOST" \
            "cd $REMOTE_DIR_Q && $*" 2>/dev/null
    }
fi

# A builder shared with other agents can be overloaded (load > 200) to the
# point where even SSH banners time out. Do not report those transport failures
# as capability failures: wait briefly, then skip with an explicit status.
if [ "$LOCAL" = "0" ]; then
    ready=1
    for attempt in 1 2 3 4; do
        load=$(timeout 30 ssh -o BatchMode=yes -o ConnectTimeout=8 "$LINUX_HOST" \
            'uptime | sed "s/.*load average: //" | cut -d, -f1' 2>/dev/null | tr -d ' ')
        if [ -n "$load" ]; then
            awk -v l="$load" 'BEGIN { exit !(l < 60) }' && ready=0 && break
        fi
        printf 'WARN  builder busy (load=%s), waiting (%s/4)\n' "${load:-unknown}" "$attempt"
        sleep 30
    done
    if [ "$ready" -ne 0 ]; then
        printf 'ACCEPTANCE: SKIPPED (Linux builder overloaded; no false results)\n'
        exit 2
    fi
fi

printf '=== C2/C3/C5/C6: tests and gates ===\n'
run_cargo 'cargo test --offline -j 2 --lib -q' >/dev/null 2>&1
record $? "lib"
run_cargo 'cargo test --offline -j 2 --test measurement -q' >/dev/null 2>&1
record $? "measurement"
run_cargo 'cargo test --offline -j 2 -p amec --test codegen_cli -q' >/dev/null 2>&1
record $? "codegen_cli"
run_cargo 'cargo test --offline -j 2 -p amec --test cli_e2e -q' >/dev/null 2>&1
record $? "cli_e2e"
run_cargo 'cargo test --offline -j 2 -p amec --test cli_ime_escape -q' >/dev/null 2>&1
record $? "cli_ime_escape"
run_cargo 'cargo test --offline -j 2 --test acceptance_dead_capability -q' >/dev/null 2>&1
record $? "dead capability pin"
run_cargo 'bash scripts/check_examples.sh' >/dev/null 2>&1
record $? "examples gate"
violations=$(find . -name '*.rs' -not -path './.git/*' -not -path './target/*' \
    -not -path './swift/.build/*' -print0 | xargs -0 wc -l \
    | awk '$1>800 && $2!="total"' | wc -l)
[ "$violations" -eq 0 ]
record $? "800-line budget"

printf '=== C4: flagship real-pixel E2E ===\n'
if [ "$LOCAL" = "1" ]; then
    # filer_e2e.py and filer_actions_e2e.py run on the Linux host without an
    # explicit --local flag; only the visual/standard/control tools expose it.
    e2e_filer="python3 scripts/e2e/filer_e2e.py --binary ${REMOTE_BIN}/filer"
    e2e_actions="python3 scripts/e2e/filer_actions_e2e.py --binary ${REMOTE_BIN}/filer"
    e2e_visual="python3 scripts/e2e/filer_visual_e2e.py --local --binary ${REMOTE_BIN}/filer"
    e2e_standard="python3 scripts/e2e/standard_visual_e2e.py --local --binary ${REMOTE_BIN}/render_ame"
    e2e_control="python3 scripts/e2e/control_center_mac_e2e.py --local --binary ${REMOTE_BIN}/control_center_mac"
else
    e2e_filer="python3 scripts/e2e/filer_e2e.py --ssh --binary ${REMOTE_BIN}/filer"
    e2e_actions="python3 scripts/e2e/filer_actions_e2e.py --ssh --binary ${REMOTE_BIN}/filer"
    e2e_visual="python3 scripts/e2e/filer_visual_e2e.py --binary ${REMOTE_BIN}/filer"
    e2e_standard="python3 scripts/e2e/standard_visual_e2e.py --ssh --cwd ${REMOTE_DIR} --binary ${REMOTE_BIN}/render_ame"
    e2e_control="python3 scripts/e2e/control_center_mac_e2e.py --ssh --binary ${REMOTE_BIN}/control_center_mac"
fi
# These scripts share one Xvfb display with other agents. A failed run is
# retried once after a short pause so a transient focus/raise race is not
# mistaken for a broken capability.
for name in filer actions visual standard control; do
    cmd_var="e2e_${name}"
    passed=1
    for attempt in 1 2; do
        debug_out=$(eval "\$${cmd_var}" 2>&1)
        printf '%s\n' "$debug_out" | grep -q 'E2E: PASS' && passed=0 && break
        [ "$attempt" -eq 1 ] && sleep 3
    done
    record $passed "E2E ${name}"
    sleep 2
done

printf '=== C1: CI ===\n'
if [ "$LOCAL" = "0" ]; then
    ci_tail=$(ssh -o BatchMode=yes -o ConnectTimeout=15 "$LINUX_HOST" \
        'tail -n 8 ~/ci-logs/ameui.log' 2>/dev/null)
else
    ci_tail=$(tail -n 8 "$HOME/ci-logs/ameui.log" 2>/dev/null)
fi
printf '%s\n' "$ci_tail" | grep -q 'UNIT TEST OK'
record $? "CI UNIT TEST OK"

printf 'ACCEPTANCE: %s\n' "$([ "$fail" -eq 0 ] && echo PASS || echo FAIL)"
exit "$fail"
