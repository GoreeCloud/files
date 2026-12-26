#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Starts a new emulator with a memory card on port 5580, for GitHub's test machines:
# start_emulator.sh "system-images;android-36;default;x86_64"
set -euo pipefail
image="${1:?say which system image}"
: "${ANDROID_HOME:?}"
tools="$ANDROID_HOME/cmdline-tools/latest/bin"
export PATH="$ANDROID_HOME/platform-tools:$ANDROID_HOME/emulator:$PATH"

# The two tools look for the emulator in different folders unless they are told.
export ANDROID_AVD_HOME="$HOME/.android/avd"
mkdir -p "$ANDROID_AVD_HOME"

sudo chmod 666 /dev/kvm
(yes || true) | "$tools/sdkmanager" --install platform-tools emulator "$image" > /dev/null
echo no | "$tools/avdmanager" create avd --name files-test --package "$image" --sdcard 512M --force
nohup emulator -avd files-test -port 5580 -no-window -no-audio -no-boot-anim -no-snapshot \
  -no-metrics -gpu swiftshader_indirect -memory 3072 -cores 2 > "${RUNNER_TEMP:-/tmp}/emulator.log" 2>&1 &
sleep 10
kill -0 $! || { cat "${RUNNER_TEMP:-/tmp}/emulator.log" >&2; exit 1; }

if ! timeout 600 bash -c '
  adb -s emulator-5580 wait-for-device
  until [[ "$(adb -s emulator-5580 shell getprop sys.boot_completed | tr -d "\r")" == 1 ]]; do sleep 2; done
  until adb -s emulator-5580 shell sm list-volumes public | grep -q mounted; do sleep 2; done
  until adb -s emulator-5580 shell ls /storage/emulated/0 > /dev/null 2>&1; do sleep 2; done'; then
  echo "The emulator did not start." >&2
  adb -s emulator-5580 shell sm list-volumes || true
  tail -40 "${RUNNER_TEMP:-/tmp}/emulator.log" >&2
  exit 1
fi
