// Wasm side of det-check: same LCG input script + digest as
// jotato-core/examples/determinism.rs (FNV-1a 64 over comma-joined per-frame hex hashes).
// node det-probe.cjs <pkg-nodejs-dir> <genesis|snes> <rom> [frames]
// Env: HW=1 -> hardware_hash (else state_hash); BENCH=1 -> also print ms per hash call.
const path = require("path");
const fs = require("fs");
const [pkg, sys, romPath, n = "600"] = process.argv.slice(2);
const { Machine } = require(path.resolve(pkg, "jotato_wasm.js"));
const rom = fs.readFileSync(romPath);
const script = (f) => {
  const x = (Math.imul(f, 1103515245) + 12345) >>> 0;
  return [x & 0xf3ff, (x >>> 7) & 0xf3ff];
};
const m = new Machine(sys, new Uint8Array(rom), undefined);
const hw = !!process.env.HW;
const hs = [];
let tRun = 0, tHash = 0;
for (let f = 0; f < Number(n); f++) {
  const [a, b] = script(f);
  let t = performance.now();
  m.run_frame(a, b);
  m.take_audio();
  tRun += performance.now() - t;
  t = performance.now();
  hs.push(hw ? m.hardware_hash() : m.state_hash());
  tHash += performance.now() - t;
}
let h = 0xcbf29ce484222325n;
for (const b of Buffer.from(hs.join(","))) h = ((h ^ BigInt(b)) * 0x100000001b3n) & 0xffffffffffffffffn;
console.log(`${sys} wasm: frames ${n}  digest ${h.toString(16).padStart(16, "0")}`);
if (process.env.BENCH) {
  console.log(`${sys} wasm: run_frame ${(tRun / n).toFixed(3)} ms  ${hw ? "hardware_hash" : "state_hash"} ${(tHash / n).toFixed(3)} ms`);
}
