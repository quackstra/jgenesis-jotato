//! jotato: audio is a client of the machine. The resampler is not part of snapshots or
//! state hashes, yet take_audio() keeps producing ~800 stereo frames per video frame, both
//! before and after restoring a snapshot (into a fresh machine and into the same machine).
//! Carts come from jotato/make_test_rom.py (our own content): /tmp/jg-gen.md, /tmp/jg-snes.sfc,
//! overridable with JOTATO_GEN_ROM / JOTATO_SNES_ROM.
use jotato_core::Machine;

fn rom(var: &str, default: &str) -> Vec<u8> {
    let path = std::env::var(var).unwrap_or_else(|_| default.to_string());
    std::fs::read(&path)
        .unwrap_or_else(|e| panic!("{path}: {e} (generate with jotato/make_test_rom.py)"))
}

/// Runs `frames` frames and returns stereo frames produced per video frame (average).
fn audio_rate(m: &mut Machine, frames: u32) -> f64 {
    let mut total = 0usize;
    for f in 0..frames {
        m.run_frame(f & 0xF3FF, 0).expect("run_frame");
        let samples = m.take_audio();
        assert_eq!(samples.len() % 2, 0, "stereo interleaved");
        assert!(samples.iter().all(|s| s.is_finite()), "finite samples");
        total += samples.len() / 2;
    }
    total as f64 / f64::from(frames)
}

fn assert_sane(label: &str, rate: f64) {
    // 48 kHz / ~60 Hz ≈ 800 stereo frames per video frame
    assert!((700.0..=900.0).contains(&rate), "{label}: {rate} stereo frames per frame");
}

fn check(system: &str, rom: Vec<u8>) {
    let mut m = Machine::new(system, rom.clone(), None).expect("boot");
    assert_sane(&format!("{system} boot"), audio_rate(&mut m, 120));

    let snap = m.snapshot().expect("snapshot");
    let hash = m.state_hash().expect("hash");

    // snapshot -> fresh machine
    let mut fresh = Machine::new(system, rom, None).expect("boot");
    fresh.restore(&snap).expect("restore");
    assert_eq!(fresh.state_hash().expect("hash"), hash, "{system}: restored hash");
    assert_sane(&format!("{system} restored-fresh"), audio_rate(&mut fresh, 120));

    // snapshot -> same machine (rewind)
    audio_rate(&mut m, 30);
    m.restore(&snap).expect("restore");
    assert_eq!(m.state_hash().expect("hash"), hash, "{system}: rewound hash");
    assert_sane(&format!("{system} rewound"), audio_rate(&mut m, 120));

    // both continue identically after restore: audio state does not leak into the machine
    assert_eq!(m.state_hash().unwrap(), fresh.state_hash().unwrap(), "{system}: diverged");
}

#[test]
fn genesis_audio_is_a_client() {
    check("genesis", rom("JOTATO_GEN_ROM", "/tmp/jg-gen.md"));
}

#[test]
fn snes_audio_is_a_client() {
    check("snes", rom("JOTATO_SNES_ROM", "/tmp/jg-snes.sfc"));
}
