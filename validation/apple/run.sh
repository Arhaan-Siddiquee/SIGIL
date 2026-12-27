#!/usr/bin/env bash
# Run from the repository root on macOS with Xcode, XcodeGen and an iOS runtime.
set -euo pipefail
test "$(uname -s)" = Darwin
probe="$(mktemp -d)"
device=''
cleanup() {
    if [[ -n "$device" ]]; then
        xcrun simctl shutdown "$device" 2>/dev/null || :
        xcrun simctl delete "$device"
    fi
    rm -rf "$probe"
}
trap cleanup EXIT
cp -R validation/apple/Sources validation/apple/project.yml "$probe"
(cd "$probe" && xcodegen generate)
xcrun simctl list devices available -j > "$probe/devices.json"
read -r runtime model < <(python3 - "$probe/devices.json" <<'PY'
import json, sys
choices = [(platform, d["deviceTypeIdentifier"])
           for platform, devices in json.load(open(sys.argv[1]))["devices"].items()
           if ".iOS-" in platform for d in devices
           if d["name"].startswith("iPhone") and d["isAvailable"]]
if not choices:
    raise SystemExit("No installed iPhone simulator runtime")
print(*sorted(choices)[-1])
PY
)
device=$(xcrun simctl create "SIGIL test $$" "$model" "$runtime")
echo "Running on temporary $model with $runtime"
SIGIL_TEST_APP="$probe" SIGIL_TEST_SIMULATOR="$device" \
  cargo test --locked -p editor-workbench --lib packs::integration::ios_application -- --exact --ignored --nocapture
