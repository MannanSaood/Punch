#!/usr/bin/env bash
# Runs the pairing and session tests against the real signalling server.
# The tests use a small stand-in otherwise.
set -euo pipefail
cd "$(dirname "$0")/../.."

work=$(mktemp -d)
server=
trap '[ -z "$server" ] || kill "$server"; rm -rf "$work"' EXIT
(cd server && go build -o "$work/punch-server" ./cmd)

port=18460
for test in rendezvous paired_transfer paired_sessions; do
    # A server each: together they would run into its rate limits.
    port=$((port + 1))
    PUNCH_PORT=$port "$work/punch-server" &
    server=$!
    curl --retry 20 --retry-connrefused --retry-delay 1 -fsS "http://127.0.0.1:$port/health"
    (cd core && PUNCH_TEST_SERVER=ws://127.0.0.1:$port cargo test --locked -p punch-core --test "$test")
    kill "$server"
    wait "$server" || true
    server=
done
