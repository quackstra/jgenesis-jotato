#!/bin/bash
# Cross-platform determinism gate: native (jotato-core determinism example, HW=1) vs wasm
# (jotato-wasm under node) vs golden/digests.json, per test cart. Exit 1 on any mismatch.
# Usage: tools/det-check.sh [frames]   (golden is only checked at its recorded frame count)
# Env: SKIP_BUILD=1 reuses $NODE_OUT; ROM_GENESIS / ROM_SNES override cart paths.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
jot="$(cd "$here/.." && pwd)"
root="$(cd "$jot/.." && pwd)"
export PATH="$HOME/.cargo/bin:$PATH"
golden="$jot/golden/digests.json"
n="${1:-$(node -p "require('$golden').frames")}"
export NODE_OUT="${NODE_OUT:-${TMPDIR:-/tmp}/jotato-wasm-node}"
[ -n "${SKIP_BUILD:-}" ] || "$jot/jotato-wasm/build.sh" >&2
gfr="$(node -p "require('$golden').frames")"
fail=0
for sys in genesis snes; do
  var="ROM_${sys^^}"
  rom="${!var:-$(node -p "require('$golden').carts.$sys.rom")}"
  native="$(cd "$root" && HW=1 cargo run -q --release --locked -p jotato-core --example determinism -- "$sys" "$rom" "$n")"
  nd="$(sed -n 's/.*digest \([0-9a-f]\{16\}\).*/\1/p' <<<"$native")"
  wasm="$(HW=1 node "$here/det-probe.cjs" "$NODE_OUT" "$sys" "$rom" "$n")"
  wd="$(sed -n 's/.*digest \([0-9a-f]\{16\}\).*/\1/p' <<<"$wasm")"
  gd="-"
  [ "$n" = "$gfr" ] && gd="$(node -p "require('$golden').carts.$sys.digest")"
  ok=1
  [ -n "$nd" ] && [ "$nd" = "$wd" ] || ok=0
  [ "$gd" = "-" ] || [ "$nd" = "$gd" ] || ok=0
  echo "$sys: frames $n  native $nd  wasm $wd  golden $gd  $([ $ok = 1 ] && echo PASS || echo FAIL)"
  [ $ok = 1 ] || fail=1
done
[ $fail = 0 ] && echo "det-check: PASS" || echo "det-check: FAIL"
exit $fail
