#!/bin/sh
set -eu

repo=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
if ! command -v kotlinc >/dev/null 2>&1 || ! command -v java >/dev/null 2>&1; then
  echo "Kotlin adapter smoke requires kotlinc and a JDK." >&2
  exit 1
fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
jar="$work/ame-host-test.jar"

kotlinc "$repo/kotlin/ui/ame/AmeHost.kt" \
  "$repo/kotlin/tests/ui/ame/AmeHostRoundTrip.kt" \
  -include-runtime -d "$jar"
java -Dame.host.jar="$jar" -cp "$jar" ui.ame.AmeHostRoundTripKt
