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

desktop_dir="$HOME/.local/share/applications"
desktop_file="$desktop_dir/ameui-control-center.desktop"
content=$(cat <<EOF
[Desktop Entry]
Type=Application
Name=AmeUI Control Center
Comment=AmeUI-powered Linux control center panel
Exec=env AMEUI_CC_SHELL=1 $binary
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
    mkdir -p "$HOME/.config/autostart"
    cp "$desktop_file" "$HOME/.config/autostart/ameui-control-center.desktop"
    printf 'autostart: %s\n' "$HOME/.config/autostart/ameui-control-center.desktop"
fi
update-desktop-database "$desktop_dir" 2>/dev/null || true
