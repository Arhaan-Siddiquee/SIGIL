#!/usr/bin/env bash
# Under X11 or xvfb-run. Operates exclusively on a new temporary workspace.
set -euo pipefail
bin=${1:-target/release/sigil-editor}
snap=${2:-}
tmp=$(mktemp -d)
export SIGIL_HOME="$tmp/config" SIGIL_RENDER_INFO=1
mkdir -p "$tmp/SIGIL"
cp -R crates "$tmp/SIGIL"
cp README.md Cargo.toml "$tmp/SIGIL/"
f=$tmp/SIGIL/crates/buffer/src/lib.rs
cp "$f" "$tmp/base"
"$bin" "$tmp/SIGIL" "$f" >"$tmp/output" 2>&1 &
pid=$!
trap 'kill "$pid" 2>/dev/null || true; tail -10 "$tmp/output"' EXIT
w=$(timeout 14 xdotool search --sync --onlyvisible --pid "$pid" --name '^SIGIL$' | head -1)
xdotool windowfocus "$w"
sleep 1
if [[ -n "$snap" ]]; then
    mkdir -p "$snap"
    import -window "$w" "$snap/editor.webp"
fi
xdotool key ctrl+End
xdotool type --delay 38 '// window test'
xdotool key ctrl+s
sleep 1
grep -q '// window test' "$f"
xdotool key ctrl+z
sleep .2
xdotool key ctrl+s
sleep .4
# Undo in this build steps through individual input events.
test "$(tail -c 1 "$f")" != 't'
xdotool key ctrl+shift+p
sleep .3
xdotool type --delay 30 'history'
sleep .3
if [[ -n "$snap" ]]; then import -window "$w" "$snap/palette.webp"; fi
xdotool key Escape
sleep .2
xdotool key ctrl+shift+f
sleep .4
if [[ -n "$snap" ]]; then import -window "$w" "$snap/search.webp"; fi
xdotool key ctrl+shift+f
sleep .2
xdotool key ctrl+End
xdotool type --delay 35 'unsaved recovery'
sleep 1.3
test -s "$(find "$SIGIL_HOME/recovery" -name '*.json' -print -quit)"
kill -KILL "$pid"
wait "$pid" 2>/dev/null || true
"$bin" --new-window >>"$tmp/output" 2>&1 &
pid=$!
w=$(timeout 14 xdotool search --sync --onlyvisible --pid "$pid" --name '^SIGIL$' |head -1)
xdotool windowfocus "$w"
sleep 0.85
xdotool key ctrl+shift+p
sleep .25
xdotool type --delay 42 'restore'
sleep .2
xdotool key Return
sleep .5
if [[ -n "$snap" ]]; then import -window "$w" "$snap/restore.webp"; fi
kill -0 "$pid"
xdotool mousemove --window "$w" 430 414 click 1
sleep .6
xdotool key ctrl+s
sleep .65
grep -q 'unsaved recovery' "$f"
echo "Window, edit, save, undo, forced crash, restore and resave passed"
