//! jotato-core: one cartridge in a jgenesis core, stepped a frame at a time, with the
//! determinism contract couch-jotato builds on (snapshots, hardware-state hashes).
//!
//! The page owns pacing (requestAnimationFrame), drawing (canvas 2D putImageData), audio
//! (an AudioWorklet fed by postMessage) and saves (IndexedDB). This crate only steps the
//! core and hands back pixels, samples and battery RAM. Cartridges only: no Sega CD/32X,
//! and no SNES coprocessors that need firmware ROMs (DSP-n, ST01x), since padshell
//! ships no firmware.

pub mod replay;
pub mod fasthash; // jotato: per-frame digest
// jotato: peeks + senses maps (new files, no core changes beyond one SNES WRAM reader).
pub mod peek;
pub mod senses;

use bincode::{Decode, Encode};
use genesis_config::{
    GenesisButton, GenesisEmulatorConfig, Opn2BusyBehavior, PcmInterpolation, S32XColorTint,
    S32XPwmResampling, S32XVideoOut, S32XVoidColor, Sega32XEmulatorConfig, SegaCdEmulatorConfig,
};
use genesis_core::api::GenesisHardware;
use genesis_core::{GenesisEmulator, GenesisInputs};
use jgenesis_common::frontend::{
    AudioOutput, Color, EmulatorTrait, FrameSize, InputPoller, MappableInputs, Renderer,
    RenderFrameOptions, SaveWriter, TickEffect,
};
use jgenesis_common::input::Player;
use snes_config::SnesButton;
use snes_core::api::{CoprocessorRoms, SnesEmulator, SnesEmulatorConfig};
use snes_core::input::SnesInputs;
use std::collections::HashMap;
use std::convert::Infallible;
use std::num::{NonZeroU16, NonZeroU64};

mod taps; // jotato: bus taps (peek/watch), see taps.rs
pub use taps::TapEvent;

/// Errors from the machine layer (kept as plain strings so wasm/CLI frontends can wrap them).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error(pub String);

impl Error {
    pub fn new(msg: &str) -> Self {
        Self(msg.to_string())
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

pub const SAMPLE_RATE: f64 = 48000.0;
/// genesis-core keeps its SRAM extension private; it is "sav" at the pinned rev.
const GENESIS_SRAM_EXT: &str = "sav";
/// Bail out of a frame that never renders (e.g. a crashed game with the display off).
const MAX_TICKS_PER_FRAME: u32 = 20_000_000;

// Standard-mapping Gamepad API indices, the same bitmask the page builds.
const PAD_A: u32 = 0;
const PAD_B: u32 = 1;
const PAD_X: u32 = 2;
const PAD_Y: u32 = 3;
const PAD_LB: u32 = 4;
const PAD_RB: u32 = 5;
const PAD_LT: u32 = 6;
const PAD_RT: u32 = 7;
const PAD_BACK: u32 = 8;
const PAD_START: u32 = 9;
const PAD_UP: u32 = 12;
const PAD_DOWN: u32 = 13;
const PAD_LEFT: u32 = 14;
const PAD_RIGHT: u32 = 15;

fn held(mask: u32, bit: u32) -> bool {
    mask & (1 << bit) != 0
}

// --- frontend plumbing ---------------------------------------------------------------------

#[derive(Default)]
struct Frame {
    rgba: Vec<u8>,
    width: u32,
    height: u32,
}

impl Renderer for Frame {
    type Err = Infallible;

    fn render_frame(
        &mut self,
        frame_buffer: &[Color],
        frame_size: FrameSize,
        _target_fps: f64,
        _options: RenderFrameOptions,
    ) -> Result<(), Infallible> {
        let n = frame_size.len() as usize;
        self.width = frame_size.width;
        self.height = frame_size.height;
        self.rgba.clear();
        self.rgba.reserve(n * 4);
        for c in &frame_buffer[..n] {
            self.rgba.extend_from_slice(&[c.r, c.g, c.b, 255]);
        }
        Ok(())
    }
}

#[derive(Default)]
struct Audio(Vec<f32>);

impl AudioOutput for Audio {
    type Err = Infallible;

    fn push_sample(&mut self, l: f64, r: f64) -> Result<(), Infallible> {
        self.0.push(l as f32);
        self.0.push(r as f32);
        Ok(())
    }
}

/// In-memory saves: the page loads battery RAM in before boot and pulls changes out.
#[derive(Default)]
struct Saves {
    files: HashMap<String, Vec<u8>>,
    dirty: bool,
}

#[derive(Debug)]
struct SaveError(String);

impl std::fmt::Display for SaveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl SaveWriter for Saves {
    type Err = SaveError;

    fn load_bytes(&mut self, ext: &str) -> Result<Vec<u8>, SaveError> {
        self.files.get(ext).cloned().ok_or_else(|| SaveError(format!("no {ext}")))
    }

    fn persist_bytes(&mut self, ext: &str, bytes: &[u8]) -> Result<(), SaveError> {
        self.files.insert(ext.to_string(), bytes.to_vec());
        self.dirty = true;
        Ok(())
    }

    fn load_serialized<D: Decode<()>>(&mut self, ext: &str) -> Result<D, SaveError> {
        let bytes = self.load_bytes(ext)?;
        bincode::decode_from_slice(&bytes, bincode::config::standard())
            .map(|(d, _)| d)
            .map_err(|e| SaveError(e.to_string()))
    }

    fn persist_serialized<E: Encode>(&mut self, ext: &str, data: E) -> Result<(), SaveError> {
        let bytes = bincode::encode_to_vec(data, bincode::config::standard())
            .map_err(|e| SaveError(e.to_string()))?;
        self.persist_bytes(ext, &bytes)
    }
}

struct Poll<'a, I>(&'a I);

impl<I> InputPoller<I> for Poll<'_, I> {
    fn poll(&mut self) -> &I {
        self.0
    }
}

// --- systems -------------------------------------------------------------------------------

enum Core {
    Genesis(Box<GenesisEmulator>, GenesisInputs),
    Snes(Box<SnesEmulator>, SnesInputs),
}

fn genesis_config() -> GenesisEmulatorConfig {
    // jgenesis-web's defaults (frontend/jgenesis-web/src/config.rs at the pinned rev).
    let sega_cd = SegaCdEmulatorConfig {
        pcm_interpolation: PcmInterpolation::CubicHermite6Point,
        enable_ram_cartridge: true,
        load_disc_into_ram: true,
        disc_drive_speed: NonZeroU16::new(1).unwrap(),
        sub_cpu_divider: NonZeroU64::new(segacd_core::api::DEFAULT_SUB_CPU_DIVIDER).unwrap(),
        pcm_lpf_enabled: true,
        pcm_lpf_cutoff: segacd_core::DEFAULT_PCM_LPF_CUTOFF,
        apply_genesis_lpf_to_pcm: false,
        apply_genesis_lpf_to_cd_da: false,
        pcm_enabled: true,
        cd_audio_enabled: true,
        pcm_volume_adjustment_db: 0.0,
        cd_volume_adjustment_db: 0.0,
    };
    let sega_32x = Sega32XEmulatorConfig {
        sh2_clock_multiplier: NonZeroU64::new(genesis_config::NATIVE_SH2_MULTIPLIER).unwrap(),
        video_out: S32XVideoOut::default(),
        darken_genesis_colors: true,
        color_tint: S32XColorTint::default(),
        show_high_priority: true,
        show_low_priority: true,
        void_color: S32XVoidColor::default(),
        apply_genesis_lpf_to_pwm: true,
        pwm_resampling: S32XPwmResampling::CubicHermite,
        pwm_enabled: true,
        pwm_volume_adjustment_db: 0.0,
    };
    GenesisEmulatorConfig {
        sega_cd,
        sega_32x,
        forced_timing_mode: None,
        forced_region: None,
        allow_opposing_joypad_directions: false,
        mega_mouse_sensitivity: 1.0,
        auto_3_button_mode: true,
        aspect_ratio: Default::default(),
        force_square_pixels_in_h40: false,
        adjust_aspect_ratio_in_2x_resolution: true,
        anamorphic_widescreen: false,
        remove_sprite_limits: false,
        m68k_clock_divider: genesis_config::NATIVE_M68K_DIVIDER,
        non_linear_color_scale: true,
        deinterlace: true,
        render_vertical_border: false,
        render_horizontal_border: false,
        plane_a_enabled: true,
        plane_b_enabled: true,
        sprites_enabled: true,
        window_enabled: true,
        quantize_ym2612_output: true,
        emulate_ym2612_ladder_effect: true,
        opn2_busy_behavior: Opn2BusyBehavior::default(),
        genesis_lpf_enabled: true,
        genesis_lpf_cutoff: genesis_config::MODEL_1_VA2_LPF_CUTOFF,
        ym2612_2nd_lpf_enabled: false,
        ym2612_2nd_lpf_cutoff: genesis_config::MODEL_2_2ND_LPF_CUTOFF,
        ym2612_channels_enabled: [true; 6],
        ym2612_enabled: true,
        psg_enabled: true,
        ym2612_volume_adjustment_db: 0.0,
        psg_volume_adjustment_db: 0.0,
        cheat_codes: vec![],
    }
}

fn snes_config() -> SnesEmulatorConfig {
    SnesEmulatorConfig {
        forced_timing_mode: None,
        aspect_ratio: Default::default(),
        deinterlace: true,
        audio_interpolation: Default::default(),
        audio_60hz_hack: true,
        gsu_overclock_factor: NonZeroU64::new(1).unwrap(),
        allow_opposing_joypad_directions: false,
        mouse_sensitivity: 1.0,
    }
}

/// Xbox layout -> Genesis: A/B/X -> A/B/C (bottom row), Y/LB/RB -> X/Y/Z, Back -> Mode.
fn map_genesis(inputs: &mut GenesisInputs, player: Player, m: u32) {
    let map = [
        (GenesisButton::Up, PAD_UP),
        (GenesisButton::Down, PAD_DOWN),
        (GenesisButton::Left, PAD_LEFT),
        (GenesisButton::Right, PAD_RIGHT),
        (GenesisButton::A, PAD_X),
        (GenesisButton::B, PAD_A),
        (GenesisButton::C, PAD_B),
        (GenesisButton::X, PAD_LB),
        (GenesisButton::Y, PAD_Y),
        (GenesisButton::Z, PAD_RB),
        (GenesisButton::Start, PAD_START),
        (GenesisButton::Mode, PAD_BACK),
    ];
    for (b, bit) in map {
        inputs.set_field(b, player, held(m, bit));
    }
}

/// Positional mapping (SNES B = Xbox A, bottom face button), so muscle memory matches.
fn map_snes(inputs: &mut SnesInputs, player: Player, m: u32) {
    let map = [
        (SnesButton::Up, PAD_UP),
        (SnesButton::Down, PAD_DOWN),
        (SnesButton::Left, PAD_LEFT),
        (SnesButton::Right, PAD_RIGHT),
        (SnesButton::B, PAD_A),
        (SnesButton::A, PAD_B),
        (SnesButton::Y, PAD_X),
        (SnesButton::X, PAD_Y),
        (SnesButton::Start, PAD_START),
        (SnesButton::Select, PAD_BACK),
    ];
    for (b, bit) in map {
        inputs.set_field(b, player, held(m, bit));
    }
    inputs.set_field(SnesButton::L, player, held(m, PAD_LB) || held(m, PAD_LT));
    inputs.set_field(SnesButton::R, player, held(m, PAD_RB) || held(m, PAD_RT));
}

// --- JS API --------------------------------------------------------------------------------

pub struct Machine {
    core: Core,
    frame: Frame,
    audio: Audio,
    saves: Saves,
    save_ext: &'static str,
    taps: taps::Taps, // jotato: bus taps
}

impl Machine {
    /// system: "genesis" | "snes". sram: battery RAM from a previous session, if any.
    pub fn new(system: &str, rom: Vec<u8>, sram: Option<Vec<u8>>) -> Result<Machine, Error> {
            let mut saves = Saves::default();
        let (core, save_ext) = match system {
            "genesis" => {
                if let Some(s) = sram {
                    saves.files.insert(GENESIS_SRAM_EXT.to_string(), s);
                }
                let emu = GenesisEmulator::create(
                    GenesisHardware::Standalone,
                    Some(rom),
                    None,
                    None,
                    genesis_config(),
                    &mut saves,
                )
                .map_err(|e| Error::new(&format!("Genesis: {e}")))?;
                (Core::Genesis(Box::new(emu), GenesisInputs::default()), GENESIS_SRAM_EXT)
            }
            "snes" => {
                if let Some(s) = sram {
                    saves.files.insert("sav".to_string(), s);
                }
                let emu = SnesEmulator::create(rom, snes_config(), CoprocessorRoms::none(), &mut saves)
                    .map_err(|e| Error::new(&format!("SNES: {e}")))?;
                (Core::Snes(Box::new(emu), SnesInputs::default()), "sav")
            }
            other => return Err(Error::new(&format!("unsupported system {other}"))),
        };
        saves.dirty = false;
        let mut m = Machine { core, frame: Frame::default(), audio: Audio::default(), saves, save_ext, taps: Default::default() };
        m.update_audio_rate(SAMPLE_RATE as u64);
        Ok(m)
    }

    /// Run until the core renders one frame. p1/p2: standard-mapping button bitmasks.
    pub fn run_frame(&mut self, p1: u32, p2: u32) -> Result<(), Error> {
        let _tap_guard = self.taps.arm(); // jotato: bus taps
        let (frame, audio, saves) = (&mut self.frame, &mut self.audio, &mut self.saves);
        macro_rules! step {
            ($emu:expr, $inputs:expr, $map:ident) => {{
                $map($inputs, Player::One, p1);
                $map($inputs, Player::Two, p2);
                let mut poll = Poll(&*$inputs);
                for _ in 0..MAX_TICKS_PER_FRAME {
                    match $emu.tick(frame, audio, &mut poll, saves) {
                        Ok(TickEffect::FrameRendered) => return Ok(()),
                        Ok(TickEffect::None) => {}
                        Err(e) => return Err(Error::new(&e.to_string())),
                    }
                }
                Err(Error::new("no frame rendered"))
            }};
        }
        match &mut self.core {
            Core::Genesis(emu, inputs) => step!(emu, inputs, map_genesis),
            Core::Snes(emu, inputs) => step!(emu, inputs, map_snes),
        }
    }

    pub fn width(&self) -> u32 {
        self.frame.width
    }

    pub fn height(&self) -> u32 {
        self.frame.height
    }

    /// RGBA8 pixels of the last frame (width * height * 4).
    pub fn frame(&self) -> Vec<u8> {
        self.frame.rgba.clone()
    }

    /// Interleaved stereo f32 at SAMPLE_RATE produced since the last call.
    pub fn take_audio(&mut self) -> Vec<f32> {
        std::mem::take(&mut self.audio.0)
    }

    pub fn sample_rate(&self) -> f64 {
        SAMPLE_RATE
    }

    pub fn target_fps(&self) -> f64 {
        match &self.core {
            Core::Genesis(e, _) => e.target_fps(),
            Core::Snes(e, _) => e.target_fps(),
        }
    }

    /// Battery RAM if the game wrote it since the last call, else undefined.
    pub fn take_save(&mut self) -> Option<Vec<u8>> {
        if !self.saves.dirty {
            return None;
        }
        self.saves.dirty = false;
        self.saves.files.get(self.save_ext).cloned()
    }

    /// Full machine state (everything but the ROM), bincode-encoded. Restorable with `restore`.
    pub fn snapshot(&self) -> Result<Vec<u8>, Error> {
        let cfg = bincode::config::standard();
        match &self.core {
            Core::Genesis(e, _) => bincode::encode_to_vec(e.to_save_state(), cfg),
            Core::Snes(e, _) => bincode::encode_to_vec(e.to_save_state(), cfg),
        }
        .map_err(|e| Error::new(&e.to_string()))
    }

    pub fn restore(&mut self, bytes: &[u8]) -> Result<(), Error> {
        let cfg = bincode::config::standard();
        let err = |e: bincode::error::DecodeError| Error::new(&e.to_string());
        match &mut self.core {
            Core::Genesis(e, _) => e.load_state(bincode::decode_from_slice(bytes, cfg).map_err(err)?.0),
            Core::Snes(e, _) => e.load_state(bincode::decode_from_slice(bytes, cfg).map_err(err)?.0),
        }
        Ok(())
    }

    /// FNV-1a 64 of `snapshot()`, hex. Equal hashes = bit-identical machines.
    pub fn state_hash(&self) -> Result<String, Error> {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for b in self.snapshot()? {
            h = (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3);
        }
        Ok(format!("{h:016x}"))
    }

    /// FNV-1a 64 over emulated hardware only (Genesis: excludes the audio resampler).
    pub fn hardware_hash(&self) -> Result<String, Error> {
        let bytes = match &self.core {
            Core::Genesis(e, _) => e.encode_hardware_state().map_err(|e| Error::new(&e.to_string()))?,
            Core::Snes(_, _) => self.snapshot()?,
        };
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for b in bytes {
            h = (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3);
        }
        Ok(format!("{h:016x}"))
    }

    /// Cheap per-frame digest of the machine (hardware only; see `fasthash`). Streams the
    /// save-state encoding into a word hasher instead of building the ~1 MB snapshot.
    /// Different values from `hardware_hash`, which stays the golden-digest definition.
    pub fn frame_hash(&self) -> Result<u64, Error> {
        let cfg = bincode::config::standard();
        let mut h = fasthash::WordHasher::default();
        match &self.core {
            Core::Genesis(e, _) => bincode::encode_into_writer(e.to_save_state(), &mut h, cfg),
            Core::Snes(e, _) => bincode::encode_into_writer(e.to_save_state(), &mut h, cfg),
        }
        .map_err(|e| Error::new(&e.to_string()))?;
        Ok(h.finish())
    }

    pub fn reset(&mut self) {
        match &mut self.core {
            Core::Genesis(e, _) => e.soft_reset(),
            Core::Snes(e, _) => e.soft_reset(),
        }
    }

    fn update_audio_rate(&mut self, hz: u64) {
        match &mut self.core {
            Core::Genesis(e, _) => e.update_audio_output_frequency(hz),
            Core::Snes(e, _) => e.update_audio_output_frequency(hz),
        }
    }
}
