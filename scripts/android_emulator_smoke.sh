#!/bin/sh
# Runtime smoke test for the Android NativeActivity starter: builds the debug
# APK, boots a headless emulator, launches the activity, and fails when the
# process crashes or never reaches the foreground.
set -eu

SDK_ROOT="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-}}"
if [ -z "$SDK_ROOT" ]; then
  echo "ANDROID_HOME or ANDROID_SDK_ROOT must point at an Android SDK" >&2
  exit 1
fi
export PATH="$SDK_ROOT/platform-tools:$SDK_ROOT/emulator:$SDK_ROOT/cmdline-tools/latest/bin:$PATH"

repo=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
starter="$repo/examples/android_native_activity"
apk="$starter/app/build/outputs/apk/debug/app-debug.apk"
component="dev.ameui.starter/.MainActivity"
avd_name="${AME_ANDROID_AVD:-ame_smoke_api35}"
api_level="${AME_ANDROID_API_LEVEL:-35}"
system_image="${AME_ANDROID_SYSTEM_IMAGE:-system-images;android-$api_level;google_apis;x86_64}"
gpu_mode="${AME_ANDROID_GPU_MODE:-guest}"

if ! avdmanager list avd 2>/dev/null | grep -q "Name: $avd_name$"; then
  echo "no" | avdmanager create avd --name "$avd_name" --package "$system_image" --force
  avd_config="${ANDROID_AVD_HOME:-$HOME/.android/avd}/$avd_name.avd/config.ini"
  sed 's/^hw.ramSize=.*/hw.ramSize=2048M/' "$avd_config" >"$avd_config.tmp"
  mv "$avd_config.tmp" "$avd_config"
fi

log_dir="${AME_ANDROID_SMOKE_LOGS:-$(mktemp -d)}"
mkdir -p "$log_dir"
emulator_log="$log_dir/emulator.log"
logcat_log="$log_dir/logcat.txt"
emulator_pid=""
created_cargo_toml=0

cleanup() {
  if [ -n "$emulator_pid" ]; then
    adb emu kill >/dev/null 2>&1 || true
    wait "$emulator_pid" 2>/dev/null || true
  fi
  if [ "$created_cargo_toml" = 1 ]; then
    rm -f "$starter/rust/Cargo.toml"
  fi
}
trap cleanup EXIT INT TERM

if [ ! -f "$starter/rust/Cargo.toml" ]; then
  created_cargo_toml=1
fi
cp "$starter/rust/Cargo.toml.template" "$starter/rust/Cargo.toml"
(cd "$starter" && ./gradlew --console=plain :app:assembleDebug)

emulator -avd "$avd_name" -no-window -no-audio -no-boot-anim -no-snapshot -wipe-data \
  -gpu "$gpu_mode" -memory 2048 >"$emulator_log" 2>&1 &
emulator_pid=$!

wait_for_adb() {
  attempts=0
  while [ "$(adb get-state 2>/dev/null || true)" != "device" ]; do
    if ! kill -0 "$emulator_pid" 2>/dev/null; then
      echo "emulator exited before adb connected" >&2
      tail -40 "$emulator_log" >&2
      return 1
    fi
    attempts=$((attempts + 1))
    if [ "$attempts" -ge 120 ]; then
      echo "timed out waiting for the emulator to appear in adb" >&2
      tail -40 "$emulator_log" >&2
      return 1
    fi
    sleep 5
  done
}

wait_for_adb || exit 1
booted=""
for _ in $(seq 1 120); do
  booted=$(adb shell getprop sys.boot_completed 2>/dev/null | tr -d '\r' || true)
  [ "$booted" = "1" ] && break
  sleep 5
done
if [ "$booted" != "1" ]; then
  echo "emulator did not finish booting" >&2
  tail -40 "$emulator_log" >&2
  exit 1
fi
adb shell input keyevent 82 >/dev/null 2>&1 || true

adb install -r "$apk"
adb logcat -c
if ! adb shell am start -W -n "$component" >"$log_dir/launch.txt" 2>&1; then
  cat "$log_dir/launch.txt" >&2
  exit 1
fi
sleep "${AME_ANDROID_SMOKE_SETTLE_SECONDS:-15}"

status=0
pid=$(adb shell pidof dev.ameui.starter 2>/dev/null | tr -d '\r' || true)
if [ -z "$pid" ]; then
  echo "starter process is not running after launch" >&2
  status=1
fi
if ! adb shell dumpsys activity activities 2>/dev/null |
  grep -E "(topResumedActivity|mResumedActivity|ResumedActivity)" |
  grep -q "dev.ameui.starter"; then
  echo "starter activity is not in the foreground" >&2
  status=1
fi
adb logcat -d >"$logcat_log" 2>/dev/null || true
if grep -E "FATAL EXCEPTION|Fatal signal|ANR in dev\.ameui\.starter|Process dev\.ameui\.starter .* has died" "$logcat_log" >/dev/null; then
  echo "runtime crash detected in logcat" >&2
  status=1
fi
if [ "$status" -ne 0 ]; then
  tail -80 "$logcat_log" >&2
  echo "full logs: $log_dir" >&2
  exit "$status"
fi
echo "Android emulator smoke passed (pid $pid, logs: $log_dir)"
