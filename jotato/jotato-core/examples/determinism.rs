//! Determinism probe: same ROM + same input script => same state hash every frame, and a
//! machine restored from a snapshot continues bit-identically.
//! cargo run --release --example determinism -- <genesis|snes> <rom> [frames]
//! Prints a digest of all per-frame hashes so other builds (wasm, ARM) can be compared.
use jotato_core::Machine;

fn script(frame: u32) -> (u32, u32) {
    // fixed pseudo-random pad masks (LCG), identical on every platform
    let x = frame.wrapping_mul(1_103_515_245).wrapping_add(12_345);
    (x & 0xF3FF, (x >> 7) & 0xF3FF)
}

fn run(sys: &str, rom: &[u8], from: u32, to: u32, m: &mut Machine) -> Vec<String> {
    (from..to)
        .map(|f| {
            let (a, b) = script(f);
            m.run_frame(a, b).unwrap_or_else(|_| panic!("frame {f}"));
            let _ = m.take_audio();
            let _ = (sys, rom);
            if std::env::var("HW").is_ok() { m.hardware_hash() } else { m.state_hash() }.unwrap_or_else(|_| panic!("hash"))
        })
        .collect()
}

fn digest(hs: &[String]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in hs.join(",").bytes() {
        h = (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{h:016x}")
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (sys, rom) = (a[1].as_str(), std::fs::read(&a[2]).expect("rom"));
    let n: u32 = a.get(3).map_or(600, |s| s.parse().unwrap());
    let boot = || Machine::new(sys, rom.clone(), None).unwrap_or_else(|_| panic!("boot"));

    let first = run(sys, &rom, 0, n, &mut boot());
    let second = run(sys, &rom, 0, n, &mut boot());
    let same_twice = first == second;

    let mut m = boot();
    let mut branch = run(sys, &rom, 0, n / 2, &mut m);
    let snap = m.snapshot().unwrap_or_else(|_| panic!("snapshot"));
    let mut restored = boot();
    restored.restore(&snap).unwrap_or_else(|_| panic!("restore"));
    branch.extend(run(sys, &rom, n / 2, n, &mut restored));
    let same_after_restore = branch == first;

    let distinct = first.iter().collect::<std::collections::HashSet<_>>().len();
    println!(
        "{sys}: frames {n}  twice-identical {same_twice}  restore-identical {same_after_restore}  distinct-states {distinct}  snapshot {} bytes  digest {}",
        snap.len(),
        digest(&first)
    );
    if !(same_twice && same_after_restore) {
        std::process::exit(1);
    }
}
