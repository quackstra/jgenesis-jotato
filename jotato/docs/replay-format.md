# `.jlog` replay format (version 1)

A replay is a ROM digest plus an input log, starting from power-on with no SRAM.
A per-frame hash chain over `Machine::hardware_hash()` detects desync.
Code: `jotato/jotato-core/src/replay.rs`. All integers little-endian.

| offset | size | field |
|---|---|---|
| 0 | 4 | magic `JLOG` |
| 4 | 2 | version u16 = 1 |
| 6 | 1 | system id u8: 1 = genesis, 2 = snes |
| 7 | 1 | flags u8, must be 0 |
| 8 | 32 | SHA-256 of the ROM file bytes |
| 40 | 4 | frame count F (u32, reader cap 2^23) |
| 44 | 4 | checkpoint interval K (u32, 0 = none) |
| 48 | 4 | run count R (u32, R <= F) |
| .. | 12*R | runs: count u32 (>= 1), p1 u32, p2 u32 — RLE of identical consecutive frames; counts must sum to F |
| .. | 4 | checkpoint count C (must equal F / K, or 0 when K = 0) |
| .. | 12*C | checkpoints: frame u32, chain u64 |
| .. | 8 | final chain u64 |

No trailing bytes are allowed. Any violation (bad magic/version/system/flags,
truncation, inconsistent counts) is an error; the reader never panics.

p1/p2 are the standard-gamepad bitmasks passed to `Machine::run_frame`.

## Hash chain

H = FNV-1a 64 (offset 0xcbf29ce484222325, prime 0x100000001b3).

- `chain_0 = H(rom_sha256)` (32 bytes)
- `chain_i = H(chain_{i-1} as u64 LE || hardware_hash_i as u64 LE)` where
  `hardware_hash_i` is the hardware hash after running frame i (1-based).

Checkpoint `{frame: f, chain}` stores `chain_f` for every f that is a multiple of K.
Replay compares each checkpoint as it goes; `first_mismatch` is the frame of the first
disagreeing checkpoint (the desync lies in `(f - K, f]`), or F if only the final
chain disagrees. A ROM whose SHA-256 differs from the header is rejected outright.

The chain is a desync detector, not a signature: anyone can recompute it.
