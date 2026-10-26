//! jotato: read-only memory peeks for senses maps. `Machine` implements `Peek` directly
//! (via the bus-taps work-RAM reader), so `SensesMap::read_all(&machine)` works live;
//! `WorkRam` is a frozen copy for when you want to read many values from one instant.

use crate::{Core, Error, Machine};

/// Read `len` bytes starting at a system bus address.
pub trait Peek {
    fn peek(&self, addr: u32, len: usize) -> Result<Vec<u8>, Error>;
}

/// A copy of a machine's work RAM, addressed by the CPU bus address of its first byte
/// (Genesis $FF0000, SNES $7E0000).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkRam {
    pub base: u32,
    pub bytes: Vec<u8>,
}

impl Peek for WorkRam {
    fn peek(&self, addr: u32, len: usize) -> Result<Vec<u8>, Error> {
        let start = addr
            .checked_sub(self.base)
            .map(|o| o as usize)
            .filter(|o| o.checked_add(len).is_some_and(|end| end <= self.bytes.len()))
            .ok_or_else(|| Error(format!("peek ${addr:06X}+{len} outside work RAM")))?;
        Ok(self.bytes[start..start + len].to_vec())
    }
}

impl Peek for Machine {
    fn peek(&self, addr: u32, len: usize) -> Result<Vec<u8>, Error> {
        let len = u32::try_from(len).map_err(|_| Error::new("peek length too large"))?;
        Machine::peek(self, addr, len) // the bus-taps reader in taps.rs
    }
}

impl Machine {
    /// Copy of work RAM (Genesis 64 KiB at $FF0000, SNES 128 KiB at $7E0000).
    pub fn debug_work_ram(&mut self) -> WorkRam {
        match &mut self.core {
            Core::Genesis(e, _) => {
                let words = e.as_debug_view().to_debug_state().working_ram;
                WorkRam { base: 0xFF_0000, bytes: words.iter().flat_map(|w| w.to_be_bytes()).collect() }
            }
            Core::Snes(e, _) => WorkRam {
                base: 0x7E_0000,
                bytes: (0..0x2_0000).map(|a| e.jotato_read_wram(a)).collect(),
            },
        }
    }
}
