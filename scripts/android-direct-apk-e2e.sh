#!/usr/bin/env bash
# RFC #3354 end-to-end smoke test for `amec build --android --direct`.
#
# Builds a minimal Android project (Rust cdylib + Java NativeActivity host +
# resources) with the real aapt2/d8/zipalign/apksigner from ANDROID_HOME, then
# checks the APK contents, 16 KB page alignment and v1/v2 signature.
#
# Requires: bash, cargo + cargo-ndk (Rust targets arm64-linux-android), JDK
# (javac), Android SDK build-tools + platform android.jar, unzip.
# Usage: scripts/android-direct-apk-e2e.sh [path-to-amec]
set -euo pipefail

AMEC="${1:-${AMEC:-}}"
if [[ -z "$AMEC" ]]; then
  for candidate in target/debug/amec target/release/amec; do
    if [[ -x "$candidate" ]]; then AMEC="$candidate"; break; fi
  done
fi
if [[ -z "$AMEC" || ! -x "$AMEC" ]]; then
  echo "usage: $0 /path/to/amec (or build amec first)" >&2
  exit 2
fi
AMEC="$(cd "$(dirname "$AMEC")" && pwd)/$(basename "$AMEC")"

ANDROID_HOME="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-$HOME/Android/Sdk}}"
if [[ ! -d "$ANDROID_HOME/build-tools" ]]; then
  echo "ANDROID_HOME=$ANDROID_HOME has no build-tools" >&2
  exit 2
fi
BUILD_TOOLS="$ANDROID_HOME/build-tools/$(ls "$ANDROID_HOME/build-tools" | sort -V | tail -1)"
PLATFORM_DIR="$(ls -d "$ANDROID_HOME"/platforms/android-* | sort -V | tail -1)"

# Prefer JAVA_HOME, then PATH, then a per-user ~/jdk install (aislopbox layout).
if [[ -n "${JAVA_HOME:-}" && -x "$JAVA_HOME/bin/javac" ]]; then
  export PATH="$JAVA_HOME/bin:$PATH"
elif ! command -v javac >/dev/null 2>&1; then
  if [[ -d "$HOME/jdk" ]]; then
    JDK="$(ls -d "$HOME"/jdk/jdk-* | sort -V | tail -1)"
    export PATH="$JDK/bin:$PATH"
  fi
fi
command -v javac >/dev/null 2>&1 || { echo "javac not found; set JAVA_HOME" >&2; exit 2; }
export ANDROID_HOME
# cargo-ndk needs the NDK path; point it at the newest installed NDK.
if [[ -z "${ANDROID_NDK_HOME:-}" && -d "$ANDROID_HOME/ndk" ]]; then
  export ANDROID_NDK_HOME="$ANDROID_HOME/ndk/$(ls "$ANDROID_HOME/ndk" | sort -V | tail -1)"
fi

WORK="$(mktemp -d "${TMPDIR:-/tmp}/amec-direct-apk-e2e.XXXXXX")"
trap 'rm -rf "$WORK"' EXIT
PROJECT="$WORK/demo"
MAIN="$PROJECT/app/src/main"
mkdir -p "$MAIN/java/com/example/demo" "$MAIN/res/values" "$MAIN/assets" "$PROJECT/rust/src"

cat > "$MAIN/AndroidManifest.xml" <<'EOF'
<manifest xmlns:android="http://schemas.android.com/apk/res/android">
    <application
        android:allowBackup="false"
        android:hasCode="true"
        android:label="@string/app_name"
        android:theme="@android:style/Theme.Material.Light.NoActionBar">
        <activity
            android:name="com.example.demo.MainActivity"
            android:exported="true"
            android:label="@string/app_name">
            <meta-data
                android:name="android.app.lib_name"
                android:value="demo_android" />
            <intent-filter>
                <action android:name="android.intent.action.MAIN" />
                <category android:name="android.intent.category.LAUNCHER" />
            </intent-filter>
        </activity>
    </application>
</manifest>
EOF

cat > "$MAIN/res/values/strings.xml" <<'EOF'
<?xml version="1.0" encoding="utf-8"?>
<resources>
    <string name="app_name">Direct Demo</string>
</resources>
EOF

echo "direct-build asset" > "$MAIN/assets/hello.txt"

cat > "$MAIN/java/com/example/demo/MainActivity.java" <<'EOF'
package com.example.demo;

import android.app.NativeActivity;

public class MainActivity extends NativeActivity {
}
EOF

cat > "$PROJECT/app/build.gradle.kts" <<'EOF'
android {
    namespace = "com.example.demo"
    compileSdk = 36
    defaultConfig {
        applicationId = "com.example.demo"
        minSdk = 26
        targetSdk = 36
        versionCode = 3
        versionName = "0.9.0"
        ndk {
            abiFilters += listOf("arm64-v8a")
        }
    }
}
EOF

cat > "$PROJECT/rust/Cargo.toml" <<'EOF'
[package]
name = "demo-android"
version = "0.1.0"
edition = "2021"

[lib]
name = "demo_android"
crate-type = ["cdylib"]

[workspace]
EOF

cat > "$PROJECT/rust/src/lib.rs" <<'EOF'
#[unsafe(no_mangle)]
pub extern "C" fn ANativeActivity_onCreate() {}
EOF

echo "== debug build (Rust + aapt2 + javac + d8 + zipalign -P 16 + apksigner) =="
APK="$("$AMEC" build --android --direct "$PROJECT")"
echo "APK=$APK"
[[ -f "$APK" ]] || { echo "APK not written: $APK" >&2; exit 1; }

LISTING="$(unzip -l "$APK")"
grep -q "classes.dex" <<<"$LISTING" || { echo "missing classes.dex" >&2; exit 1; }
grep -q "lib/arm64-v8a/libdemo_android.so" <<<"$LISTING" || { echo "missing native lib" >&2; exit 1; }
grep -q "AndroidManifest.xml" <<<"$LISTING" || { echo "missing manifest" >&2; exit 1; }
grep -q "resources.arsc" <<<"$LISTING" || { echo "missing resources.arsc" >&2; exit 1; }
grep -q "assets/hello.txt" <<<"$LISTING" || { echo "missing asset" >&2; exit 1; }

"$BUILD_TOOLS/zipalign" -c -P 16 4 "$APK"
"$BUILD_TOOLS/apksigner" verify --verbose "$APK" >/dev/null
"$BUILD_TOOLS/aapt2" dump badging "$APK" | grep -q "package: name='com.example.demo' versionCode='3' versionName='0.9.0'"

# 16 KB alignment must apply to the stored native library entry.
python3 - "$APK" <<'PY'
import sys, zipfile
with zipfile.ZipFile(sys.argv[1]) as apk:
    for info in apk.infolist():
        if info.filename == "lib/arm64-v8a/libdemo_android.so":
            assert info.compress_type == zipfile.ZIP_STORED, "native lib must be stored"
print("native lib stored uncompressed")
PY

echo "== release unsigned build (d8 --release, --skip-rust) =="
RELEASE_OUT="$WORK/release"
RELEASE_APK="$("$AMEC" build --android --direct "$PROJECT" --release --skip-rust --unsigned --out "$RELEASE_OUT")"
[[ -f "$RELEASE_APK" ]] || { echo "release APK not written" >&2; exit 1; }
"$BUILD_TOOLS/zipalign" -c -P 16 4 "$RELEASE_APK"
python3 - "$RELEASE_OUT/direct-build.json" <<'PY'
import json, sys
data = json.load(open(sys.argv[1]))
assert data["variant"] == "release", data
assert data["unsigned"] is True and data["signed"] is False, data
assert data["zipalign_page_size_kb"] == 16, data
assert data["abis"] == ["arm64-v8a"], data
assert data["rust_built"] is False, data
print("direct-build.json ok")
PY

echo "== no-resource project (template layout without app/src/main/res) =="
NORES="$WORK/nores"
cp -R "$PROJECT" "$NORES"
rm -rf "$NORES/app/src/main/res" "$NORES/app/src/main/assets" "$NORES/build"
sed 's/@string\/app_name/Direct Demo/g' "$NORES/app/src/main/AndroidManifest.xml" > "$NORES/manifest.tmp"
mv "$NORES/manifest.tmp" "$NORES/app/src/main/AndroidManifest.xml"
NORES_APK="$("$AMEC" build --android --direct "$NORES" --skip-rust --unsigned --out "$WORK/nores-out")"
[[ -f "$NORES_APK" ]] || { echo "no-res APK not written" >&2; exit 1; }
NORES_LISTING="$(unzip -l "$NORES_APK")"
grep -q "AndroidManifest.xml" <<<"$NORES_LISTING" || { echo "no-res APK missing manifest" >&2; exit 1; }
grep -q "classes.dex" <<<"$NORES_LISTING" || { echo "no-res APK missing classes.dex" >&2; exit 1; }
"$BUILD_TOOLS/zipalign" -c -P 16 4 "$NORES_APK"
"$BUILD_TOOLS/aapt2" dump badging "$NORES_APK" | grep -q "package: name='com.example.demo'"

echo "ANDROID DIRECT APK E2E OK ($APK)"
