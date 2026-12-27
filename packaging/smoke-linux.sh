#!/usr/bin/env bash
# Requires DISPLAY and a native GPU driver or Mesa's software Vulkan driver.
set -euo pipefail
export SIGIL_HOME
SIGIL_HOME="$(mktemp -d)"
sigil-editor --new-window &
pid=$!
trap 'kill "$pid" 2>/dev/null || true' EXIT
for i in $(seq 1 100); do
    kill -0 "$pid"
    if xdotool search --onlyvisible --name '^SIGIL' >/dev/null; then
        echo "SIGIL window visible"
        exit 0
    fi
    sleep .2
done
echo "No visible editor window" >&2
exit 1
