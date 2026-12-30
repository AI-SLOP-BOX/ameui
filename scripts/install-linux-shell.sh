#!/usr/bin/env bash
# Install AmeUI Control Center as a Linux desktop-shell panel.
# No system paths are touched: the .desktop file lives in the user's XDG dirs.
set -eu

cd "$(dirname "$0")/.."
AUTOSTART=0
DRY_RUN=0
for arg in "$@"; do
    case "$arg" in
        --autostart) AUTOSTART=1 ;;
        --dry-run) DRY_RUN=1 ;;
        *) printf 'unknown option: %s\n' "$arg" >&2; exit 1 ;;
    esac
done

target_dir="$(cargo metadata --no-deps --format-version 1 2>/dev/null \
    | python3 -c 'import json,sys; print(json.load(sys.stdin)["target_directory"])')"
binary="$target_dir/debug/examples/control_center_mac"

if [ "$DRY_RUN" -eq 0 ]; then
    cargo build --offline --example control_center_mac
fi

data_home="${XDG_DATA_HOME:-$HOME/.local/share}"
config_home="${XDG_CONFIG_HOME:-$HOME/.config}"
desktop_dir="$data_home/applications"
autostart_dir="$config_home/autostart"
desktop_file="$desktop_dir/ameui-control-center.desktop"
# Quote one argument for the Desktop Entry `Exec` key, escaping for both the
# Exec quoting rules and the surrounding key-file string value.
exec_binary="$(python3 - "$binary" <<'PY'
import sys

arg = sys.argv[1]
exec_arg = "".join(
    "\\" + ch if ch in '\\"`$' else ("%%" if ch == "%" else ch) for ch in arg
)
value = "".join(
    "\\\\" if ch == "\\" else
    "\\n" if ch == "\n" else
    "\\t" if ch == "\t" else
    "\\r" if ch == "\r" else ch
    for ch in exec_arg
)
print(f'"{value}"')
PY
)"
content=$(cat <<EOF
[Desktop Entry]
Type=Application
Name=AmeUI Control Center
Comment=AmeUI-powered Linux control center panel
Exec=env AMEUI_CC_SHELL=1 $exec_binary
Icon=preferences-system
Terminal=false
Categories=System;Settings;
EOF
)

printf '%s\n' "$content"
if [ "$DRY_RUN" -eq 1 ]; then
    printf 'DRY_RUN: no files written\n'
    exit 0
fi

mkdir -p "$desktop_dir"
printf '%s\n' "$content" > "$desktop_file"
chmod +x "$desktop_file"
printf 'installed: %s\n' "$desktop_file"
if [ "$AUTOSTART" -eq 1 ]; then
    mkdir -p "$autostart_dir"
    cp "$desktop_file" "$autostart_dir/ameui-control-center.desktop"
    printf 'autostart: %s\n' "$autostart_dir/ameui-control-center.desktop"
fi
update-desktop-database "$desktop_dir" 2>/dev/null || true
