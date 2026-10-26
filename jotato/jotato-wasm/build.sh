#!/bin/bash
# Build jotato-wasm: --target web into jotato-wasm/pkg (browser player), and optionally
# --target nodejs into $NODE_OUT (used by tools/det-check.sh). Needs rustup's
# wasm32-unknown-unknown target and wasm-bindgen-cli 0.2.118 (matches the crate pin).
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../.." && pwd)"
export PATH="$HOME/.cargo/bin:$PATH"
tdir="${CARGO_TARGET_DIR:-$root/target}"
(cd "$root" && cargo build --release --locked -p jotato-wasm --target wasm32-unknown-unknown)
wasm="$tdir/wasm32-unknown-unknown/release/jotato_wasm.wasm"
rm -rf "$here/pkg" && mkdir -p "$here/pkg"
wasm-bindgen --target web --out-dir "$here/pkg" "$wasm"
(cd "$here/pkg" && sha256sum jotato_wasm_bg.wasm jotato_wasm.js > SHA256SUMS && cat SHA256SUMS)
if [ -n "${NODE_OUT:-}" ]; then
  rm -rf "$NODE_OUT" && mkdir -p "$NODE_OUT"
  wasm-bindgen --target nodejs --no-typescript --out-dir "$NODE_OUT" "$wasm"
  echo "nodejs build: $NODE_OUT"
fi
ls -l "$here/pkg/jotato_wasm_bg.wasm"
