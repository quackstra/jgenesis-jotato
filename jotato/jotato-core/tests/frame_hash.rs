//! frame_hash: same determinism guarantees as hardware_hash, at a cost that fits every frame.

use jotato_core::Machine;
use std::time::Instant;

const GEN: &[u8] = include_bytes!("carts/input_genesis.bin");
const SNES: &[u8] = include_bytes!("carts/input_snes.bin");

fn script(f: u32) -> (u32, u32) {
    let x = f.wrapping_mul(1_103_515_245).wrapping_add(12_345);
    (x & 0xF3FF, (x >> 7) & 0xF3FF)
}

fn run(m: &mut Machine, from: u32, to: u32) -> Vec<u64> {
    (from..to)
        .map(|f| {
            let (a, b) = script(f);
            m.run_frame(a, b).unwrap();
            let _ = m.take_audio();
            m.frame_hash().unwrap()
        })
        .collect()
}

#[test]
fn frame_hash_is_deterministic_and_restorable() {
    for (sys, rom) in [("genesis", GEN), ("snes", SNES)] {
        let boot = || Machine::new(sys, rom.to_vec(), None).unwrap();
        let a = run(&mut boot(), 0, 240);
        let b = run(&mut boot(), 0, 240);
        assert_eq!(a, b, "{sys}: twice");
        let mut m = boot();
        let mut c = run(&mut m, 0, 120);
        let snap = m.snapshot().unwrap();
        let mut r = boot();
        r.restore(&snap).unwrap();
        assert_eq!(r.frame_hash().unwrap(), *c.last().unwrap(), "{sys}: restored machine hashes the same");
        c.extend(run(&mut r, 120, 240));
        assert_eq!(a, c, "{sys}: restore");
        let distinct = a.iter().collect::<std::collections::HashSet<_>>().len();
        assert!(distinct > 200, "{sys}: inputs must reach state ({distinct} distinct)");
        // taps never change the digest
        let mut t = boot();
        t.watch(if sys == "genesis" { 0xFF_0000..0xFF_0100 } else { 0x7E_0000..0x7E_0100 }).unwrap();
        assert_eq!(run(&mut t, 0, 240), a, "{sys}: taps on");
    }
}

#[test]
#[ignore = "timing; run with --release --include-ignored --nocapture"]
fn frame_hash_cost() {
    for (sys, rom) in [("genesis", GEN), ("snes", SNES)] {
        let mut m = Machine::new(sys, rom.to_vec(), None).unwrap();
        for f in 0..60 {
            let (a, b) = script(f);
            m.run_frame(a, b).unwrap();
        }
        let time = |f: &dyn Fn() -> ()| {
            let t = Instant::now();
            for _ in 0..50 {
                f();
            }
            t.elapsed().as_secs_f64() * 1000.0 / 50.0
        };
        let fast = time(&|| {
            m.frame_hash().unwrap();
        });
        let old = time(&|| {
            m.hardware_hash().unwrap();
        });
        let t = Instant::now();
        for f in 0..120 {
            let (a, b) = script(f);
            m.run_frame(a, b).unwrap();
        }
        let frame = t.elapsed().as_secs_f64() * 1000.0 / 120.0;
        println!("{sys}: frame_hash {fast:.3} ms  hardware_hash {old:.3} ms  run_frame {frame:.3} ms");
    }
}
