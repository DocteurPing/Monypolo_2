#!/usr/bin/env bash
# Launches the server and two clients for local 2-player testing.
# Ctrl+C stops everything.
set -euo pipefail

cd "$(dirname "$0")/.."

LOG_DIR="$(mktemp -d)"
PIDS=()

cleanup() {
    echo "Stopping server and clients..."
    kill "${PIDS[@]}" 2>/dev/null || true
}
trap cleanup EXIT INT TERM

echo "Starting server..."
cargo run -p server >"$LOG_DIR/server.log" 2>&1 &
PIDS+=("$!")

echo "Waiting for server to be ready..."
for _ in $(seq 1 60); do
    grep -q "Server running" "$LOG_DIR/server.log" 2>/dev/null && break
    sleep 1
done

echo "Starting client 1..."
cargo run -p client >"$LOG_DIR/client1.log" 2>&1 &
PIDS+=("$!")

echo "Starting client 2..."
cargo run -p client >"$LOG_DIR/client2.log" 2>&1 &
PIDS+=("$!")

echo
echo "Server + 2 clients running (logs in $LOG_DIR)."
echo "Press Ctrl+C to stop everything."

wait
