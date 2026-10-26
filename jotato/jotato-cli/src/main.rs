use jotato_core::replay::{self, Log};
use std::process::ExitCode;

const USAGE: &str = "usage:
  jotato record <genesis|snes> <rom> --frames N [--script lcg|idle] [--seed S] [--every K] -o out.jlog
  jotato replay <rom> <log>
  jotato info <log>";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(2)
        }
    }
}

fn read(path: &str) -> Result<Vec<u8>, String> {
    std::fs::read(path).map_err(|e| format!("{path}: {e}"))
}

fn load_log(path: &str) -> Result<Log, String> {
    Log::from_bytes(&read(path)?).map_err(|e| e.to_string())
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn run(args: &[String]) -> Result<ExitCode, String> {
    match args.first().map(String::as_str) {
        Some("record") => {
            let (mut pos, mut frames, mut script, mut seed, mut every, mut out) =
                (Vec::new(), None, "lcg".to_string(), 1u32, 60u32, None);
            let mut it = args[1..].iter();
            while let Some(a) = it.next() {
                let mut val = || it.next().cloned().ok_or(format!("{a} needs a value"));
                match a.as_str() {
                    "--frames" => frames = Some(val()?.parse::<u32>().map_err(|e| e.to_string())?),
                    "--script" => script = val()?,
                    "--seed" => seed = val()?.parse().map_err(|e: std::num::ParseIntError| e.to_string())?,
                    "--every" => every = val()?.parse().map_err(|e: std::num::ParseIntError| e.to_string())?,
                    "-o" => out = Some(val()?),
                    _ if a.starts_with('-') => return Err(format!("unknown flag {a}\n{USAGE}")),
                    _ => pos.push(a.clone()),
                }
            }
            let [sys, rom] = pos.as_slice() else { return Err(USAGE.into()) };
            let frames = frames.ok_or("--frames required")?;
            let out = out.ok_or("-o required")?;
            let rom = read(rom)?;
            let inputs = replay::script(&script, frames, seed).map_err(|e| e.to_string())?;
            let log = replay::record(sys, &rom, &inputs, every).map_err(|e| e.to_string())?;
            let bytes = log.to_bytes();
            std::fs::write(&out, &bytes).map_err(|e| format!("{out}: {e}"))?;
            println!("recorded {frames} frames ({} bytes) -> {out}", bytes.len());
            println!("final chain {:016x}", log.final_chain);
            Ok(ExitCode::SUCCESS)
        }
        Some("replay") => {
            let [_, rom, log] = args else { return Err(USAGE.into()) };
            let rom = read(rom)?;
            let log = load_log(log)?;
            let r = replay::replay(&rom, &log).map_err(|e| e.to_string())?;
            println!("frames {} final chain {:016x}", r.frames, r.final_chain);
            match r.first_mismatch {
                None => {
                    println!("OK");
                    Ok(ExitCode::SUCCESS)
                }
                Some(k) => {
                    println!("DESYNC at frame {k}");
                    Ok(ExitCode::from(1))
                }
            }
        }
        Some("info") => {
            let [_, path] = args else { return Err(USAGE.into()) };
            let log = load_log(path)?;
            println!("system      {}", log.system.name());
            println!("rom sha256  {}", hex(&log.rom_sha256));
            println!("frames      {}", log.inputs.len());
            println!("checkpoint  every {} ({} stored)", log.checkpoint_every, log.checkpoints.len());
            println!("final chain {:016x}", log.final_chain);
            Ok(ExitCode::SUCCESS)
        }
        _ => Err(USAGE.into()),
    }
}
