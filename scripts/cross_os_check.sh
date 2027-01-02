#!/usr/bin/env bash
set -euo pipefail
cd "$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

export CARGO_INCREMENTAL="${CARGO_INCREMENTAL:-0}"
TMP_TARGET_BASE="${AMEUI_CROSS_TARGET_DIR:-/tmp/ameui-cross-targets}"

echo "==> [1/9] Host Clippy (--all-targets -D warnings)"
cargo clippy --all-targets -- -D warnings

installed_targets="$(rustup target list --installed || true)"

check_target() {
  local idx="$1"
  local target="$2"
  local extra_env="${3:-}"
  if printf '%s\n' "$installed_targets" | grep -qx "$target"; then
    echo "==> [$idx/9] Cross-check $target"
    local tdir="$TMP_TARGET_BASE/$target"
    if [ -n "$extra_env" ]; then
      env $extra_env CARGO_TARGET_DIR="$tdir" cargo check --lib --target "$target"
    else
      CARGO_TARGET_DIR="$tdir" cargo check --lib --target "$target"
    fi
    rm -rf "$tdir"
  else
    echo "==> [$idx/9] Skip $target (target not installed)"
  fi
}

check_target 2 "aarch64-linux-android"
check_target 3 "wasm32-unknown-unknown"
check_target 4 "aarch64-unknown-linux-gnu" "PKG_CONFIG_ALLOW_CROSS=1"
check_target 5 "aarch64-apple-darwin"
check_target 6 "x86_64-unknown-freebsd" "PKG_CONFIG_ALLOW_CROSS=1"

if printf '%s\n' "$installed_targets" | grep -qx "x86_64-pc-windows-gnu"; then
  echo "==> [7/9] Cross-check + Wine64 emulator run (x86_64-pc-windows-gnu)"
  WIN_TDIR="$TMP_TARGET_BASE/win"
  CARGO_TARGET_DIR="$WIN_TDIR" cargo check --lib --target x86_64-pc-windows-gnu
  WINE_BIN=""
  if command -v wine64 >/dev/null 2>&1; then
    WINE_BIN="wine64"
  elif [ -x /usr/lib/wine/wine64 ]; then
    WINE_BIN="/usr/lib/wine/wine64"
  fi
  if [ -n "$WINE_BIN" ] && command -v x86_64-w64-mingw32-gcc >/dev/null 2>&1; then
    CARGO_PROFILE_DEV_DEBUG=0 CARGO_TARGET_DIR="$WIN_TDIR" \
      CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc \
      cargo build -p amec --bin amec --target x86_64-pc-windows-gnu
    AMEC_EXE="$(find "$WIN_TDIR/x86_64-pc-windows-gnu" -name "amec.exe" | head -n 1)"
    WINE_DIR="$(mktemp -d /tmp/ameui-wine.XXXXXX)"
    cat << 'EOF' > "$WINE_DIR/bcryptprimitives.c"
#include <windows.h>
#include <bcrypt.h>
__declspec(dllexport) BOOL WINAPI ProcessPrng(PBYTE pbData, SIZE_T cbData) {
    return BCryptGenRandom(NULL, pbData, (ULONG)cbData, BCRYPT_USE_SYSTEM_PREFERRED_RNG) == 0;
}
EOF
    mkdir -p "$WINE_DIR/prefix/drive_c/windows/system32" "$WINE_DIR/prefix/drive_c/windows/Fonts"
    WINEARCH=win64 WINEPREFIX="$WINE_DIR/prefix" WINEDEBUG=-all "$WINE_BIN" wineboot --init >/dev/null 2>&1 || true
    x86_64-w64-mingw32-gcc -shared -O2 "$WINE_DIR/bcryptprimitives.c" -lbcrypt \
      -o "$WINE_DIR/prefix/drive_c/windows/system32/bcryptprimitives.dll"
    find /usr/share/fonts -name "*.ttf" -o -name "*.otf" 2>/dev/null | head -n 3 | \
      xargs -I{} cp "{}" "$WINE_DIR/prefix/drive_c/windows/Fonts/" || true
    WINEARCH=win64 WINEPREFIX="$WINE_DIR/prefix" WINEDEBUG=-all \
      "$WINE_BIN" "$AMEC_EXE" check examples/action_const.ame
    WINEARCH=win64 WINEPREFIX="$WINE_DIR/prefix" WINEDEBUG=-all \
      "$WINE_BIN" "$AMEC_EXE" measure examples/action_const.ame --assert-window-title "Action const" --assert-text "count: 2" >/dev/null
    rm -rf "$WINE_DIR"
  else
    echo "    (Skip Wine64 execution: wine64 or x86_64-w64-mingw32-gcc not installed)"
  fi
  rm -rf "$WIN_TDIR"
else
  echo "==> [7/9] Skip x86_64-pc-windows-gnu (target not installed)"
fi

if command -v xvfb-run >/dev/null 2>&1; then
  echo "==> [8/9] Live X11 display-server smoke + GPU/input E2E (Xvfb)"
  env -u WAYLAND_DISPLAY AMEUI_REQUIRE_DISPLAY_SERVER=1 \
    xvfb-run -a cargo test --test display_server_smoke
  cargo build --example e2e_emulator_probe
  if command -v xdotool >/dev/null 2>&1; then
    env -u WAYLAND_DISPLAY AMEUI_E2E_XDOTOOL=1 timeout 45 \
      xvfb-run -a ./target/debug/examples/e2e_emulator_probe
  else
    env -u WAYLAND_DISPLAY timeout 45 \
      xvfb-run -a ./target/debug/examples/e2e_emulator_probe
  fi
else
  echo "==> [8/9] Skip X11 smoke (xvfb-run not installed)"
fi

if command -v weston >/dev/null 2>&1; then
  echo "==> [9/9] Live Wayland display-server smoke + GPU E2E (Weston headless)"
  XDG_DIR="$(mktemp -d /tmp/ameui-weston.XXXXXX)"
  chmod 700 "$XDG_DIR"
  WPID=""
  cleanup_weston() {
    if [ -n "$WPID" ]; then
      kill "$WPID" 2>/dev/null || true
      wait "$WPID" 2>/dev/null || true
    fi
    rm -rf "$XDG_DIR"
  }
  trap cleanup_weston EXIT

  XDG_RUNTIME_DIR="$XDG_DIR" weston --backend=headless-backend.so --socket=wayland-ameui --idle-time=0 >"$XDG_DIR/weston.log" 2>&1 &
  WPID=$!
  for _ in $(seq 1 30); do
    [ -S "$XDG_DIR/wayland-ameui" ] && break
    sleep 0.1
  done
  if [ ! -S "$XDG_DIR/wayland-ameui" ]; then
    cat "$XDG_DIR/weston.log" >&2
    exit 1
  fi

  env -u DISPLAY XDG_RUNTIME_DIR="$XDG_DIR" WAYLAND_DISPLAY=wayland-ameui AMEUI_REQUIRE_DISPLAY_SERVER=1 \
    cargo test --test display_server_smoke
  env -u DISPLAY XDG_RUNTIME_DIR="$XDG_DIR" WAYLAND_DISPLAY=wayland-ameui timeout 45 \
    ./target/debug/examples/e2e_emulator_probe
  cleanup_weston
  trap - EXIT
else
  echo "==> [9/9] Skip Wayland smoke (weston not installed)"
fi

rm -rf "$TMP_TARGET_BASE"
echo "ALL CROSS-OS CHECKS PASSED"
