#!/usr/bin/env bash
# Isolated X11 only. No automatic installation or model downloads.
# Usage: xvfb-run -a -s '-screen 0 1400x900x24' bash validation/agent/x11-local.sh /path/to/llama-server /path/to/model.gguf [sigil-editor]
set -euo pipefail
server_bin=$(realpath "$1")
model=$(realpath "$2")
editor=$(realpath "${3:-target/release/sigil-editor}")
dir=$(dirname "$0")
test -x "$server_bin" && test -x "$editor" && test -s "$model"
for program in xdotool import convert tesseract curl python3; do command -v "$program" >/dev/null; done
if [[ $(xdotool getdisplaygeometry) != '1400 900' ]] ||
   xdotool search --onlyvisible --name '.' >/dev/null 2>&1; then
    echo 'Use an empty 1400x900 Xvfb display for the keyboard and pointer test.' >&2
    exit 1
fi
tmp=$(mktemp -d)
export SIGIL_HOME="$tmp/config" OMP_THREAD_LIMIT=1
mkdir -p "$SIGIL_HOME" "$tmp/demo"
printf 'color = "red"\n' >"$tmp/demo/a.py"
printf 'accent = "red"\n' >"$tmp/demo/b.py"
port=$(python3 - <<'PY'
import socket
with socket.socket() as s:
    s.bind(('127.0.0.1',0))
    print(s.getsockname()[1])
PY
)
cat >"$SIGIL_HOME/agent.toml" <<TOML
provider = "OpenAi"
endpoint = "http://127.0.0.1:$port/v1/chat/completions"
model = "qwen-coder"
TOML
cat >"$SIGIL_HOME/settings.toml" <<'TOML'
[keys]
"Agents"="F7"
"Workspace trust"="F8"
TOML
server=
pid=
cleanup() {
    local code=$?
    if [[ $code -ne 0 ]]; then
        tail -8 "$tmp/server.log" || :
        if [[ -f "$tmp/screen.txt" ]]; then tail -16 "$tmp/screen.txt"; fi
    fi
    for process in "$pid" "$server"; do
        if [[ -n "$process" ]]; then
            kill "$process" 2>/dev/null || :
            wait "$process" || :
        fi
    done
    rm -rf "$tmp"
}
trap cleanup EXIT
# The schema restricts output structure. The model must infer all paths and edits.
LD_LIBRARY_PATH="$(dirname "$server_bin"):${LD_LIBRARY_PATH:-}" "$server_bin" \
    -m "$model" --alias qwen-coder --host 127.0.0.1 --port "$port" --offline --no-ui \
    -c 2048 -np 1 -t 4 -n 384 --temp 0.0 -s 7 --json-schema-file "$dir/edits.json" >"$tmp/server.log" 2>&1 &
server=$!
ready=false
for _ in {1..120}; do
    kill -0 "$server"
    if curl --noproxy '*' -sf --max-time 2 "http://127.0.0.1:$port/health" >/dev/null; then ready=true; break; fi
    sleep .4
done
test "$ready" == true
"$editor" "$tmp/demo" "$tmp/demo/a.py" >"$tmp/editor.log" 2>&1 &
pid=$!
w=$(timeout 25 xdotool search --sync --onlyvisible --pid "$pid" --name '^SIGIL$'|head -1)
xdotool windowfocus "$w"
focused() {
    kill -0 "$pid"
    [[ $(xdotool getwindowfocus) == "$w" ]]
}
key() { focused; xdotool key --clearmodifiers "$@"; sleep .63; }
type_text() { focused; xdotool type --clearmodifiers --delay 35 -- "$1"; sleep .55; }
click() { focused; xdotool mousemove --window "$w" "$1" "$2"; sleep .28; xdotool click 1; sleep .55; }
visible() {
    for _ in {1..32}; do
        sleep .4
        focused
        import -window "$w" "$tmp/screen.png"
        convert "$tmp/screen.png" -resize 180% -colorspace Gray -negate "$tmp/read.png"
        tesseract "$tmp/read.png" stdout --psm 11 2>/dev/null >"$tmp/screen.txt"
        if grep -iEq "$1" "$tmp/screen.txt"; then return; fi
    done
    echo "UI did not show $1" >&2
    return 1
}
original() {
    printf 'color = "red"\n' | cmp - "$tmp/demo/a.py"
    printf 'accent = "red"\n' | cmp - "$tmp/demo/b.py"
}
sleep 1.5
key F8
visible 'Confirm'
click 383 445
key F7
visible 'Load profile'
click 342 703
visible 'Propose edits'
click 568 577
click 221 606
click 116 636
click 83 627
type_text b.py
click 82 679
type_text 'In both a.py and b.py change the word red to blue. Return two edits, one per file. Use old red and new blue.'
click 86 718
visible '2 files'
original
if grep -q 'processing task' "$tmp/server.log"; then echo 'Early inference detected'; exit 1; fi
echo 'Local preview includes both fixture files.'
click 95 751
visible 'Review edits in 2 files'
original
click 83 721
visible 'Proposed changes'
grep -q 'blue' "$tmp/screen.txt"
original
echo 'Received a real two-file proposal with unchanged source files.'
click 105 755
key ctrl+a
type_text 'accent = "navy"'
click 307 511
visible 'Write 2 files'
click 55 630
visible 'navy'
original
click 57 571
visible 'Undo last write'
printf 'color = "blue"\n' | cmp - "$tmp/demo/a.py"
printf 'accent = "navy"\n' | cmp - "$tmp/demo/b.py"
echo 'Wrote both verified edits, including a manual change to the second proposal.'
click 330 730
visible 'Restored 2 files'
original
test ! -d "$SIGIL_HOME/conversations"
grep -E '^(Name|VmRSS|VmHWM)' "/proc/$server/status" "/proc/$pid/status"
echo 'Grouped undo restored both originals. Opt-in history remained off.'
