//! Native cost of hardware_hash()/state_hash() per call.
//! cargo run --release -p jotato-wasm --example hashbench -- <genesis|snes> <rom> [frames]
use std::time::Instant;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (sys, rom) = (a[1].as_str(), std::fs::read(&a[2]).expect("rom"));
    let n: u32 = a.get(3).map_or(300, |s| s.parse().unwrap());
    let mut m = jotato_core::Machine::new(sys, rom, None).expect("boot");
    let (mut run, mut hw, mut st) = (0f64, 0f64, 0f64);
    for f in 0..n {
        let x = f.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        let t = Instant::now();
        m.run_frame(x & 0xF3FF, (x >> 7) & 0xF3FF).expect("frame");
        let _ = m.take_audio();
        run += t.elapsed().as_secs_f64();
        let t = Instant::now();
        let _ = m.hardware_hash().expect("hw");
        hw += t.elapsed().as_secs_f64();
        let t = Instant::now();
        let _ = m.state_hash().expect("st");
        st += t.elapsed().as_secs_f64();
    }
    let ms = |s: f64| s * 1000.0 / f64::from(n);
    println!(
        "{sys} native: run_frame {:.3} ms  hardware_hash {:.3} ms  state_hash {:.3} ms  snapshot {} bytes",
        ms(run), ms(hw), ms(st), m.snapshot().unwrap().len()
    );
}
