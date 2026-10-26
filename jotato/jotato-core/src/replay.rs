//! Bit-sim replay layer: replay = ROM digest + input log; a per-frame hash chain
//! over `Machine::hardware_hash()` detects desync. Format: `jotato/docs/replay-format.md`.

use crate::{Error, Machine};
use sha2::{Digest, Sha256};

pub const MAGIC: &[u8; 4] = b"JLOG";
pub const VERSION: u16 = 1;
/// Upper bound on frames/runs/checkpoints a reader will accept (~38 h at 60 fps).
const MAX_FRAMES: u32 = 1 << 23;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum System {
    Genesis = 1,
    Snes = 2,
}

impl System {
    pub fn parse(s: &str) -> Result<System, Error> {
        match s {
            "genesis" => Ok(System::Genesis),
            "snes" => Ok(System::Snes),
            other => Err(Error::new(&format!("unsupported system {other}"))),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            System::Genesis => "genesis",
            System::Snes => "snes",
        }
    }

    fn from_id(id: u8) -> Result<System, Error> {
        match id {
            1 => Ok(System::Genesis),
            2 => Ok(System::Snes),
            _ => Err(Error::new(&format!("jlog: unknown system id {id}"))),
        }
    }
}

/// A stored chain value: `chain` is the chain after `frame` frames have run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Checkpoint {
    pub frame: u32,
    pub chain: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Log {
    pub system: System,
    pub rom_sha256: [u8; 32],
    /// One (p1, p2) per frame, expanded (RLE happens only on disk).
    pub inputs: Vec<(u32, u32)>,
    pub checkpoint_every: u32,
    pub checkpoints: Vec<Checkpoint>,
    pub final_chain: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplayReport {
    pub frames: u32,
    pub final_chain: u64,
    /// Frame count at the first checkpoint (or the final chain) that disagreed with the log.
    /// The desync happened somewhere in (previous checkpoint, this frame].
    pub first_mismatch: Option<u32>,
}

pub fn rom_sha256(rom: &[u8]) -> [u8; 32] {
    Sha256::digest(rom).into()
}

fn fnv1a64(seed: u64, bytes: &[u8]) -> u64 {
    let mut h = seed;
    for &b in bytes {
        h = (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;

/// chain_0 = FNV-1a64(rom sha256)
pub fn chain_seed(rom_sha256: &[u8; 32]) -> u64 {
    fnv1a64(FNV_OFFSET, rom_sha256)
}

/// chain_i = FNV-1a64(chain_{i-1} LE || hardware_hash_i LE)
pub fn chain_step(prev: u64, hw: u64) -> u64 {
    let mut buf = [0u8; 16];
    buf[..8].copy_from_slice(&prev.to_le_bytes());
    buf[8..].copy_from_slice(&hw.to_le_bytes());
    fnv1a64(FNV_OFFSET, &buf)
}

fn hw_hash(m: &Machine) -> Result<u64, Error> {
    let hex = m.hardware_hash()?;
    u64::from_str_radix(&hex, 16).map_err(|e| Error::new(&format!("hardware_hash parse: {e}")))
}

/// Run `inputs` on a fresh machine, returning the chain trace (final + checkpoints).
fn run_chain(
    system: System,
    rom: &[u8],
    digest: &[u8; 32],
    inputs: &[(u32, u32)],
    checkpoint_every: u32,
    mut on_checkpoint: impl FnMut(Checkpoint) -> bool,
) -> Result<u64, Error> {
    let mut m = Machine::new(system.name(), rom.to_vec(), None)?;
    let mut chain = chain_seed(digest);
    for (i, &(p1, p2)) in inputs.iter().enumerate() {
        m.run_frame(p1, p2)?;
        let _ = m.take_audio();
        chain = chain_step(chain, hw_hash(&m)?);
        let frame = (i + 1) as u32;
        if checkpoint_every > 0 && frame % checkpoint_every == 0 && !on_checkpoint(Checkpoint { frame, chain }) {
            break;
        }
    }
    Ok(chain)
}

/// Record a log by running `inputs` from power-on. `checkpoint_every` = 0 stores no checkpoints.
pub fn record(system: &str, rom: &[u8], inputs: &[(u32, u32)], checkpoint_every: u32) -> Result<Log, Error> {
    let system = System::parse(system)?;
    if inputs.len() > MAX_FRAMES as usize {
        return Err(Error::new("too many frames"));
    }
    let digest = rom_sha256(rom);
    let mut checkpoints = Vec::new();
    let final_chain = run_chain(system, rom, &digest, inputs, checkpoint_every, |c| {
        checkpoints.push(c);
        true
    })?;
    Ok(Log { system, rom_sha256: digest, inputs: inputs.to_vec(), checkpoint_every, checkpoints, final_chain })
}

/// Replay `log` against `rom`. Errors if the ROM digest doesn't match the log.
pub fn replay(rom: &[u8], log: &Log) -> Result<ReplayReport, Error> {
    let digest = rom_sha256(rom);
    if digest != log.rom_sha256 {
        return Err(Error::new("jlog: ROM sha256 does not match log"));
    }
    let mut first_mismatch = None;
    let mut idx = 0usize;
    let final_chain = run_chain(log.system, rom, &digest, &log.inputs, log.checkpoint_every, |c| {
        if first_mismatch.is_none() {
            match log.checkpoints.get(idx) {
                Some(exp) if *exp == c => {}
                _ => first_mismatch = Some(c.frame),
            }
        }
        idx += 1;
        true
    })?;
    if first_mismatch.is_none() && (idx != log.checkpoints.len() || final_chain != log.final_chain) {
        first_mismatch = Some(log.inputs.len() as u32);
    }
    Ok(ReplayReport { frames: log.inputs.len() as u32, final_chain, first_mismatch })
}

impl Log {
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&VERSION.to_le_bytes());
        out.push(self.system as u8);
        out.push(0); // flags, reserved
        out.extend_from_slice(&self.rom_sha256);
        out.extend_from_slice(&(self.inputs.len() as u32).to_le_bytes());
        out.extend_from_slice(&self.checkpoint_every.to_le_bytes());
        // RLE runs of identical (p1, p2)
        let mut runs: Vec<(u32, u32, u32)> = Vec::new();
        for &(p1, p2) in &self.inputs {
            match runs.last_mut() {
                Some((n, a, b)) if *a == p1 && *b == p2 => *n += 1,
                _ => runs.push((1, p1, p2)),
            }
        }
        out.extend_from_slice(&(runs.len() as u32).to_le_bytes());
        for (n, a, b) in runs {
            out.extend_from_slice(&n.to_le_bytes());
            out.extend_from_slice(&a.to_le_bytes());
            out.extend_from_slice(&b.to_le_bytes());
        }
        out.extend_from_slice(&(self.checkpoints.len() as u32).to_le_bytes());
        for c in &self.checkpoints {
            out.extend_from_slice(&c.frame.to_le_bytes());
            out.extend_from_slice(&c.chain.to_le_bytes());
        }
        out.extend_from_slice(&self.final_chain.to_le_bytes());
        out
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Log, Error> {
        let mut r = Reader { b: bytes, pos: 0 };
        if r.take(4)? != MAGIC {
            return Err(Error::new("jlog: bad magic"));
        }
        let version = r.u16()?;
        if version != VERSION {
            return Err(Error::new(&format!("jlog: unsupported version {version}")));
        }
        let system = System::from_id(r.u8()?)?;
        if r.u8()? != 0 {
            return Err(Error::new("jlog: unknown flags"));
        }
        let mut rom_sha256 = [0u8; 32];
        rom_sha256.copy_from_slice(r.take(32)?);
        let frames = r.u32()?;
        if frames > MAX_FRAMES {
            return Err(Error::new("jlog: frame count too large"));
        }
        let checkpoint_every = r.u32()?;
        let nruns = r.u32()?;
        if nruns > frames {
            return Err(Error::new("jlog: more runs than frames"));
        }
        let mut inputs = Vec::with_capacity(frames as usize);
        for _ in 0..nruns {
            let n = r.u32()?;
            let (p1, p2) = (r.u32()?, r.u32()?);
            if n == 0 || inputs.len() as u64 + u64::from(n) > u64::from(frames) {
                return Err(Error::new("jlog: bad run length"));
            }
            inputs.extend(std::iter::repeat_n((p1, p2), n as usize));
        }
        if inputs.len() != frames as usize {
            return Err(Error::new("jlog: runs do not sum to frame count"));
        }
        let ncp = r.u32()?;
        let expected_cp = if checkpoint_every == 0 { 0 } else { frames / checkpoint_every };
        if ncp != expected_cp {
            return Err(Error::new("jlog: checkpoint count inconsistent with interval"));
        }
        let mut checkpoints = Vec::with_capacity(ncp as usize);
        for _ in 0..ncp {
            checkpoints.push(Checkpoint { frame: r.u32()?, chain: r.u64()? });
        }
        let final_chain = r.u64()?;
        if r.pos != bytes.len() {
            return Err(Error::new("jlog: trailing bytes"));
        }
        Ok(Log { system, rom_sha256, inputs, checkpoint_every, checkpoints, final_chain })
    }
}

struct Reader<'a> {
    b: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], Error> {
        let end = self.pos.checked_add(n).filter(|&e| e <= self.b.len()).ok_or_else(|| Error::new("jlog: truncated"))?;
        let s = &self.b[self.pos..end];
        self.pos = end;
        Ok(s)
    }
    fn u8(&mut self) -> Result<u8, Error> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> Result<u16, Error> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().unwrap_or_default()))
    }
    fn u32(&mut self) -> Result<u32, Error> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap_or_default()))
    }
    fn u64(&mut self) -> Result<u64, Error> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().unwrap_or_default()))
    }
}

/// Deterministic input scripts for tests/CLI.
pub fn script(name: &str, frames: u32, seed: u32) -> Result<Vec<(u32, u32)>, Error> {
    match name {
        "idle" => Ok(vec![(0, 0); frames as usize]),
        "lcg" => {
            let mut s = seed;
            let mut next = move || {
                s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                s >> 16
            };
            // hold each random pad state for 4 frames so RLE has something to do
            let mut v = Vec::with_capacity(frames as usize);
            let mut cur = (0, 0);
            for i in 0..frames {
                if i % 4 == 0 {
                    cur = (next() & 0xfff, next() & 0xfff);
                }
                v.push(cur);
            }
            Ok(v)
        }
        other => Err(Error::new(&format!("unknown script {other} (lcg|idle)"))),
    }
}
