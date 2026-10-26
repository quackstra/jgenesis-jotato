//! jotato: host-side state that lives next to an emulated machine but is not part of it.
//!
//! The audio resamplers (float sinc + IIR filters) are owned by the emulator structs upstream,
//! which drags them into save states and therefore into state hashes, where native and wasm
//! builds differ in last-bit floats. Audio is write-only from the machine's point of view, so
//! wrapping the resampler in `HostOnly` makes it a client of the machine: it encodes to zero
//! bytes, decodes to "empty", and partial-clones to "empty". `load_state` implementations move
//! the live value from the running emulator into the incoming state with `HostOnly::take_from`.

use bincode::de::{BorrowDecoder, Decoder};
use bincode::enc::Encoder;
use bincode::error::{DecodeError, EncodeError};
use bincode::{BorrowDecode, Decode, Encode};
use std::ops::{Deref, DerefMut};

#[derive(Debug, Clone)]
pub struct HostOnly<T>(Option<T>);

impl<T> HostOnly<T> {
    pub fn new(value: T) -> Self {
        Self(Some(value))
    }

    /// jotato: called from `load_state` so the decoded (empty) state keeps the live host value.
    pub fn take_from(&mut self, live: &mut Self) {
        if let Some(value) = live.0.take() {
            self.0 = Some(value);
        }
    }
}

impl<T> Default for HostOnly<T> {
    fn default() -> Self {
        Self(None)
    }
}

impl<T> Deref for HostOnly<T> {
    type Target = T;

    fn deref(&self) -> &T {
        self.0.as_ref().expect("jotato: HostOnly value used before load_state handed it over")
    }
}

impl<T> DerefMut for HostOnly<T> {
    fn deref_mut(&mut self) -> &mut T {
        self.0.as_mut().expect("jotato: HostOnly value used before load_state handed it over")
    }
}

impl<T> Encode for HostOnly<T> {
    fn encode<E: Encoder>(&self, _encoder: &mut E) -> Result<(), EncodeError> {
        Ok(())
    }
}

impl<Ctx, T> Decode<Ctx> for HostOnly<T> {
    fn decode<D: Decoder<Context = Ctx>>(_decoder: &mut D) -> Result<Self, DecodeError> {
        Ok(Self(None))
    }
}

impl<'de, Ctx, T> BorrowDecode<'de, Ctx> for HostOnly<T> {
    fn borrow_decode<D: BorrowDecoder<'de, Context = Ctx>>(
        _decoder: &mut D,
    ) -> Result<Self, DecodeError> {
        Ok(Self(None))
    }
}
