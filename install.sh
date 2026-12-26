#!/bin/sh
# Builds Punch from this copy of the source code and installs it for you only.
# Run with: ./install.sh
set -eu
cd "$(dirname "$0")"

if ! command -v cargo >/dev/null 2>&1; then
    echo "Punch is built with Rust, which was not found." >&2
    echo "Install it from https://rustup.rs, open a new terminal and run this again." >&2
    exit 1
fi

if command -v npm >/dev/null 2>&1; then
    echo "Building the dashboard..."
    (cd dashboard && npm ci --no-audit --no-fund && npm run build)
else
    echo "Node.js was not found, so 'punch dashboard' will not work. The rest will."
fi

echo "Building Punch. The first time takes several minutes..."
# From inside core, so that rustup uses the Rust version Punch is tested with.
(cd core && cargo install --locked --path punch-cli)

echo
echo "Punch is installed. Try it:"
echo "  punch send <file>      get a code for a file"
echo "  punch receive <code>   type the code on the other device"
