#!/usr/bin/env bash
# Only for a new Linux hosted CI machine. Never run instrumentation on an owner's device.
set -euo pipefail
[[ "${SIGIL_RUNNER:-}" = github-hosted && "$RUNNER_OS" = Linux ]]
export PATH="$ANDROID_HOME/emulator:$ANDROID_HOME/platform-tools:$ANDROID_HOME/cmdline-tools/latest/bin:$PATH"
export ANDROID_AVD_HOME
ANDROID_AVD_HOME=$(mktemp -d "$RUNNER_TEMP/sigil-avd.XXXXXXXX")
avd="Sigil_${ANDROID_AVD_HOME##*.}"
export ANDROID_SERIAL=emulator-5580
export SIGIL_TEST_AVD="$avd"
pid=
cleanup() {
    if [[ -n "$pid" ]] && kill -0 "$pid" 2>/dev/null; then
        kill "$pid" || :
        wait "$pid" || :
    fi
    rm -rf "$ANDROID_AVD_HOME"
}
trap cleanup EXIT
if [[ ! -e /dev/kvm ]]; then
    echo 'No KVM on this runner.' >&2
    exit 1
fi
if [[ ! -w /dev/kvm ]]; then
    if ! command -v setfacl >/dev/null; then
        sudo apt-get update -qq
        sudo apt-get install -y --no-install-recommends acl
    fi
    sudo setfacl -m "u:$(id -un):rw" /dev/kvm
fi
adb start-server
if adb devices | tail -n +2 | grep -q '[^[:space:]]'; then
    echo 'Refusing to run with other Android devices connected.' >&2
    exit 1
fi
# EOF on SDK input. Never approve a license or install on a developer's SDK.
image='system-images;android-34;default;x86_64'
if [[ ! -x "$ANDROID_HOME/emulator/emulator" ]]; then
    sdkmanager --install emulator </dev/null
fi
sdkmanager --install "$image" </dev/null
test -s "$ANDROID_HOME/system-images/android-34/default/x86_64/system.img"
emulator -accel-check
avdmanager create avd --name "$avd" --package "$image" --device pixel_5 <<<no
emulator -avd "$avd" -port 5580 -no-window -gpu swiftshader_indirect -no-audio -no-boot-anim \
    -no-snapshot -accel on -memory 2048 -no-metrics >"$RUNNER_TEMP/sigil-emulator.log" 2>&1 &
pid=$!
ready=
for _ in {1..150}; do
    if ! kill -0 "$pid" 2>/dev/null; then break; fi
    if [[ "$(timeout 5 adb -s "$ANDROID_SERIAL" shell getprop sys.boot_completed 2>/dev/null | tr -d '\r')" = 1 ]]; then
        ready=1
        break
    fi
    sleep 2
done
if [[ -z "$ready" ]]; then
    tail -40 "$RUNNER_TEMP/sigil-emulator.log"
    exit 1
fi
adb -s "$ANDROID_SERIAL" shell input keyevent KEYCODE_WAKEUP
adb -s "$ANDROID_SERIAL" shell wm dismiss-keyguard
adb -s "$ANDROID_SERIAL" shell getprop ro.build.version.sdk
cargo test --locked -p editor-workbench --lib packs::integration::android_debug -- --exact --ignored --nocapture
for _ in {1..30}; do
    if ! kill -0 "$pid" 2>/dev/null; then
        pid=
        echo 'Temporary Android emulator shut down.'
        exit 0
    fi
    sleep 1
done
echo 'Emulator did not shut down after Stop emulator.' >&2
exit 1
