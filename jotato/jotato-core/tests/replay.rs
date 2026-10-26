//! Replay layer pass/fail criteria. Test carts are our own (jotato/make_test_rom.py).
use jotato_core::replay::{self, Log};

const CARTS: [(&str, &str); 2] = [("genesis", "/tmp/jg-gen.md"), ("snes", "/tmp/jg-snes.sfc")];

fn rom(path: &str) -> Option<Vec<u8>> {
    match std::fs::read(path) {
        Ok(r) => Some(r),
        Err(_) => {
            eprintln!("skip: {path} missing (run jotato/make_test_rom.py)");
            None
        }
    }
}

// (a) record 300 LCG frames, replay: no mismatch, identical final chain, byte round-trip.
#[test]
#[ignore = "emulates ~1500 frames/cart; run: cargo test --release -p jotato-core --test replay -- --include-ignored"]
fn record_replay_roundtrip() {
    for (sys, path) in CARTS {
        let Some(rom) = rom(path) else { continue };
        let inputs = replay::script("lcg", 300, 7).unwrap();
        let log = replay::record(sys, &rom, &inputs, 30).unwrap();
        assert_eq!(log.checkpoints.len(), 10);
        let bytes = log.to_bytes();
        let back = Log::from_bytes(&bytes).unwrap();
        assert_eq!(back, log);
        let r = replay::replay(&rom, &back).unwrap();
        assert_eq!(r.first_mismatch, None, "{sys}");
        assert_eq!(r.final_chain, log.final_chain, "{sys}");
        assert_eq!(r.frames, 300);
    }
}

// (b) tampering: input flip still runs; corrupted checkpoint is located; wrong ROM rejected.
#[test]
#[ignore = "emulates ~1500 frames/cart; run: cargo test --release -p jotato-core --test replay -- --include-ignored"]
fn tamper_detection() {
    for (sys, path) in CARTS {
        let Some(rom) = rom(path) else { continue };
        let inputs = replay::script("lcg", 300, 7).unwrap();
        let log = replay::record(sys, &rom, &inputs, 30).unwrap();

        let mut flipped = log.clone();
        flipped.inputs[150].0 ^= 1;
        let r = replay::replay(&rom, &flipped).unwrap();
        // If the cart reads pads the chain diverges at the first checkpoint >= 151.
        if let Some(k) = r.first_mismatch {
            assert_eq!(k, 180, "{sys}");
        }
        eprintln!("{sys}: input flip @150 -> first_mismatch {:?}", r.first_mismatch);

        let mut bad_cp = log.clone();
        bad_cp.checkpoints[4].chain ^= 1; // checkpoint at frame 150
        let bad_cp = Log::from_bytes(&bad_cp.to_bytes()).unwrap();
        let r = replay::replay(&rom, &bad_cp).unwrap();
        assert_eq!(r.first_mismatch, Some(150), "{sys}");

        let mut bad_final = log.clone();
        bad_final.final_chain ^= 1;
        assert_eq!(replay::replay(&rom, &bad_final).unwrap().first_mismatch, Some(300));

        let mut bad_rom = log.clone();
        bad_rom.rom_sha256[0] ^= 0xff;
        assert!(replay::replay(&rom, &bad_rom).is_err(), "{sys}");
    }
}

// (c) truncated / garbage files -> Err, never panic.
#[test]
fn malformed_logs_rejected() {
    let log = Log {
        system: replay::System::Genesis,
        rom_sha256: [9; 32],
        inputs: replay::script("lcg", 100, 3).unwrap(),
        checkpoint_every: 10,
        checkpoints: (1..=10).map(|i| replay::Checkpoint { frame: i * 10, chain: u64::from(i) }).collect(),
        final_chain: 42,
    };
    let bytes = log.to_bytes();
    assert_eq!(Log::from_bytes(&bytes).unwrap(), log);
    for n in 0..bytes.len() {
        assert!(Log::from_bytes(&bytes[..n]).is_err(), "truncated at {n}");
    }
    let mut extra = bytes.clone();
    extra.push(0);
    assert!(Log::from_bytes(&extra).is_err());
    let mut bad_magic = bytes.clone();
    bad_magic[0] = b'X';
    assert!(Log::from_bytes(&bad_magic).is_err());
    let mut bad_ver = bytes.clone();
    bad_ver[4] = 99;
    assert!(Log::from_bytes(&bad_ver).is_err());
    let mut bad_sys = bytes.clone();
    bad_sys[6] = 7;
    assert!(Log::from_bytes(&bad_sys).is_err());
    // single-byte corruption anywhere must not panic
    for i in 0..bytes.len() {
        let mut b = bytes.clone();
        b[i] ^= 0xa5;
        let _ = Log::from_bytes(&b);
    }
    // pseudo-random garbage (with and without a valid header)
    let mut s: u32 = 1;
    for len in 0..400usize {
        let mut g: Vec<u8> = (0..len)
            .map(|_| {
                s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (s >> 24) as u8
            })
            .collect();
        let _ = Log::from_bytes(&g);
        if len >= 8 {
            g[..8].copy_from_slice(&bytes[..8]);
            let _ = Log::from_bytes(&g);
        }
    }
    // huge declared counts must not allocate/panic
    let mut huge = bytes.clone();
    huge[40..44].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(Log::from_bytes(&huge).is_err());
}
