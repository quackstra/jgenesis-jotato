//! jotato: bus taps. Read-only side channel that records CPU writes to watched work-RAM
//! addresses. Lives in a thread-local, never in any encoded struct, so save states and
//! hashes are byte-identical with taps on or off. The cores only call `active()` (one
//! branch) on the write path; `record` runs only when a jotato Machine armed a sink.

use std::cell::{Cell, RefCell};
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TapEvent {
    pub frame: u64,
    /// Address in the console's own address space ($FF0000.. Genesis, $7E0000.. SNES).
    pub addr: u32,
    pub old: u8,
    pub new: u8,
}

#[derive(Debug, Default)]
pub struct TapSink {
    /// Half-open [lo, hi) ranges in console address space.
    pub ranges: Vec<(u32, u32)>,
    pub events: Vec<TapEvent>,
    pub capacity: usize,
    pub dropped: u64,
    pub frame: u64,
}

impl TapSink {
    fn push(&mut self, addr: u32, old: u8, new: u8) {
        if !self.ranges.iter().any(|&(lo, hi)| addr >= lo && addr < hi) {
            return;
        }
        if self.events.len() >= self.capacity {
            self.dropped += 1;
            return;
        }
        self.events.push(TapEvent { frame: self.frame, addr, old, new });
    }
}

thread_local! {
    static ACTIVE: Cell<bool> = const { Cell::new(false) };
    static SINK: RefCell<Option<Arc<Mutex<TapSink>>>> = const { RefCell::new(None) };
}

#[inline]
#[must_use]
pub fn active() -> bool {
    ACTIVE.with(Cell::get)
}

#[cold]
pub fn record(addr: u32, old: u8, new: u8) {
    SINK.with(|s| {
        if let Some(sink) = s.borrow().as_ref() {
            sink.lock().unwrap().push(addr, old, new);
        }
    });
}

/// Arms `sink` on this thread until the returned guard drops.
#[must_use]
pub fn arm(sink: Arc<Mutex<TapSink>>) -> ArmGuard {
    SINK.with(|s| *s.borrow_mut() = Some(sink));
    ACTIVE.with(|a| a.set(true));
    ArmGuard(())
}

pub struct ArmGuard(());

impl Drop for ArmGuard {
    fn drop(&mut self) {
        ACTIVE.with(|a| a.set(false));
        SINK.with(|s| *s.borrow_mut() = None);
    }
}
