#!/usr/bin/env bash
# Exercise a fresh installed application without X11 on a private compositor.
set -euo pipefail
tmp=$(mktemp -d)
unset DISPLAY WAYLAND_DISPLAY
export XDG_RUNTIME_DIR="$tmp" SIGIL_HOME="$tmp/profile"
cleanup() {
    if [[ -n "${editor:-}" ]]; then
        kill "$editor" 2>/dev/null || :
        wait "$editor" 2>/dev/null || :
    fi
    kill "$compositor" 2>/dev/null || :
    wait "$compositor" 2>/dev/null || :
    rm -rf "$tmp"
}
weston --backend=headless-backend.so --socket=sigil-wayland --idle-time=0 \
       --width=1366 --height=768 --log="$tmp/weston.log" &
compositor=$!
trap cleanup EXIT
export WAYLAND_DISPLAY=sigil-wayland
for _ in {1..100}; do
    [[ -S "$tmp/$WAYLAND_DISPLAY" ]] && break
    if ! kill -0 "$compositor" 2>/dev/null; then break; fi
    sleep .1
done
if [[ ! -S "$tmp/$WAYLAND_DISPLAY" ]]; then
    tail -30 "$tmp/weston.log"
    exit 1
fi
printf 'fn main() {}\n' >"$tmp/wayland probe.rs"
WAYLAND_DEBUG=client SIGIL_RENDER_INFO=1 WGPU_BACKEND=vulkan \
    sigil-editor "$tmp/wayland probe.rs" >"$tmp/desktop.log" 2>&1 &
editor=$!
for _ in {1..180}; do
    if ! kill -0 "$editor" 2>/dev/null; then break; fi
    if grep -q 'wayland probe.rs' "$SIGIL_HOME/session.json" 2>/dev/null &&
        grep -Eq 'wl_surface.*attach\(wl_buffer' "$tmp/desktop.log" &&
        grep -Eq 'wl_surface.*commit\(' "$tmp/desktop.log"; then
        sleep 1
        kill -0 "$editor"
        grep -m1 'AdapterInfo' "$tmp/desktop.log" || :
        echo 'Installed SIGIL opened a source file and submitted a Wayland buffer.'
        exit 0
    fi
    sleep .2
done
tail -20 "$tmp/weston.log"
tail -35 "$tmp/desktop.log"
exit 1
