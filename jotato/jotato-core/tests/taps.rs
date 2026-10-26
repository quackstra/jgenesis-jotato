use jotato_core::Machine;
use std::process::Command;

fn rom(name: &str) -> Vec<u8> {
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/../test_roms.py");
    let out = Command::new("python3").arg(script).arg(name).output().expect("python3");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    out.stdout
}

fn boot(system: &str) -> (Machine, u32, u32) {
    let (name, counter, untouched) = match system {
        "genesis" => ("genesis-counter", 0xFF_0000, 0xFF_8000),
        _ => ("snes-counter", 0x7E_0000, 0x7E_1000),
    };
    (Machine::new(system, rom(name), None).unwrap(), counter, untouched)
}

fn peek_counts_up(system: &str) {
    let (mut m, counter, _) = boot(system);
    for _ in 0..10 {
        m.run_frame(0, 0).unwrap();
    }
    let a = m.peek_u8(counter).unwrap();
    for _ in 0..20 {
        m.run_frame(0, 0).unwrap();
    }
    let b = m.peek_u8(counter).unwrap();
    let d = b.wrapping_sub(a);
    assert!((15..=25).contains(&d), "{system}: counter {a} -> {b}");
    assert_eq!(m.peek(counter, 4).unwrap()[0], b);
    assert!(m.peek(counter - 1, 1).is_err(), "below work RAM must be unmapped");
    assert!(m.peek(0, 1).is_err());
}

fn watch_events(system: &str) {
    let (mut m, counter, untouched) = boot(system);
    m.watch(counter..counter + 1).unwrap();
    m.watch(untouched..untouched + 16).unwrap();
    for _ in 0..30 {
        m.run_frame(0, 0).unwrap();
    }
    let ev = m.take_tap_events();
    assert!(ev.len() >= 25, "{system}: only {} events", ev.len());
    assert!(ev.iter().all(|e| e.addr == counter), "{system}: stray event {ev:?}");
    for e in &ev {
        assert_eq!(e.new, e.old.wrapping_add(1), "{system}: {e:?}");
    }
    for w in ev.windows(2) {
        assert_eq!(w[1].old, w[0].new);
        assert!(w[1].frame >= w[0].frame);
    }
    assert_eq!(ev.last().unwrap().new, m.peek_u8(counter).unwrap());
    assert!(m.take_tap_events().is_empty(), "drained");
}

fn hashes(system: &str, watch: bool) -> Vec<String> {
    let (mut m, counter, _) = boot(system);
    if watch {
        m.watch(counter..counter + 0x100).unwrap();
    }
    (0..300)
        .map(|_| {
            m.run_frame(0, 0).unwrap();
            let _ = m.take_tap_events();
            m.hardware_hash().unwrap()
        })
        .collect()
}

#[test]
fn genesis_peek() {
    peek_counts_up("genesis");
}

#[test]
fn snes_peek() {
    peek_counts_up("snes");
}

#[test]
fn genesis_watch() {
    watch_events("genesis");
}

#[test]
fn snes_watch() {
    watch_events("snes");
}

#[test]
fn taps_do_not_change_hashes() {
    for system in ["genesis", "snes"] {
        assert_eq!(hashes(system, false), hashes(system, true), "{system}");
    }
}
