//! Input-driven code paths: self-written carts (jotato/test_carts.py) that read the pad.
//! Proves inputs reach machine state, that runs under input are reproducible, and that the
//! senses maps for those carts validate and read the right values.
use jotato_core::Machine;
use jotato_core::senses::{self, SenseValue, SensesMap};

const GEN: &[u8] = include_bytes!("carts/input_genesis.bin");
const SNES: &[u8] = include_bytes!("carts/input_snes.bin");
const GEN_SENSES: &str = include_str!("../../senses/jotato-input-genesis.json");
const SNES_SENSES: &str = include_str!("../../senses/jotato-input-snes.json");

const A: u32 = 1 << 0;
const LEFT: u32 = 1 << 14;
const RIGHT: u32 = 1 << 15;
const X: u32 = 1 << 2; // Genesis A

fn carts() -> [(&'static str, &'static [u8], &'static str, u32); 2] {
    // (system, rom, senses, mask for the "colour" button: Genesis A = pad X, SNES B = pad A)
    [("genesis", GEN, GEN_SENSES, X), ("snes", SNES, SNES_SENSES, A)]
}

fn int(map: &SensesMap, m: &mut Machine, name: &str) -> i64 {
    match map.get(name).unwrap().read(&m.debug_work_ram()).unwrap() {
        SenseValue::Int(v) => v,
        SenseValue::Bool(b) => b.into(),
    }
}

fn run(m: &mut Machine, n: u32, p1: u32) {
    for _ in 0..n {
        m.run_frame(p1, 0).unwrap();
        let _ = m.take_audio();
    }
}

fn centre_pixel(m: &Machine) -> [u8; 3] {
    let f = m.frame();
    let i = ((m.height() / 2 * m.width() + m.width() / 2) * 4) as usize;
    [f[i], f[i + 1], f[i + 2]]
}

#[test]
fn right_left_move_player_x() {
    for (sys, rom, js, colour) in carts() {
        let map = senses::parse(js).unwrap();
        let mut m = Machine::new(sys, rom.to_vec(), None).unwrap();
        run(&mut m, 30, 0);
        let x0 = int(&map, &mut m, "player_x");
        run(&mut m, 60, 0);
        assert_eq!(int(&map, &mut m, "player_x"), x0, "{sys}: idle must not move");
        run(&mut m, 60, RIGHT);
        let x1 = int(&map, &mut m, "player_x");
        assert!((58..=60).contains(&(x1 - x0)), "{sys}: right moved {}", x1 - x0);
        assert_eq!(int(&map, &mut m, "held_right"), 1, "{sys}");
        run(&mut m, 30, LEFT);
        let x2 = int(&map, &mut m, "player_x");
        assert!((28..=31).contains(&(x1 - x2)), "{sys}: left moved {}", x1 - x2);
        assert_eq!(int(&map, &mut m, "held_left"), 1, "{sys}");
        run(&mut m, 2, 0);
        let idle = centre_pixel(&m);
        assert!(idle[0] > 128 && idle[2] < 64, "{sys}: idle backdrop red, got {idle:?}");
        run(&mut m, 3, colour);
        let held = centre_pixel(&m);
        assert!(held[2] > 128 && held[0] < 64, "{sys}: held backdrop blue, got {held:?}");
        println!("{sys}: x0={x0} after-right={x1} after-left={x2} idle={idle:?} held={held:?}");
    }
}

fn lcg(seed: u32, frame: u32) -> u32 {
    let x = (frame ^ seed).wrapping_mul(1_103_515_245).wrapping_add(12_345);
    (x >> 8) & 0xF3FF
}

fn hashes(sys: &str, rom: &[u8], seed: u32, snap_at: Option<u32>) -> (Vec<String>, Option<Vec<u8>>) {
    let mut m = Machine::new(sys, rom.to_vec(), None).unwrap();
    let mut snap = None;
    let hs = (0..600)
        .map(|f| {
            if Some(f) == snap_at {
                snap = Some(m.snapshot().unwrap());
            }
            m.run_frame(lcg(seed, f), lcg(seed ^ 0x5555, f)).unwrap();
            let _ = m.take_audio();
            m.hardware_hash().unwrap()
        })
        .collect();
    (hs, snap)
}

#[test]
fn determinism_under_input() {
    for (sys, rom, _, _) in carts() {
        let (a, snap) = hashes(sys, rom, 1, Some(300));
        let (b, _) = hashes(sys, rom, 1, None);
        assert_eq!(a, b, "{sys}: same inputs, different hashes");

        let mut m = Machine::new(sys, rom.to_vec(), None).unwrap();
        m.restore(&snap.unwrap()).unwrap();
        for f in 300..600 {
            m.run_frame(lcg(1, f), lcg(1 ^ 0x5555, f)).unwrap();
            let _ = m.take_audio();
            assert_eq!(m.hardware_hash().unwrap(), a[f as usize], "{sys}: restore diverged at {f}");
        }

        let (c, _) = hashes(sys, rom, 2, None);
        let differ = a.iter().zip(&c).filter(|(x, y)| x != y).count();
        assert!(differ > 500, "{sys}: inputs don't reach state ({differ}/600 frames differ)");
        println!("{sys}: 600 frames reproducible, restore@300 ok, other script differs on {differ}/600");
    }
}

#[test]
fn senses_files_validate() {
    for (sys, _, js, _) in carts() {
        let map = senses::parse(js).unwrap();
        assert_eq!(map.system, sys);
        assert!(map.get("player_x").is_some() && map.get("buttons").is_some());
    }
    for bad in [
        r#"{"cart":"c","system":"nes","senses":[]}"#,
        r#"{"cart":"c","system":"snes","senses":[{"name":"x","addr":"0x10","type":"u32"}]}"#,
        r#"{"cart":"c","system":"snes","senses":[{"name":"x","addr":"0x10","type":"bool_bit"}]}"#,
        r#"{"cart":"c","system":"snes","senses":[{"name":"x","addr":"0x10","type":"u8","bit":1}]}"#,
        r#"{"cart":"c","system":"snes","senses":[{"name":"x","addr":"0x10","type":"u8"},{"name":"x","addr":"0x11","type":"u8"}]}"#,
        r#"{"cart":"c","system":"snes","senses":[{"name":"Bad","addr":"0x10","type":"u8"}]}"#,
        r#"{"cart":"c","system":"snes","senses":[{"name":"x","addr":"zz","type":"u8"}]}"#,
        r#"{"cart":"c","system":"snes","extra":1,"senses":[]}"#,
    ] {
        assert!(senses::parse(bad).is_err(), "should reject {bad}");
    }
}

/// Senses read live through `Machine` (bus-taps peek) must equal reads from a frozen copy,
/// and the SNES auto-joypad lag is exactly one frame (hardware behaviour, pinned).
#[test]
fn senses_live_peek_and_exact_joypad_lag() {
    use jotato_core::peek::Peek;
    for (sys, rom, senses) in [
        ("genesis", &include_bytes!("carts/input_genesis.bin")[..], include_str!("../../senses/jotato-input-genesis.json")),
        ("snes", &include_bytes!("carts/input_snes.bin")[..], include_str!("../../senses/jotato-input-snes.json")),
    ] {
        let map = jotato_core::senses::parse(senses).unwrap();
        let mut m = jotato_core::Machine::new(sys, rom.to_vec(), None).unwrap();
        for _ in 0..10 {
            m.run_frame(0, 0).unwrap();
        }
        let right = 1 << 15;
        let left = 1 << 14;
        let x = |m: &mut jotato_core::Machine| match map.get("player_x").unwrap().read(&*m as &dyn Peek).unwrap() {
            jotato_core::senses::SenseValue::Int(v) => v,
            other => panic!("{other:?}"),
        };
        let x0 = x(&mut m);
        for _ in 0..60 {
            m.run_frame(right, 0).unwrap();
        }
        let after_right = x(&mut m) - x0;
        for _ in 0..30 {
            m.run_frame(left, 0).unwrap();
        }
        let after_left = x(&mut m) - x0;
        let live = map.read_all(&m).unwrap();
        let frozen = map.read_all(&m.debug_work_ram()).unwrap();
        assert_eq!(live, frozen, "{sys}: live peek vs frozen copy");
        let lag = if sys == "snes" { 1 } else { 0 };
        assert_eq!(after_right, 60 - lag, "{sys}: right");
        // the first Left frame still applies the latched Right on SNES: net 60 - 30 + lag
        assert_eq!(after_left, 30 + lag, "{sys}: after left");
    }
}
