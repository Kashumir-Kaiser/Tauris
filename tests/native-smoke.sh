#!/usr/bin/env bash
# Run under a private Xvfb display and D-Bus session with a bundled Tauri build.
# Optional first argument selects another installed binary.
set -euo pipefail
cd "$(dirname "$0")/.."
binary="${1:-src-tauri/target/debug/tauris}"
mkdir -p src-tauri/target
TAURIS_DATA_DIR="$(mktemp -d "$PWD/src-tauri/target/native-smoke.XXXXXX")"
export TAURIS_DATA_DIR
export XDG_CACHE_HOME="$TAURIS_DATA_DIR/cache"
export XDG_DATA_HOME="$TAURIS_DATA_DIR/share"
export XDG_CONFIG_HOME="$TAURIS_DATA_DIR/config"
export OMP_THREAD_LIMIT=1
echo "Isolated smoke profile: $TAURIS_DATA_DIR"

"$binary" &
pid=$!
trap 'kill "$pid" 2>/dev/null || true; wait "$pid" 2>/dev/null || true' EXIT
window="$(timeout 20 xdotool search --sync --onlyvisible --name 'Tauris' | head -1)"
xdotool windowfocus "$window"
wait_for_text() {
    local image="$TAURIS_DATA_DIR/$1.png" pattern="$2"
    for attempt in {1..20}; do
        sleep 0.5
        import -window "$window" "$image"
        tesseract "$image" stdout --psm 11 2>/dev/null > "$image.txt"
        if grep -iEq "$pattern" "$image.txt"; then return; fi
    done
    cat "$image.txt" >&2
    echo "Could not find $pattern in $image" >&2
    exit 1
}
wait_for_text today 'Upcoming deadlines|Plan your first deadline'

xdotool key n
wait_for_text modal 'Add reminder|Description|Priority'
xdotool type --delay 25 'Thesis Review'
xdotool key Return
wait_for_text saved 'Revision|Start writing|Normal text'

id="$(python3 - "$TAURIS_DATA_DIR/tauris.db" <<'PY'
import sqlite3
import sys

db = sqlite3.connect('file:' + sys.argv[1] + '?mode=ro', uri=True)
ids = db.execute(
    "SELECT d.id FROM deadlines d JOIN documents doc ON doc.deadline_id=d.id "
    "WHERE d.title='Thesis Review'"
).fetchall()
assert len(ids) == 1, "Could not create a deadline and a draft through the native UI"
print(ids[0][0])
PY
)"

# Navigate away first. Only a delivered desktop link should reopen the editor.
read -r x y < <(tesseract "$TAURIS_DATA_DIR/saved.png" stdout --psm 11 tsv 2>/dev/null | \
    awk '$12 == "Settings" {print int($7+$9/2),int($8+$10/2)}')
xdotool mousemove --window "$window" "$x" "$y" click 1
wait_for_text settings 'Appearance|MCP access'
timeout 15 "$binary" "tauris://deadline/$id"
kill -0 "$pid"
wait_for_text draft 'Revision|Start writing|Normal text'
echo "Created a deadline and draft and forwarded its desktop link."

timeout 15 "$binary" "tauris://project/personal"
kill -0 "$pid"
wait_for_text project 'Add existing|Unresolved issues|Overview'
echo "Opened the project overview through a desktop link."

# A background sign-in should initialize the bridge but stay hidden even
# after the startup watchdog expires. A normal launch reuses that process.
kill "$pid"
wait "$pid" || true
TAURIS_DATA_DIR="$TAURIS_DATA_DIR/background"
mkdir -p "$TAURIS_DATA_DIR"
"$binary" --background &
pid=$!
for attempt in {1..100}; do
    kill -0 "$pid"
    [[ -f "$TAURIS_DATA_DIR/bridge.json" ]] && break
    sleep 0.2
done
test -f "$TAURIS_DATA_DIR/bridge.json"
sleep 2
if xdotool search --onlyvisible --name 'Tauris'; then
    echo "Background launch displayed a window" >&2
    exit 1
fi
timeout 15 "$binary"
kill -0 "$pid"
window="$(timeout 20 xdotool search --sync --onlyvisible --name 'Tauris' | head -1)"
wait_for_text reopened 'Upcoming deadlines|Plan your first deadline'
echo "Background startup stayed hidden until a second launch restored the workspace."
