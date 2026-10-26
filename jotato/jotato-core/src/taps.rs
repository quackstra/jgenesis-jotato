//! Bus taps: read-only observation of a game's work RAM for bot senses, events and
//! integrations. Never changes emulation: peeks read memory directly, and write watches
//! go through a thread-local side channel (`jgenesis_common::tap`) that is outside every
//! encoded struct, so snapshots and hashes are identical with taps on or off.

use crate::{Core, Error, Machine};
use jgenesis_common::tap::{self, ArmGuard, TapSink};
use std::ops::Range;
use std::sync::{Arc, Mutex};

pub use jgenesis_common::tap::TapEvent;

/// Default bound on buffered write events between `take_tap_events` calls.
pub const DEFAULT_TAP_CAPACITY: usize = 65_536;

#[derive(Debug)]
pub struct Taps {
    sink: Arc<Mutex<TapSink>>,
    frame: u64,
}

impl Default for Taps {
    fn default() -> Self {
        let sink = TapSink { capacity: DEFAULT_TAP_CAPACITY, ..TapSink::default() };
        Self { sink: Arc::new(Mutex::new(sink)), frame: 0 }
    }
}

impl Taps {
    /// Called at the start of every `run_frame`. Arms the sink only if anything is watched,
    /// so the no-watch fast path is one thread-local bool check per RAM write.
    pub(crate) fn arm(&mut self) -> Option<ArmGuard> {
        let frame = self.frame;
        self.frame += 1;
        let mut s = self.sink.lock().unwrap();
        if s.ranges.is_empty() {
            return None;
        }
        s.frame = frame;
        drop(s);
        Some(tap::arm(Arc::clone(&self.sink)))
    }
}

/// (base, len) of work RAM in the console's address space.
fn work_ram(core: &Core) -> (u32, u32) {
    match core {
        Core::Genesis(..) => (0xFF_0000, 0x1_0000),
        Core::Snes(..) => (0x7E_0000, 0x2_0000),
    }
}

impl Machine {
    fn ram_offset(&self, addr: u32, len: u32) -> Result<u32, Error> {
        let (base, size) = work_ram(&self.core);
        let end = u64::from(addr) + u64::from(len);
        if addr < base || end > u64::from(base) + u64::from(size) {
            return Err(Error::new(&format!(
                "unmapped tap range ${addr:06X}+{len} (work RAM is ${base:06X}..${:06X})",
                base + size
            )));
        }
        Ok(addr - base)
    }

    /// Read `len` bytes of work RAM at console address `addr`. Read-only, no side effects.
    pub fn peek(&self, addr: u32, len: u32) -> Result<Vec<u8>, Error> {
        let off = self.ram_offset(addr, len)?;
        Ok((off..off + len)
            .map(|o| match &self.core {
                Core::Genesis(e, _) => e.peek_work_ram(o),
                Core::Snes(e, _) => e.peek_work_ram(o),
            })
            .collect())
    }

    pub fn peek_u8(&self, addr: u32) -> Result<u8, Error> {
        Ok(self.peek(addr, 1)?[0])
    }

    pub fn peek_u16_be(&self, addr: u32) -> Result<u16, Error> {
        let b = self.peek(addr, 2)?;
        Ok(u16::from_be_bytes([b[0], b[1]]))
    }

    pub fn peek_u16_le(&self, addr: u32) -> Result<u16, Error> {
        let b = self.peek(addr, 2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    /// Watch writes to the console-address range `range` (half-open, inside work RAM).
    pub fn watch(&mut self, range: Range<u32>) -> Result<(), Error> {
        self.ram_offset(range.start, range.end.saturating_sub(range.start))?;
        self.taps.sink.lock().unwrap().ranges.push((range.start, range.end));
        Ok(())
    }

    pub fn clear_watches(&mut self) {
        self.taps.sink.lock().unwrap().ranges.clear();
    }

    /// Write events since the last call (bounded; see `tap_events_dropped`).
    pub fn take_tap_events(&mut self) -> Vec<TapEvent> {
        std::mem::take(&mut self.taps.sink.lock().unwrap().events)
    }

    /// Events discarded because the buffer was full.
    pub fn tap_events_dropped(&self) -> u64 {
        self.taps.sink.lock().unwrap().dropped
    }
}
