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
wait_for_file() {
    for _ in $(seq 1 90); do
        if grep -Fq -- "$1" "$2" 2>/dev/null; then return 0; fi
        kill -0 "$pid"
        sleep 0.1
    done
    echo "Timed out waiting for $1" >&2
    return 1
}
"$bin" "$tmp/SIGIL" "$f" >"$tmp/output" 2>&1 &
pid=$!
trap 'kill "$pid" 2>/dev/null || true; tail -10 "$tmp/output"; rm -rf "$tmp"' EXIT
w=$(timeout 14 xdotool search --sync --onlyvisible --pid "$pid" --name '^SIGIL$' | head -1)
xdotool windowfocus "$w"
wait_for_file "$f" "$SIGIL_HOME/session.json"
sleep 1
if [[ -n "$snap" ]]; then
    mkdir -p "$snap"
    import -window "$w" "$snap/editor.webp"
fi
xdotool key ctrl+End
sleep .25
xdotool type --delay 38 '// window test'
sleep .35
xdotool key ctrl+s
wait_for_file '// window test' "$f"
sleep .35
xdotool key ctrl+z
sleep .55
xdotool key ctrl+s
for _ in $(seq 1 70); do
    if ! grep -Fq '// window test' "$f"; then break; fi
    sleep 0.1
done
# Undo in this build steps through individual input events.
! grep -Fq '// window test' "$f" || exit 1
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
sleep .25
xdotool type --delay 35 'unsaved recovery'
sleep 1.3
for _ in $(seq 1 60); do
    if grep -Fq 'unsaved recovery' "$SIGIL_HOME"/recovery/*.json 2>/dev/null; then break; fi
    sleep 0.1
done
grep -Fq 'unsaved recovery' "$SIGIL_HOME"/recovery/*.json
kill -KILL "$pid"
wait "$pid" 2>/dev/null || true
# Verify recovery independently from reopening the saved session.
mv "$SIGIL_HOME/session.json" "$tmp/previous-session"
"$bin" --new-window >>"$tmp/output" 2>&1 &
pid=$!
w=$(timeout 14 xdotool search --sync --onlyvisible --pid "$pid" --name '^SIGIL$' |head -1)
xdotool windowfocus "$w"
sleep 2
xdotool key ctrl+shift+p
sleep .8
xdotool type --delay 55 'restore'
sleep .5
xdotool key Return
sleep 1.1
if [[ -n "$snap" ]]; then import -window "$w" "$snap/restore.webp"; fi
kill -0 "$pid"
if [[ "${SIGIL_LEGACY_RECOVERY:-0}" == 1 ]]; then
    xdotool mousemove --window "$w" 430 414
    sleep .35
    xdotool click 1
else
    xdotool key Down Up Return
fi
wait_for_file "$f" "$SIGIL_HOME/session.json"
sleep .5
xdotool key ctrl+s
wait_for_file 'unsaved recovery' "$f"
echo "Window, edit, save, undo, forced crash, restore and resave passed"
