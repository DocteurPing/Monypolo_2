#!/usr/bin/env bash
# Starts the release builds of the server and the game, and checks that the game
# gets a connection and keeps running. Build them first:
#
#   cargo build --workspace --release
#
# Opens a window for some seconds. Without a screen, use xvfb-run.
set -euo pipefail

cd "$(dirname "$0")/.."

export MONYPOLO_ADDRESS=127.0.0.1:18080
SECONDS_TO_RUN=20
LOG_DIR="$(mktemp -d)"
PIDS=()

cleanup() {
    kill "${PIDS[@]}" 2>/dev/null || true
    rm -rf "$LOG_DIR"
}
trap cleanup EXIT

fail() {
    echo "$1"
    echo "--- The server said:"
    cat "$LOG_DIR/server.log"
    echo "--- The game said:"
    cat "$LOG_DIR/client.log"
    exit 1
}

touch "$LOG_DIR/client.log"
target/release/server >"$LOG_DIR/server.log" 2>&1 &
SERVER=$!
PIDS+=("$SERVER")
for _ in $(seq 1 50); do
    grep -q "Server running" "$LOG_DIR/server.log" && break
    sleep 0.1
done
grep -q "Server running" "$LOG_DIR/server.log" || fail "The server did not start."

target/release/client >"$LOG_DIR/client.log" 2>&1 &
CLIENT=$!
PIDS+=("$CLIENT")
sleep "$SECONDS_TO_RUN"

kill -0 "$CLIENT" 2>/dev/null || fail "The game has stopped."
kill -0 "$SERVER" 2>/dev/null || fail "The server has stopped."
if grep -q "No connection to" "$LOG_DIR/client.log"; then
    fail "The game did not reach the server."
fi
if grep -q "panicked" "$LOG_DIR/client.log" "$LOG_DIR/server.log"; then
    fail "Something went wrong."
fi
echo "The server and the game ran for $SECONDS_TO_RUN seconds."
