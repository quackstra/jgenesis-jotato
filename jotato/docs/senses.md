# Senses maps

A senses map names values in a cartridge's memory so bots, dashboards and tests can read
`player_x` instead of `$FF0000`. One JSON file per cart in `jotato/senses/<cart>.json`;
parsed and validated by `jotato_core::senses::parse`.

```json
{
  "cart": "jotato-input-genesis",
  "system": "genesis",
  "notes": "optional free text",
  "senses": [
    {"name": "player_x", "addr": "0xFF0000", "type": "u16be", "unit": "px", "notes": "..."},
    {"name": "held_a",   "addr": "0xFF0002", "type": "bool_bit", "bit": 6}
  ]
}
```

Top level: `cart` (string, required), `system` (`genesis` | `snes`, required),
`notes` (optional), `senses` (array, required). Unknown keys are rejected.

Each sense:

| key   | required | meaning |
|-------|----------|---------|
| name  | yes | snake_case `[a-z_][a-z0-9_]*`, unique in the file |
| addr  | yes | CPU bus address: hex string `"0xFF0000"` / `"$7E0000"` or integer, <= 24 bits |
| type  | yes | `u8`, `u16be`, `u16le`, `s16be`, `bool_bit` |
| bit   | bool_bit only | 0..=7, bit of the byte at `addr` |
| unit  | no | free text (px, frames, hp) |
| notes | no | free text |

Address spaces: Genesis work RAM is `$FF0000-$FFFFFF` (68000 big-endian); SNES WRAM is
`$7E0000-$7FFFFF` (65816 little-endian, so 16-bit values are usually `u16le`).

Reading: `Sense::read(&dyn Peek)` / `SensesMap::read_all`. `Peek` is a one-method trait
(`peek(addr, len) -> Result<Vec<u8>, Error>`), so any memory source plugs in. Today the only
implementor is `peek::WorkRam`, a work-RAM copy from `Machine::debug_work_ram()`; the
bus-taps API can implement `Peek` directly.

Shipped maps: `jotato-input-genesis.json`, `jotato-input-snes.json` for the self-written
input carts in `jotato/test_carts.py` (tested by `jotato-core/tests/input_determinism.rs`).
