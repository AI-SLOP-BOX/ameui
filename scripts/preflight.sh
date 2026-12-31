#!/usr/bin/env bash
# AmeUI preflight: catch storage / SSH / CI trouble before it blocks a build.
# Never deletes user data — only disposable cargo build artifacts, and only
# below explicit free-space thresholds.
set -u

if command -v python3 >/dev/null 2>&1; then
    python3 "$(dirname "$0")/../tools/lint_invariants.py" || exit 1
fi

LINUX_HOST="${AMEUI_LINUX_HOST:-aislopbox@192.168.0.21}"
MAC_MIN_GIB="${AMEUI_MAC_MIN_GIB:-15}"
LINUX_MIN_GIB="${AMEUI_LINUX_MIN_GIB:-40}"
SSH_TIMEOUT="${AMEUI_SSH_TIMEOUT:-8}"

warn() { printf 'WARN  %s\n' "$*" >&2; }
ok()   { printf 'OK    %s\n' "$*"; }

free_gib_local() {
    df -k / | awk 'NR==2 {printf "%.0f", $4/1024/1024}'
}

local_label="local machine"
[ "$(uname -s)" = "Darwin" ] && local_label="Mac"

mac_free=$(free_gib_local)
if [ "$mac_free" -lt "$MAC_MIN_GIB" ]; then
    warn "$local_label free space ${mac_free}GiB < ${MAC_MIN_GIB}GiB"
    for candidate in /tmp/cargo-mac-ephemeral-target "$PWD/target"; do
        if [ -d "$candidate" ]; then
            size=$(du -sh "$candidate" 2>/dev/null | awk '{print $1}')
            warn "removing disposable cargo artifacts: $candidate ($size)"
            rm -rf "$candidate"
        fi
    done
    mac_free=$(free_gib_local)
    [ "$mac_free" -ge "$MAC_MIN_GIB" ] \
        && ok "$local_label free space recovered to ${mac_free}GiB" \
        || warn "$local_label still low on space: ${mac_free}GiB"
else
    ok "$local_label free space ${mac_free}GiB"
fi

if [ "$(uname -s)" = "Linux" ] && [ "$(id -un)" = "aislopbox" ]; then
    ok "running on the Linux builder; remote SSH checks skipped"
    exit 0
fi
if ! command -v ssh >/dev/null 2>&1; then
    warn "ssh client unavailable; Linux verification will be skipped"
    exit 0
fi

ssh_cmd() {
    ssh -o "ConnectTimeout=$SSH_TIMEOUT" -o BatchMode=yes \
        -o ServerAliveInterval=5 -o ServerAliveCountMax=3 \
        "$LINUX_HOST" "$1" 2>/dev/null
}

if ! output=$(ssh_cmd 'echo AMEUI_SSH_OK'); then
    warn "Linux host unreachable via SSH (timeout ${SSH_TIMEOUT}s); do not retry in a loop"
    exit 0
fi
case "$output" in
    *AMEUI_SSH_OK*) ok "Linux SSH reachable" ;;
    *) warn "unexpected SSH banner response: $output"; exit 0 ;;
esac

linux_free=$(ssh_cmd "df -k /home | awk 'NR==2 {printf \"%.0f\", \$4/1024/1024}'")
if [ -n "$linux_free" ] && [ "$linux_free" -lt "$LINUX_MIN_GIB" ]; then
    warn "Linux free space ${linux_free}GiB < ${LINUX_MIN_GIB}GiB"
    remote_repo="${AMEUI_REMOTE_DIR:-}"
    if [ -n "$remote_repo" ]; then
        remote_repo="${remote_repo%/}"
        case "$remote_repo" in
            '~/'*) remote_target="\"\$HOME/${remote_repo#\~/}/target\"" ;;
            *) remote_target="$(printf '%q' "$remote_repo/target")" ;;
        esac
        ssh_cmd "rm -rf $remote_target"
        linux_free=$(ssh_cmd "df -k /home | awk 'NR==2 {printf \"%.0f\", \$4/1024/1024}'")
        ok "Linux free space after cleanup: ${linux_free}GiB"
    else
        warn "set AMEUI_REMOTE_DIR to reclaim that checkout's target/ automatically"
    fi
else
    ok "Linux free space ${linux_free:-unknown}GiB"
fi

load=$(ssh_cmd 'uptime | sed "s/.*load average: //"')
case "$load" in
    '' ) warn "load average unavailable" ;;
    *) ok "Linux load average $load" ;;
esac

ci_tail=$(ssh_cmd 'tail -n 3 ~/ci-logs/ameui.log 2>/dev/null')
case "$ci_tail" in
    *"UNIT TEST OK"*) ok "last CI run: UNIT TEST OK" ;;
    *FAILED*) warn "last CI run contains FAILED; inspect ~/ci-logs/ameui.log" ;;
    '') warn "CI log unavailable" ;;
    *) ok "CI log tail: $(printf '%s' "$ci_tail" | tail -n 1)" ;;
esac
