# jotato — couch-jotato's fork of jgenesis (GPL-3.0)

The bit-sim treatment for retro cores: deterministic frame stepping, snapshots, hashes of
hardware state only, input logs, hash chains and bus taps. Upstream is jgenesis
(https://github.com/jsgroth/jgenesis), forked at v0.14.1 (`cbe7f129`). Fork patches stay small
and live in the cores; the new layer lives in `jotato/`.

Fork patches so far:
- `snes-core/src/memory.rs`: power-on RAM is a fixed xorshift pattern, not `rand::random`.
- `genesis-core/src/api.rs`: `GenesisEmulator::encode_hardware_state()`.

Determinism probe: `cargo run --release -p jotato-core --example determinism -- <genesis|snes> <rom>`
(`HW=1` hashes hardware only). Test carts: `python3 jotato/make_test_rom.py <nes|genesis|snes>`.
