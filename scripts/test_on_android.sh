#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Runs the engine's tests on Android itself: test_on_android.sh emulator-5554
# It uses made-up files in its own folders and removes them. It installs nothing.
set -euo pipefail
cd "$(dirname "$0")/.."
serial="${1:?say which emulator, such as emulator-5554}"
if [[ "$serial" != emulator-* && "${2:-}" != "--real-phone" ]]; then
  echo "$serial is not an emulator. Add --real-phone only if its owner agreed." >&2
  exit 2
fi
: "${ANDROID_HOME:?}"
export PATH="$ANDROID_HOME/platform-tools:$PATH"
gradle="${GRADLE:-gradle}"
"$gradle" --no-daemon -q :engine:filesForAndroid

tools="$(ls -d "$ANDROID_HOME"/build-tools/* | sort -V | tail -1)"
platform="$(ls -d "$ANDROID_HOME"/platforms/android-*/android.jar | sort -V | tail -1)"
out=engine/build/android-dex
rm -rf "$out" && mkdir -p "$out"
"$tools/d8" --min-api 30 --lib "$platform" --output "$out/tests.zip" engine/build/android/*.jar

phone() { adb -s "$serial" shell "$@"; }
work=/data/local/tmp/goreecloud-files-tests
shared=/storage/emulated/0/GoreeCloudFilesTests
card="$(phone sm list-volumes public | awk '$2 == "mounted" { print $3; exit }' | tr -d '\r')"
clean() { phone rm -rf "$work" "$shared" ${card:+"/storage/$card/GoreeCloudFilesTests"} || true; }
trap clean EXIT
clean
phone mkdir -p "$work/tmp" "$work/journal" "$shared"
adb -s "$serial" push -q "$out/tests.zip" "$work/tests.zip"

echo "Android $(phone getprop ro.build.version.release), API $(phone getprop ro.build.version.sdk)"
failed=0
# Android 11 needs three minutes for 400 levels in shared storage (measured on December 26, 2026), newer versions two seconds.
levels=400
if (( $(phone getprop ro.build.version.sdk | tr -d "\r") < 31 )); then shared_levels=60; else shared_levels=400; fi
run() { # name, the phone's folder, the card's folder, exactness of dates in milliseconds, test classes
  echo "== $1"
  local classes=() c
  for c in $5; do classes+=("com.goreecloud.files.engine.$c"); done
  phone "mkdir -p $work/cwd && cd $work/cwd && CLASSPATH=$work/tests.zip timeout ${LIMIT:-600} app_process -Djava.io.tmpdir=$work/tmp -Dfiles.test.journal=$work/journal \
    -Dfiles.test.outside=$work/tmp -Dfiles.test.phone=$2 -Dfiles.test.card=$3 -Dfiles.test.exactness=$4 -Dfiles.test.names=true -Dfiles.test.levels=$levels \
    /system/bin org.junit.runner.JUnitCore ${classes[*]}" | tee "$out/result.txt" || true
  if ! grep -q '^OK (' "$out/result.txt"; then
    failed=1
    echo "-- not passed: $1. Processes that are still there:"
    phone "ps -A -o PID,STAT,WCHAN,NAME | grep app_process" || true
  fi
}
run "app storage" "$work/tmp" "$work/tmp" 1000 "EngineTest LocalStorageTest"
levels=$shared_levels
run "shared storage" "$shared" "$shared" 1000 LocalStorageTest
run "from shared storage to app storage" "$shared" "$work/tmp" 1000 LocalStorageTest
if [[ -n "$card" ]]; then
  phone mkdir -p "/storage/$card/GoreeCloudFilesTests"
  echo "The card is $(phone mount | grep -m1 "media_rw/$card" | awk '{print $5}')"
  run "from shared storage to a memory card" "$shared" "/storage/$card/GoreeCloudFilesTests" 2000 LocalStorageTest
  run "from a memory card to shared storage" "/storage/$card/GoreeCloudFilesTests" "$shared" 2000 LocalStorageTest
else
  echo "There is no memory card, so that part was NOT tested." >&2
  failed=1
fi
# Takes about a quarter of an hour on an emulator, and does not depend on the kind of storage.
if [[ "${EVERY_STEP:-}" == true ]]; then LIMIT=2400 run "every single step" "$work/tmp" "$work/tmp" 1000 InterruptionTest; fi
exit "$failed"
