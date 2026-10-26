//! jotato-wasm: the browser face of jotato-core. Same JS API as couch-jotato's original
//! padshell-jg wrapper, plus snapshot/restore/state_hash/hardware_hash for rollback and
//! cross-platform determinism checks.

use wasm_bindgen::prelude::*;

fn js(e: jotato_core::Error) -> JsError {
    JsError::new(&e.0)
}

#[wasm_bindgen]
pub struct Machine(jotato_core::Machine);

#[wasm_bindgen]
impl Machine {
    /// `system` is "genesis" or "snes"; `sram` is battery RAM from a previous `take_save`.
    #[wasm_bindgen(constructor)]
    pub fn new(system: &str, rom: Vec<u8>, sram: Option<Vec<u8>>) -> Result<Machine, JsError> {
        #[cfg(target_arch = "wasm32")]
        console_error_panic_hook::set_once();
        jotato_core::Machine::new(system, rom, sram).map(Machine).map_err(js)
    }

    /// Step to the next rendered frame with both pads' Gamepad-API button bitmasks.
    pub fn run_frame(&mut self, p1: u32, p2: u32) -> Result<(), JsError> {
        self.0.run_frame(p1, p2).map_err(js)
    }

    pub fn width(&self) -> u32 {
        self.0.width()
    }

    pub fn height(&self) -> u32 {
        self.0.height()
    }

    /// RGBA8, width*height*4 bytes.
    pub fn frame(&self) -> Vec<u8> {
        self.0.frame()
    }

    pub fn take_audio(&mut self) -> Vec<f32> {
        self.0.take_audio()
    }

    pub fn sample_rate(&self) -> f64 {
        self.0.sample_rate()
    }

    pub fn target_fps(&self) -> f64 {
        self.0.target_fps()
    }

    pub fn take_save(&mut self) -> Option<Vec<u8>> {
        self.0.take_save()
    }

    pub fn reset(&mut self) {
        self.0.reset();
    }

    pub fn snapshot(&self) -> Result<Vec<u8>, JsError> {
        self.0.snapshot().map_err(js)
    }

    pub fn restore(&mut self, bytes: &[u8]) -> Result<(), JsError> {
        self.0.restore(bytes).map_err(js)
    }

    pub fn state_hash(&self) -> Result<String, JsError> {
        self.0.state_hash().map_err(js)
    }

    pub fn hardware_hash(&self) -> Result<String, JsError> {
        self.0.hardware_hash().map_err(js)
    }

    /// Cheap per-frame digest (16 hex chars); see jotato_core::fasthash.
    pub fn frame_hash(&self) -> Result<String, JsError> {
        self.0.frame_hash().map(|h| format!("{h:016x}")).map_err(js)
    }

    /// Bus-taps peek: `len` bytes of work RAM at console address `addr`.
    pub fn peek(&self, addr: u32, len: u32) -> Result<Vec<u8>, JsError> {
        self.0.peek(addr, len).map_err(js)
    }
}
