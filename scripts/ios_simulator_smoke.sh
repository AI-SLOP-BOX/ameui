#!/bin/sh
# Runtime smoke test for the iOS starter: builds the static library and a
# minimal simulator app bundle, boots a simulator, launches the app, and fails
# when the process crashes, exits early, or stops heartbeating.
set -eu

repo=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
starter="$repo/examples/ios_app"
bundle_id="dev.ameui.starter"
executable="AmeSmoke"
target="${AME_IOS_SMOKE_TARGET:-aarch64-apple-ios-sim}"
case "$target" in
  x86_64-*) swift_arch="x86_64" ;;
  *) swift_arch="arm64" ;;
esac
deployment_target="${AME_IOS_DEPLOYMENT_TARGET:-17.0}"
sim_device="${AME_IOS_SMOKE_DEVICE:-}"
settle="${AME_IOS_SMOKE_SETTLE_SECONDS:-20}"

if ! sdk=$(xcrun --sdk iphonesimulator --show-sdk-path 2>/dev/null) || [ -z "$sdk" ]; then
  echo "Xcode with the iOS simulator SDK is required" >&2
  exit 1
fi

log_dir="${AME_IOS_SMOKE_LOGS:-$(mktemp -d)}"
mkdir -p "$log_dir"
build_dir="$log_dir/build"
app="$build_dir/$executable.app"
target_dir="${AME_IOS_SMOKE_TARGET_DIR:-$repo/target}"

crash_dir="$HOME/Library/Logs/DiagnosticReports"
crash_before="$log_dir/crash-before.txt"
ls "$crash_dir" 2>/dev/null | grep -i "^$executable" | LC_ALL=C sort >"$crash_before" || true

created_cargo_toml=0
udid=""
already_booted=0
cleanup() {
  if [ -n "$udid" ]; then
    xcrun simctl terminate "$udid" "$bundle_id" >/dev/null 2>&1 || true
    if [ "$already_booted" -eq 0 ]; then
      xcrun simctl shutdown "$udid" >/dev/null 2>&1 || true
    fi
  fi
  if [ "$created_cargo_toml" -eq 1 ]; then
    rm -f "$starter/rust/Cargo.toml"
  fi
}
trap cleanup EXIT INT TERM

if [ ! -f "$starter/rust/Cargo.toml" ]; then
  created_cargo_toml=1
fi
cp "$starter/rust/Cargo.toml.template" "$starter/rust/Cargo.toml"
staticlib="$target_dir/$target/debug/libame_ios_starter.a"
rm -f "$staticlib"
if ! CARGO_TARGET_DIR="$target_dir" cargo build \
  --manifest-path "$starter/rust/Cargo.toml" --target "$target" \
  >"$log_dir/cargo-build.log" 2>&1; then
  cat "$log_dir/cargo-build.log" >&2
  echo "cargo build failed" >&2
  exit 1
fi
if [ ! -f "$staticlib" ]; then
  echo "cargo build did not produce $staticlib" >&2
  exit 1
fi

rm -rf "$app"
mkdir -p "$app"
cat >"$app/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key><string>en</string>
  <key>CFBundleDisplayName</key><string>AmeSmoke</string>
  <key>CFBundleExecutable</key><string>AmeSmoke</string>
  <key>CFBundleIdentifier</key><string>dev.ameui.starter</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>CFBundleName</key><string>AmeSmoke</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>0.1.0</string>
  <key>CFBundleVersion</key><string>1</string>
  <key>LSRequiresIPhoneOS</key><true/>
  <key>MinimumOSVersion</key><string>17.0</string>
  <key>UIDeviceFamily</key><array><integer>1</integer><integer>2</integer></array>
  <key>UILaunchScreen</key><dict/>
  <key>UISupportedInterfaceOrientations</key>
  <array>
    <string>UIInterfaceOrientationPortrait</string>
    <string>UIInterfaceOrientationLandscapeLeft</string>
    <string>UIInterfaceOrientationLandscapeRight</string>
  </array>
  <key>UIViewControllerBasedStatusBarAppearance</key><true/>
</dict>
</plist>
PLIST

xcrun --sdk iphonesimulator swiftc -sdk "$sdk" \
  -target "$swift_arch-apple-ios$deployment_target-simulator" \
  -parse-as-library -O \
  -framework UIKit -framework Foundation -framework CoreGraphics \
  -framework QuartzCore -framework Metal -framework CoreVideo \
  -o "$app/$executable" \
  "$starter/swift/AmeHostBridge.swift" \
  "$starter/swift/AmeSmokeApp.swift" \
  "$staticlib"
codesign --force --sign - "$app" >/dev/null

udid="${AME_IOS_SMOKE_UDID:-}"
if [ -z "$udid" ]; then
  udid=$(xcrun simctl list devices available --json | python3 -c '
import json, sys
want = sys.argv[1]
devices = json.load(sys.stdin)["devices"]
for runtime in sorted(devices, reverse=True):
    for device in devices[runtime]:
        if not device.get("isAvailable", True):
            continue
        name = device.get("name", "")
        if (want and name == want) or (not want and "iPhone" in name):
            print(device["udid"])
            sys.exit(0)
' "$sim_device")
fi
if [ -z "$udid" ]; then
  echo "no available iPhone simulator found (set AME_IOS_SMOKE_DEVICE or AME_IOS_SMOKE_UDID)" >&2
  exit 1
fi

already_booted=0
if xcrun simctl list devices | grep -F "$udid" | grep -q "(Booted)"; then
  already_booted=1
fi

if [ "$already_booted" -eq 0 ]; then
  xcrun simctl boot "$udid"
fi
xcrun simctl bootstatus "$udid" -b >"$log_dir/boot.txt" 2>&1

xcrun simctl uninstall "$udid" "$bundle_id" >/dev/null 2>&1 || true
xcrun simctl install "$udid" "$app"
if ! launch_out=$(xcrun simctl launch "$udid" "$bundle_id" 2>&1); then
  printf '%s\n' "$launch_out" >&2
  exit 1
fi
printf '%s\n' "$launch_out" >"$log_dir/launch.txt"
pid=$(printf '%s\n' "$launch_out" | sed -E 's/.*: ([0-9]+).*/\1/')

sleep "$settle"

container=$(xcrun simctl get_app_container "$udid" "$bundle_id" data)
markers="$container/Documents"
status=0

if [ -f "$markers/ame-smoke-exit" ]; then
  echo "starter runtime returned before the smoke window ended (status $(cat "$markers/ame-smoke-exit"))" >&2
  status=1
fi
if [ ! -f "$markers/ame-smoke-heartbeat" ]; then
  echo "no heartbeat marker after ${settle}s" >&2
  status=1
else
  beat=$(stat -f %m "$markers/ame-smoke-heartbeat")
  age=$(( $(date +%s) - beat ))
  if [ "$age" -gt 5 ]; then
    echo "heartbeat stopped ${age}s ago" >&2
    status=1
  fi
fi
if launched=$(xcrun simctl spawn "$udid" launchctl list 2>/dev/null) && [ -n "$launched" ]; then
  if ! printf '%s\n' "$launched" | grep -q "$bundle_id"; then
    echo "app is not registered with the simulator launchd" >&2
    status=1
  fi
fi

cp "$markers"/ame-smoke-* "$log_dir/" 2>/dev/null || true

if [ -d "$crash_dir" ]; then
  crash_after="$log_dir/crash-after.txt"
  ls "$crash_dir" 2>/dev/null | grep -i "^$executable" | LC_ALL=C sort >"$crash_after" || true
  fresh=$(comm -13 "$crash_before" "$crash_after" 2>/dev/null || true)
  if [ -n "$fresh" ]; then
    echo "crash report produced:" >&2
    printf '%s\n' "$fresh" >&2
    printf '%s\n' "$fresh" | while IFS= read -r name; do
      [ -n "$name" ] || continue
      cp "$crash_dir/$name" "$log_dir/" 2>/dev/null || true
    done
    status=1
  fi
fi

xcrun simctl spawn "$udid" log show --style compact --last 3m \
  --predicate "process == \"$executable\"" >"$log_dir/simulator.log" 2>/dev/null || true

if [ "$status" -ne 0 ]; then
  tail -40 "$log_dir/simulator.log" >&2 2>/dev/null || true
  echo "full logs: $log_dir" >&2
  exit "$status"
fi
echo "iOS simulator smoke passed (pid $pid, logs: $log_dir)"
