#!/usr/bin/env bash
set -euo pipefail
base=$(mktemp -d)
trap 'rm -rf "$base"' EXIT
cc -Wall -Werror -O2 -fPIC -shared -o "$base/guard.so" scripts/offline-linux.c -ldl
export SIGIL_PROBE_BIN
SIGIL_PROBE_BIN="$(realpath "${1:-target/release/sigil-editor}")"
export SIGIL_NETWORK_RECORD="$base/report"
export SIGIL_GUARD="$base/guard.so"
cat >"$base/editor" <<'SH'
#!/usr/bin/env bash
exec env LD_PRELOAD="$SIGIL_GUARD" "$SIGIL_PROBE_BIN" "$@"
SH
chmod +x "$base/editor"
bash scripts/ui-smoke.sh "$base/editor"
test "$(grep -c '^loaded$' "$base/report")" -ge 2
if grep -q 'non-loopback' "$base/report"; then
    echo "External network attempt during local editing" >&2
    exit 1
fi
echo "No non-loopback connect/sendto/sendmsg observed"
