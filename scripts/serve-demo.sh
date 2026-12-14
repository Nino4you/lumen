#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/.."

cargo build -p lumivy-demo --lib --target wasm32-unknown-unknown --release

if ! command -v wasm-bindgen >/dev/null 2>&1; then
    echo "wasm-bindgen CLI not found. Install it with: cargo install wasm-bindgen-cli --version 0.2.130" >&2
    exit 1
fi

mkdir -p dist
wasm-bindgen --target web --remove-name-section --remove-producers-section --out-dir dist target/wasm32-unknown-unknown/release/lumivy_demo.wasm

cp examples/demo/index.html dist/index.html

exec python3 -m http.server ${PORT:-8080} -d dist
