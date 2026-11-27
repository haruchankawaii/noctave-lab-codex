//! Noctave's native, deterministic polyphonic wavetable instrument.
//!
//! Tables are constructed outside rendering and shared immutably. The render
//! path owns 32 fixed voice slots, applies identified MIDI events at their
//! sample offsets, and neither allocates nor takes a lock. Harmonic mipmaps
//! crossfade conservatively below Nyquist, including while pitch is modulated.

use crate::plugins::PluginNoteEvent;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::f32::consts::{PI, TAU};
use std::io::Read;
use std::path::Path;
use std::sync::{Arc, OnceLock};

pub const SYNTH_POLYPHONY: usize = 32;
/// Bump when audible engine changes require native render caches to refresh.
pub const SYNTH_RENDER_VERSION: u32 = 1;
const TABLE_SIZE: usize = 2048;
const TABLE_STRIDE: usize = TABLE_SIZE + 1;
const TABLE_LEVELS: usize = 10;
const MAX_HARMONICS: usize = 512;
const CONTROL_INTERVAL: usize = 8;
const STEAL_FADE_SAMPLES: u32 = 64;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum NativeInstrument {
    Synth(SynthSettings),
    Drums(Box<crate::drums::DrumSettings>),
}

impl NativeInstrument {
    pub fn render_version(&self) -> u32 {
        match self {
            Self::Synth(_) => SYNTH_RENDER_VERSION,
            Self::Drums(_) => crate::drums::DRUM_RENDER_VERSION,
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        match self {
            Self::Synth(settings) => settings.validate(),
            Self::Drums(settings) => settings.validate(),
        }
    }

    pub fn name(&self) -> &'static str {
        match self {
            Self::Synth(_) => "Noctave Synth",
            Self::Drums(_) => "Noctave Drums",
        }
    }

    pub fn release_seconds(&self) -> f64 {
        match self {
            Self::Synth(settings) => f64::from(settings.normalized().amp.release_ms) / 1000.0,
            Self::Drums(settings) => settings.tail_seconds(),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum Waveform {
    Sine,
    Triangle,
    Saw,
    Square,
}

impl Waveform {
    pub const ALL: [Self; 4] = [Self::Sine, Self::Triangle, Self::Saw, Self::Square];

    pub fn name(self) -> &'static str {
        match self {
            Self::Sine => "Sine",
            Self::Triangle => "Triangle",
            Self::Saw => "Saw",
            Self::Square => "Square",
        }
    }

    fn index(self) -> usize {
        match self {
            Self::Sine => 0,
            Self::Triangle => 1,
            Self::Saw => 2,
            Self::Square => 3,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct OscillatorSettings {
    pub waveform: Waveform,
    /// Blend toward the next wave in Sine → Triangle → Saw → Square → Sine.
    pub morph: f32,
    pub level: f32,
    pub semitones: i8,
    pub detune_cents: f32,
}

impl Default for OscillatorSettings {
    fn default() -> Self {
        Self {
            waveform: Waveform::Saw,
            morph: 0.0,
            level: 0.7,
            semitones: 0,
            detune_cents: 0.0,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct EnvelopeSettings {
    pub attack_ms: f32,
    pub decay_ms: f32,
    pub sustain: f32,
    pub release_ms: f32,
}

impl Default for EnvelopeSettings {
    fn default() -> Self {
        Self {
            attack_ms: 5.0,
            decay_ms: 180.0,
            sustain: 0.75,
            release_ms: 180.0,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum LfoShape {
    Sine,
    Triangle,
}

impl LfoShape {
    pub const ALL: [Self; 2] = [Self::Sine, Self::Triangle];

    pub fn name(self) -> &'static str {
        match self {
            Self::Sine => "Sine",
            Self::Triangle => "Triangle",
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct LfoSettings {
    pub rate_hz: f32,
    pub shape: LfoShape,
}

impl Default for LfoSettings {
    fn default() -> Self {
        Self {
            rate_hz: 1.4,
            shape: LfoShape::Sine,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum ModSource {
    Lfo,
    Envelope,
    Velocity,
    ModWheel,
}

impl ModSource {
    pub const ALL: [Self; 4] = [Self::Lfo, Self::Envelope, Self::Velocity, Self::ModWheel];

    pub fn name(self) -> &'static str {
        match self {
            Self::Lfo => "LFO",
            Self::Envelope => "Mod envelope",
            Self::Velocity => "Velocity",
            Self::ModWheel => "Mod wheel",
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum ModDestination {
    Off,
    Pitch,
    FilterCutoff,
    OscMorph,
    Amplitude,
    Pan,
}

impl ModDestination {
    pub const ALL: [Self; 6] = [
        Self::Off,
        Self::Pitch,
        Self::FilterCutoff,
        Self::OscMorph,
        Self::Amplitude,
        Self::Pan,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Pitch => "Pitch",
            Self::FilterCutoff => "Filter cutoff",
            Self::OscMorph => "Oscillator morph",
            Self::Amplitude => "Amplitude",
            Self::Pan => "Pan",
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct ModulationRoute {
    pub source: ModSource,
    pub destination: ModDestination,
    /// Bipolar depth. Full depth = 12 semitones, 4 cutoff octaves, one
    /// complete wave morph, 80% amplitude, or full left/right pan.
    pub amount: f32,
}

impl Default for ModulationRoute {
    fn default() -> Self {
        Self {
            source: ModSource::Lfo,
            destination: ModDestination::Off,
            amount: 0.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SynthSettings {
    /// UI identity only. Every audible parameter is serialized below; loading
    /// a preset never replaces saved parameter values during project loading.
    pub preset: Option<SynthPreset>,
    pub osc1: OscillatorSettings,
    pub osc2: OscillatorSettings,
    pub sub_level: f32,
    pub noise_level: f32,
    pub cutoff_hz: f32,
    /// Normalized resonance, mapping smoothly to Q = 0.5 .. 8.0.
    pub resonance: f32,
    /// 0 = fixed cutoff, 1 = an octave of cutoff per octave above MIDI 60.
    pub key_tracking: f32,
    /// Signed filter-envelope depth in octaves.
    pub filter_env_amount: f32,
    pub amp: EnvelopeSettings,
    pub modulation: EnvelopeSettings,
    pub lfo: LfoSettings,
    pub routes: [ModulationRoute; 4],
    pub velocity_sensitivity: f32,
    /// Alternating voice placement; 0 is mono, 1 is a spacious stereo spread.
    pub stereo_width: f32,
    pub output_db: f32,
}

impl Default for SynthSettings {
    fn default() -> Self {
        Self {
            preset: Some(SynthPreset::Init),
            osc1: OscillatorSettings::default(),
            osc2: OscillatorSettings {
                waveform: Waveform::Triangle,
                level: 0.2,
                detune_cents: 4.0,
                ..OscillatorSettings::default()
            },
            sub_level: 0.0,
            noise_level: 0.0,
            cutoff_hz: 8500.0,
            resonance: 0.12,
            key_tracking: 0.2,
            filter_env_amount: 0.0,
            amp: EnvelopeSettings::default(),
            modulation: EnvelopeSettings {
                attack_ms: 5.0,
                decay_ms: 320.0,
                sustain: 0.0,
                release_ms: 180.0,
            },
            lfo: LfoSettings::default(),
            routes: [ModulationRoute::default(); 4],
            velocity_sensitivity: 0.7,
            stereo_width: 0.15,
            output_db: -12.0,
        }
    }
}

impl SynthSettings {
    pub fn validate(&self) -> Result<(), String> {
        let range = |value: f32, min: f32, max: f32, label: &str| {
            if value.is_finite() && (min..=max).contains(&value) {
                Ok(())
            } else {
                Err(format!(
                    "Synth {label} must be finite and between {min} and {max}"
                ))
            }
        };
        for oscillator in [&self.osc1, &self.osc2] {
            range(oscillator.morph, 0.0, 1.0, "oscillator morph")?;
            range(oscillator.level, 0.0, 1.0, "oscillator level")?;
            range(oscillator.detune_cents, -100.0, 100.0, "detune")?;
            if !(-24..=24).contains(&oscillator.semitones) {
                return Err(
                    "Synth oscillator transpose must be between -24 and 24 semitones".into(),
                );
            }
        }
        range(self.sub_level, 0.0, 1.0, "sub level")?;
        range(self.noise_level, 0.0, 1.0, "noise level")?;
        range(self.cutoff_hz, 20.0, 20000.0, "cutoff")?;
        range(self.resonance, 0.0, 1.0, "resonance")?;
        range(self.key_tracking, 0.0, 1.0, "key tracking")?;
        range(self.filter_env_amount, -8.0, 8.0, "filter envelope depth")?;
        for envelope in [self.amp, self.modulation] {
            range(envelope.attack_ms, 0.0, 8000.0, "attack")?;
            range(envelope.decay_ms, 0.0, 8000.0, "decay")?;
            range(envelope.sustain, 0.0, 1.0, "sustain")?;
            range(envelope.release_ms, 0.0, 12000.0, "release")?;
        }
        range(self.lfo.rate_hz, 0.03, 20.0, "LFO rate")?;
        for route in self.routes {
            range(route.amount, -1.0, 1.0, "modulation depth")?;
        }
        range(self.velocity_sensitivity, 0.0, 1.0, "velocity sensitivity")?;
        range(self.stereo_width, 0.0, 1.0, "stereo width")?;
        range(self.output_db, -36.0, 6.0, "output gain")?;
        Ok(())
    }

    /// Defensive limits for callers constructing settings programmatically.
    /// Project validation still rejects invalid settings instead of repairing
    /// a corrupt project silently.
    pub fn normalized(&self) -> Self {
        let limit = |value: f32, min: f32, max: f32, fallback: f32| {
            if value.is_finite() {
                value.clamp(min, max)
            } else {
                fallback
            }
        };
        let oscillator = |value: OscillatorSettings| OscillatorSettings {
            waveform: value.waveform,
            morph: limit(value.morph, 0.0, 1.0, 0.0),
            level: limit(value.level, 0.0, 1.0, 0.0),
            semitones: value.semitones.clamp(-24, 24),
            detune_cents: limit(value.detune_cents, -100.0, 100.0, 0.0),
        };
        let envelope = |value: EnvelopeSettings| EnvelopeSettings {
            attack_ms: limit(value.attack_ms, 0.0, 8000.0, 5.0),
            decay_ms: limit(value.decay_ms, 0.0, 8000.0, 180.0),
            sustain: limit(value.sustain, 0.0, 1.0, 0.0),
            release_ms: limit(value.release_ms, 0.0, 12000.0, 180.0),
        };
        Self {
            preset: self.preset,
            osc1: oscillator(self.osc1),
            osc2: oscillator(self.osc2),
            sub_level: limit(self.sub_level, 0.0, 1.0, 0.0),
            noise_level: limit(self.noise_level, 0.0, 1.0, 0.0),
            cutoff_hz: limit(self.cutoff_hz, 20.0, 20000.0, 8500.0),
            resonance: limit(self.resonance, 0.0, 1.0, 0.12),
            key_tracking: limit(self.key_tracking, 0.0, 1.0, 0.2),
            filter_env_amount: limit(self.filter_env_amount, -8.0, 8.0, 0.0),
            amp: envelope(self.amp),
            modulation: envelope(self.modulation),
            lfo: LfoSettings {
                rate_hz: limit(self.lfo.rate_hz, 0.03, 20.0, 1.4),
                shape: self.lfo.shape,
            },
            routes: self.routes.map(|route| ModulationRoute {
                amount: limit(route.amount, -1.0, 1.0, 0.0),
                ..route
            }),
            velocity_sensitivity: limit(self.velocity_sensitivity, 0.0, 1.0, 0.7),
            stereo_width: limit(self.stereo_width, 0.0, 1.0, 0.0),
            output_db: limit(self.output_db, -36.0, 6.0, -12.0),
        }
    }

    /// Ignore the saved UI tag when matching: hand-edited settings always win.
    pub fn matching_preset(&self) -> Option<SynthPreset> {
        SynthPreset::ALL.into_iter().find(|preset| {
            let mut candidate = preset.settings();
            candidate.preset = self.preset;
            candidate == *self
        })
    }
}

/// Portable preset files contain complete settings, not a factory-preset
/// reference. Publishing is atomic so interrupted saves keep the prior file.
pub fn save_preset(settings: &SynthSettings, path: &Path) -> Result<(), String> {
    settings.validate()?;
    let bytes = serde_json::to_vec_pretty(settings).map_err(|error| error.to_string())?;
    crate::model::atomic_write(path, &bytes, false)
}

pub fn load_preset(path: &Path) -> Result<SynthSettings, String> {
    const MAX_BYTES: u64 = 64 * 1024;
    let file = std::fs::File::open(path)
        .map_err(|error| format!("Could not open synth preset: {error}"))?;
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("Could not read synth preset: {error}"))?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err("Synth preset exceeds the 64 KiB limit".into());
    }
    let settings: SynthSettings =
        serde_json::from_slice(&bytes).map_err(|error| format!("Invalid synth preset: {error}"))?;
    settings.validate()?;
    Ok(settings)
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum SynthPreset {
    Init,
    CleanBass,
    WarmKeys,
    ModernPluck,
    NeonLead,
    DreamPad,
    PostRockShimmer,
    DjentSub,
    GlassBell,
    ShoegazeCloud,
}

impl SynthPreset {
    pub const ALL: [Self; 10] = [
        Self::Init,
        Self::CleanBass,
        Self::WarmKeys,
        Self::ModernPluck,
        Self::NeonLead,
        Self::DreamPad,
        Self::PostRockShimmer,
        Self::DjentSub,
        Self::GlassBell,
        Self::ShoegazeCloud,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Init => "Init · Clear saw",
            Self::CleanBass => "Clean Bass · Round & focused",
            Self::WarmKeys => "Warm Keys · Neo soul / indie",
            Self::ModernPluck => "Modern Pluck · Electronic / pop",
            Self::NeonLead => "Neon Lead · Synthwave",
            Self::DreamPad => "Dream Pad · Ambient",
            Self::PostRockShimmer => "Octave Shimmer · Post rock",
            Self::DjentSub => "Djent Sub · Modern metal",
            Self::GlassBell => "Glass Bell · Minimal / cinematic",
            Self::ShoegazeCloud => "Cloud Pad · Shoegaze",
        }
    }

    pub fn settings(self) -> SynthSettings {
        let mut settings = SynthSettings {
            preset: Some(self),
            ..SynthSettings::default()
        };
        match self {
            Self::Init => {}
            Self::CleanBass => {
                settings.osc1.waveform = Waveform::Triangle;
                settings.osc1.level = 0.7;
                settings.osc2.waveform = Waveform::Sine;
                settings.osc2.level = 0.15;
                settings.osc2.detune_cents = 0.0;
                settings.sub_level = 0.25;
                settings.cutoff_hz = 1900.0;
                settings.filter_env_amount = 1.8;
                settings.amp = EnvelopeSettings {
                    attack_ms: 3.0,
                    decay_ms: 220.0,
                    sustain: 0.7,
                    release_ms: 95.0,
                };
                settings.modulation.decay_ms = 160.0;
                settings.stereo_width = 0.0;
                settings.output_db = -10.0;
            }
            Self::WarmKeys => {
                settings.osc1.waveform = Waveform::Triangle;
                settings.osc1.morph = 0.12;
                settings.osc2.waveform = Waveform::Sine;
                settings.osc2.semitones = 12;
                settings.osc2.level = 0.25;
                settings.cutoff_hz = 3200.0;
                settings.filter_env_amount = 0.6;
                settings.amp = EnvelopeSettings {
                    attack_ms: 8.0,
                    decay_ms: 600.0,
                    sustain: 0.35,
                    release_ms: 380.0,
                };
                settings.modulation.decay_ms = 500.0;
                settings.stereo_width = 0.35;
                settings.routes[0] = ModulationRoute {
                    source: ModSource::Velocity,
                    destination: ModDestination::FilterCutoff,
                    amount: 0.2,
                };
            }
            Self::ModernPluck => {
                settings.osc1.morph = 0.25;
                settings.osc2.waveform = Waveform::Square;
                settings.osc2.level = 0.2;
                settings.osc2.detune_cents = -7.0;
                settings.cutoff_hz = 520.0;
                settings.resonance = 0.24;
                settings.filter_env_amount = 4.5;
                settings.modulation.decay_ms = 230.0;
                settings.amp = EnvelopeSettings {
                    attack_ms: 1.0,
                    decay_ms: 330.0,
                    sustain: 0.06,
                    release_ms: 130.0,
                };
                settings.stereo_width = 0.25;
            }
            Self::NeonLead => {
                settings.osc1.morph = 0.3;
                settings.osc2.waveform = Waveform::Saw;
                settings.osc2.level = 0.5;
                settings.osc2.detune_cents = 9.0;
                settings.cutoff_hz = 5800.0;
                settings.resonance = 0.2;
                settings.filter_env_amount = 1.0;
                settings.amp = EnvelopeSettings {
                    attack_ms: 6.0,
                    decay_ms: 180.0,
                    sustain: 0.85,
                    release_ms: 200.0,
                };
                settings.lfo.rate_hz = 5.2;
                settings.routes[0] = ModulationRoute {
                    source: ModSource::Lfo,
                    destination: ModDestination::Pitch,
                    amount: 0.012,
                };
                settings.routes[1] = ModulationRoute {
                    source: ModSource::ModWheel,
                    destination: ModDestination::FilterCutoff,
                    amount: 0.4,
                };
                settings.stereo_width = 0.5;
                settings.output_db = -14.0;
            }
            Self::DreamPad => {
                settings.osc1.waveform = Waveform::Triangle;
                settings.osc1.morph = 0.3;
                settings.osc2.waveform = Waveform::Saw;
                settings.osc2.level = 0.3;
                settings.osc2.detune_cents = 12.0;
                settings.cutoff_hz = 2100.0;
                settings.filter_env_amount = 1.2;
                settings.amp = EnvelopeSettings {
                    attack_ms: 950.0,
                    decay_ms: 1300.0,
                    sustain: 0.75,
                    release_ms: 2200.0,
                };
                settings.modulation = EnvelopeSettings {
                    attack_ms: 1400.0,
                    decay_ms: 1900.0,
                    sustain: 0.5,
                    release_ms: 2500.0,
                };
                settings.lfo.rate_hz = 0.18;
                settings.routes[0] = ModulationRoute {
                    source: ModSource::Lfo,
                    destination: ModDestination::FilterCutoff,
                    amount: 0.2,
                };
                settings.routes[1] = ModulationRoute {
                    source: ModSource::Lfo,
                    destination: ModDestination::Pan,
                    amount: 0.2,
                };
                settings.stereo_width = 0.75;
                settings.output_db = -15.0;
            }
            Self::PostRockShimmer => {
                // Shimmer here is a playable octave layer, not a hidden reverb.
                settings.osc1.waveform = Waveform::Triangle;
                settings.osc1.morph = 0.08;
                settings.osc2.waveform = Waveform::Sine;
                settings.osc2.semitones = 12;
                settings.osc2.level = 0.5;
                settings.osc2.detune_cents = 6.0;
                settings.cutoff_hz = 6200.0;
                settings.amp = EnvelopeSettings {
                    attack_ms: 420.0,
                    decay_ms: 1100.0,
                    sustain: 0.72,
                    release_ms: 2900.0,
                };
                settings.modulation.attack_ms = 950.0;
                settings.modulation.sustain = 0.65;
                settings.lfo.rate_hz = 0.27;
                settings.routes[0] = ModulationRoute {
                    source: ModSource::Lfo,
                    destination: ModDestination::OscMorph,
                    amount: 0.06,
                };
                settings.routes[1] = ModulationRoute {
                    source: ModSource::Lfo,
                    destination: ModDestination::Amplitude,
                    amount: 0.12,
                };
                settings.stereo_width = 0.85;
            }
            Self::DjentSub => {
                settings.osc1.waveform = Waveform::Square;
                settings.osc1.morph = 0.45;
                settings.osc1.level = 0.6;
                settings.osc2.waveform = Waveform::Triangle;
                settings.osc2.detune_cents = 0.0;
                settings.osc2.level = 0.25;
                settings.sub_level = 0.5;
                settings.cutoff_hz = 650.0;
                settings.resonance = 0.08;
                settings.filter_env_amount = 3.2;
                settings.modulation.decay_ms = 70.0;
                settings.amp = EnvelopeSettings {
                    attack_ms: 1.0,
                    decay_ms: 140.0,
                    sustain: 0.52,
                    release_ms: 45.0,
                };
                settings.stereo_width = 0.0;
                settings.output_db = -12.0;
            }
            Self::GlassBell => {
                settings.osc1.waveform = Waveform::Sine;
                settings.osc2.waveform = Waveform::Sine;
                settings.osc2.semitones = 19;
                settings.osc2.level = 0.35;
                settings.osc2.detune_cents = 2.0;
                settings.cutoff_hz = 14000.0;
                settings.amp = EnvelopeSettings {
                    attack_ms: 2.0,
                    decay_ms: 1800.0,
                    sustain: 0.0,
                    release_ms: 650.0,
                };
                settings.stereo_width = 0.45;
                settings.routes[0] = ModulationRoute {
                    source: ModSource::Envelope,
                    destination: ModDestination::OscMorph,
                    amount: 0.2,
                };
            }
            Self::ShoegazeCloud => {
                settings.osc1.waveform = Waveform::Saw;
                settings.osc1.morph = 0.15;
                settings.osc1.detune_cents = -9.0;
                settings.osc2.waveform = Waveform::Saw;
                settings.osc2.level = 0.55;
                settings.osc2.detune_cents = 9.0;
                settings.noise_level = 0.025;
                settings.cutoff_hz = 2600.0;
                settings.filter_env_amount = 0.8;
                settings.amp = EnvelopeSettings {
                    attack_ms: 650.0,
                    decay_ms: 1800.0,
                    sustain: 0.8,
                    release_ms: 3300.0,
                };
                settings.modulation.attack_ms = 850.0;
                settings.modulation.sustain = 0.4;
                settings.lfo.rate_hz = 0.12;
                settings.routes[0] = ModulationRoute {
                    source: ModSource::Lfo,
                    destination: ModDestination::FilterCutoff,
                    amount: 0.3,
                };
                settings.routes[1] = ModulationRoute {
                    source: ModSource::Lfo,
                    destination: ModDestination::Pitch,
                    amount: 0.006,
                };
                settings.stereo_width = 0.9;
                settings.output_db = -16.0;
            }
        }
        settings
    }
}

struct WavetableBank {
    samples: Vec<f32>,
}

impl WavetableBank {
    fn new() -> Self {
        let mut samples = vec![0.0; Waveform::ALL.len() * TABLE_LEVELS * TABLE_STRIDE];
        for wave in Waveform::ALL {
            for level in 0..TABLE_LEVELS {
                let harmonics = MAX_HARMONICS >> level;
                let base = (wave.index() * TABLE_LEVELS + level) * TABLE_STRIDE;
                for harmonic in 1..=harmonics {
                    let coefficient = match wave {
                        Waveform::Sine => {
                            if harmonic == 1 {
                                1.0
                            } else {
                                0.0
                            }
                        }
                        Waveform::Triangle => {
                            if harmonic % 2 == 0 {
                                0.0
                            } else {
                                let sign = if harmonic % 4 == 1 { 1.0 } else { -1.0 };
                                sign * 8.0 / (PI * PI * (harmonic * harmonic) as f32)
                            }
                        }
                        // A descending saw has the same positive sine-phase
                        // fundamental as the other waves. Opposite polarity
                        // would cancel pitch during Triangle→Saw/Saw→Square
                        // morphs and weaken their mix with the sub oscillator.
                        Waveform::Saw => 2.0 / (PI * harmonic as f32),
                        Waveform::Square => {
                            if harmonic % 2 == 1 {
                                4.0 / (PI * harmonic as f32)
                            } else {
                                0.0
                            }
                        }
                    };
                    if coefficient == 0.0 {
                        continue;
                    }
                    for index in 0..TABLE_SIZE {
                        let phase = TAU * harmonic as f32 * index as f32 / TABLE_SIZE as f32;
                        samples[base + index] += coefficient * phase.sin();
                    }
                }
                samples[base + TABLE_SIZE] = samples[base];
            }
        }
        Self { samples }
    }

    fn table_sample(&self, wave: usize, level: usize, index: usize, fraction: f32) -> f32 {
        let base = (wave * TABLE_LEVELS + level) * TABLE_STRIDE + index;
        self.samples[base] + fraction * (self.samples[base + 1] - self.samples[base])
    }

    fn read(&self, phase: f64, oscillator: &Oscillator) -> f32 {
        let location = (phase * TABLE_SIZE as f64) as f32;
        let index = (location as usize).min(TABLE_SIZE - 1);
        let fraction = location - index as f32;
        let wave = oscillator.wave;
        let next = (wave + 1) % Waveform::ALL.len();
        let level = oscillator.mip;
        let upper = (level + 1).min(TABLE_LEVELS - 1);
        let read_wave = |wave| {
            let first = self.table_sample(wave, level, index, fraction);
            let second = self.table_sample(wave, upper, index, fraction);
            first + (second - first) * oscillator.mip_blend
        };
        let value = read_wave(wave);
        if oscillator.morph == 0.0 {
            value
        } else {
            value + (read_wave(next) - value) * oscillator.morph
        }
    }
}

fn shared_tables() -> Arc<WavetableBank> {
    static TABLES: OnceLock<Arc<WavetableBank>> = OnceLock::new();
    Arc::clone(TABLES.get_or_init(|| Arc::new(WavetableBank::new())))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    Idle,
    Attack,
    Decay,
    Sustain,
    Release,
}

#[derive(Clone, Copy)]
struct EnvelopeCoefficients {
    attack: u32,
    decay: u32,
    release: u32,
    decay_multiplier: f32,
    release_multiplier: f32,
    sustain: f32,
}

impl EnvelopeCoefficients {
    fn new(settings: EnvelopeSettings, rate: f32) -> Self {
        let samples = |milliseconds: f32| (milliseconds * 0.001 * rate).round().max(1.0) as u32;
        let decay = samples(settings.decay_ms);
        // Even a zero-release patch receives a one millisecond click guard.
        let release = samples(settings.release_ms.max(1.0));
        Self {
            attack: samples(settings.attack_ms.max(0.25)),
            decay,
            release,
            decay_multiplier: (-6.907_755 / decay as f32).exp(),
            release_multiplier: (-9.210_340_5 / release as f32).exp(),
            sustain: settings.sustain,
        }
    }
}

#[derive(Clone, Copy)]
struct Envelope {
    stage: Stage,
    value: f32,
    remaining: u32,
}

impl Default for Envelope {
    fn default() -> Self {
        Self {
            stage: Stage::Idle,
            value: 0.0,
            remaining: 0,
        }
    }
}

impl Envelope {
    fn start(&mut self, coefficients: EnvelopeCoefficients) {
        self.stage = Stage::Attack;
        self.value = 0.0;
        self.remaining = coefficients.attack;
    }

    fn release(&mut self, coefficients: EnvelopeCoefficients) {
        if self.stage != Stage::Idle && self.stage != Stage::Release {
            self.stage = Stage::Release;
            self.remaining = coefficients.release;
        }
    }

    fn next(&mut self, coefficients: EnvelopeCoefficients) -> f32 {
        match self.stage {
            Stage::Idle => 0.0,
            Stage::Attack => {
                self.value += (1.0 - self.value) / self.remaining.max(1) as f32;
                self.remaining = self.remaining.saturating_sub(1);
                if self.remaining == 0 {
                    self.value = 1.0;
                    self.stage = Stage::Decay;
                    self.remaining = coefficients.decay;
                }
                self.value
            }
            Stage::Decay => {
                self.value = coefficients.sustain
                    + (self.value - coefficients.sustain) * coefficients.decay_multiplier;
                self.remaining = self.remaining.saturating_sub(1);
                if self.remaining == 0 {
                    self.value = coefficients.sustain;
                    self.stage = Stage::Sustain;
                }
                self.value
            }
            Stage::Sustain => {
                self.value += (coefficients.sustain - self.value) * 0.005;
                self.value
            }
            Stage::Release => {
                self.value *= coefficients.release_multiplier;
                self.remaining = self.remaining.saturating_sub(1);
                if self.remaining == 0 {
                    self.value = 0.0;
                    self.stage = Stage::Idle;
                }
                self.value
            }
        }
    }
}

#[derive(Clone, Copy)]
struct Oscillator {
    phase: f64,
    increment: f64,
    target_increment: f64,
    wave: usize,
    morph: f32,
    mip: usize,
    mip_blend: f32,
}

impl Default for Oscillator {
    fn default() -> Self {
        Self {
            phase: 0.0,
            increment: 0.0,
            target_increment: 0.0,
            wave: 0,
            morph: 0.0,
            mip: 0,
            mip_blend: 0.0,
        }
    }
}

impl Oscillator {
    fn configure(&mut self, frequency: f32, rate: f32, settings: OscillatorSettings, morph: f32) {
        let increment = f64::from((frequency / rate).clamp(0.000_001, 0.45));
        self.target_increment = increment;
        if self.increment == 0.0 {
            self.increment = increment;
        }
        self.wave = settings.waveform.index();
        self.morph = (settings.morph + morph).clamp(0.0, 1.0);
        // The brighter table is safe throughout the entire crossfade octave.
        // Keeping both tables below 0.45 * rate avoids reflected harmonics.
        let highest_increment = self.increment.max(increment) as f32;
        let level = ((highest_increment * MAX_HARMONICS as f32 / 0.45).log2() + 1.0)
            .clamp(0.0, (TABLE_LEVELS - 1) as f32);
        self.mip = level.floor() as usize;
        self.mip_blend = level - self.mip as f32;
    }

    fn advance(&mut self) {
        self.increment += (self.target_increment - self.increment) * 0.025;
        self.phase += self.increment;
        self.phase -= self.phase.floor();
    }
}

#[derive(Clone, Copy)]
struct Filter {
    integrator1: f32,
    integrator2: f32,
    a1: f32,
    a2: f32,
    a3: f32,
    damping: f32,
}

impl Default for Filter {
    fn default() -> Self {
        Self {
            integrator1: 0.0,
            integrator2: 0.0,
            a1: 1.0,
            a2: 0.0,
            a3: 0.0,
            damping: 2.0,
        }
    }
}

impl Filter {
    fn configure(&mut self, cutoff: f32, resonance: f32, rate: f32) {
        let g = (PI * cutoff.clamp(10.0, rate * 0.42) / rate).tan();
        let q = 0.5 + 7.5 * resonance * resonance;
        self.damping = 1.0 / q;
        self.a1 = 1.0 / (1.0 + g * (g + self.damping));
        self.a2 = g * self.a1;
        self.a3 = g * self.a2;
    }

    fn next(&mut self, input: f32) -> f32 {
        let v3 = input - self.integrator2;
        let v1 = self.a1 * self.integrator1 + self.a2 * v3;
        let v2 = self.integrator2 + self.a2 * self.integrator1 + self.a3 * v3;
        self.integrator1 = (2.0 * v1 - self.integrator1).clamp(-64.0, 64.0);
        self.integrator2 = (2.0 * v2 - self.integrator2).clamp(-64.0, 64.0);
        // Flush tiny integrator values rather than carrying denormals through
        // a long quiet release. TPT coefficients remain stable at resonance.
        if self.integrator1.abs() < 1.0e-20 {
            self.integrator1 = 0.0;
        }
        if self.integrator2.abs() < 1.0e-20 {
            self.integrator2 = 0.0;
        }
        v2
    }
}

#[derive(Clone, Copy)]
struct Voice {
    active: bool,
    id: i32,
    note: u8,
    velocity: f32,
    key_down: bool,
    age: u64,
    osc1: Oscillator,
    osc2: Oscillator,
    sub_phase: f64,
    sub_increment: f64,
    noise: u32,
    amp: Envelope,
    modulation: Envelope,
    filter: Filter,
    pan_left: f32,
    pan_right: f32,
    amplitude_mod: f32,
    last: [f32; 2],
    steal_tail: [f32; 2],
    steal_remaining: u32,
}

impl Default for Voice {
    fn default() -> Self {
        Self {
            active: false,
            id: -1,
            note: 0,
            velocity: 0.0,
            key_down: false,
            age: 0,
            osc1: Oscillator::default(),
            osc2: Oscillator::default(),
            sub_phase: 0.0,
            sub_increment: 0.0,
            noise: 1,
            amp: Envelope::default(),
            modulation: Envelope::default(),
            filter: Filter::default(),
            pan_left: std::f32::consts::FRAC_1_SQRT_2,
            pan_right: std::f32::consts::FRAC_1_SQRT_2,
            amplitude_mod: 1.0,
            last: [0.0; 2],
            steal_tail: [0.0; 2],
            steal_remaining: 0,
        }
    }
}

impl Voice {
    fn release(&mut self, amp: EnvelopeCoefficients, modulation: EnvelopeCoefficients) {
        self.key_down = false;
        self.amp.release(amp);
        self.modulation.release(modulation);
    }

    fn configure(&mut self, settings: &SynthSettings, rate: f32, lfo: f32, wheel: f32, bend: f32) {
        let mut pitch = bend;
        let mut cutoff = settings.filter_env_amount * self.modulation.value
            + settings.key_tracking * (f32::from(self.note) - 60.0) / 12.0;
        let mut morph = 0.0;
        let mut amplitude = 1.0;
        let spread = ((self.age % 7) as f32 / 6.0 - 0.5) * settings.stereo_width;
        let mut pan = spread;
        for route in settings.routes {
            let source = match route.source {
                ModSource::Lfo => lfo,
                ModSource::Envelope => self.modulation.value,
                ModSource::Velocity => self.velocity,
                ModSource::ModWheel => wheel,
            } * route.amount;
            match route.destination {
                ModDestination::Off => {}
                ModDestination::Pitch => pitch += source * 12.0,
                ModDestination::FilterCutoff => cutoff += source * 4.0,
                ModDestination::OscMorph => morph += source,
                ModDestination::Amplitude => amplitude += source * 0.8,
                ModDestination::Pan => pan += source,
            }
        }
        let frequency =
            440.0 * ((f32::from(self.note) - 69.0 + pitch.clamp(-50.0, 50.0)) / 12.0).exp2();
        let tune = |osc: OscillatorSettings| {
            (f32::from(osc.semitones) / 12.0 + osc.detune_cents / 1200.0).exp2()
        };
        self.osc1
            .configure(frequency * tune(settings.osc1), rate, settings.osc1, morph);
        self.osc2
            .configure(frequency * tune(settings.osc2), rate, settings.osc2, morph);
        self.sub_increment = f64::from((frequency * 0.5 / rate).clamp(0.000_001, 0.45));
        self.filter.configure(
            settings.cutoff_hz * cutoff.clamp(-12.0, 12.0).exp2(),
            settings.resonance,
            rate,
        );
        let angle = (pan.clamp(-1.0, 1.0) + 1.0) * PI * 0.25;
        self.pan_left = angle.cos();
        self.pan_right = angle.sin();
        self.amplitude_mod = amplitude.clamp(0.0, 2.0);
    }

    fn next(
        &mut self,
        settings: &SynthSettings,
        tables: &WavetableBank,
        amp: EnvelopeCoefficients,
        modulation: EnvelopeCoefficients,
    ) -> [f32; 2] {
        let envelope = self.amp.next(amp);
        self.modulation.next(modulation);
        if self.amp.stage == Stage::Idle
            || (self.amp.stage == Stage::Sustain && self.amp.value < 1.0e-7)
        {
            self.active = false;
            self.last = [0.0; 2];
            return self.last;
        }
        let oscillator1 = tables.read(self.osc1.phase, &self.osc1) * settings.osc1.level;
        let oscillator2 = tables.read(self.osc2.phase, &self.osc2) * settings.osc2.level;
        self.osc1.advance();
        self.osc2.advance();
        let sub = (self.sub_phase as f32 * TAU).sin() * settings.sub_level;
        self.sub_phase += self.sub_increment;
        self.sub_phase -= self.sub_phase.floor();
        self.noise ^= self.noise << 13;
        self.noise ^= self.noise >> 17;
        self.noise ^= self.noise << 5;
        let noise =
            (self.noise as f64 * (2.0 / f64::from(u32::MAX)) - 1.0) as f32 * settings.noise_level;
        let value = self
            .filter
            .next((oscillator1 + oscillator2 + sub + noise) * 0.5);
        let velocity =
            (1.0 - settings.velocity_sensitivity) + settings.velocity_sensitivity * self.velocity;
        let gain = envelope * velocity * self.amplitude_mod;
        let tail = self.steal_remaining as f32 / STEAL_FADE_SAMPLES as f32;
        self.last = [
            value * gain * self.pan_left + self.steal_tail[0] * tail,
            value * gain * self.pan_right + self.steal_tail[1] * tail,
        ];
        self.steal_remaining = self.steal_remaining.saturating_sub(1);
        self.last
    }
}

/// Native instrument processor. Construct/update on the rendering worker;
/// `process` is allocation-free and has no synchronization or OS calls.
pub struct NativeSynth {
    settings: SynthSettings,
    rate: f32,
    tables: Arc<WavetableBank>,
    voices: [Voice; SYNTH_POLYPHONY],
    amp: EnvelopeCoefficients,
    modulation: EnvelopeCoefficients,
    age: u64,
    control_clock: usize,
    lfo_phase: f64,
    sustain: bool,
    wheel: f32,
    volume: f32,
    expression: f32,
    bend: f32,
    output_gain: f32,
    previous_input: [f32; 2],
    dc_state: [f32; 2],
    dc_coefficient: f32,
}

impl NativeSynth {
    pub fn new(settings: &SynthSettings, rate: u32) -> Self {
        let settings = settings.normalized();
        let rate = rate.clamp(8000, 384000) as f32;
        Self {
            amp: EnvelopeCoefficients::new(settings.amp, rate),
            modulation: EnvelopeCoefficients::new(settings.modulation, rate),
            output_gain: 10.0_f32.powf(settings.output_db / 20.0),
            settings,
            rate,
            tables: shared_tables(),
            voices: [Voice::default(); SYNTH_POLYPHONY],
            age: 0,
            control_clock: 0,
            lfo_phase: 0.0,
            sustain: false,
            wheel: 0.0,
            volume: 1.0,
            expression: 1.0,
            bend: 0.0,
            previous_input: [0.0; 2],
            dc_state: [0.0; 2],
            dc_coefficient: (-TAU * 5.0 / rate).exp(),
        }
    }

    /// Change timbre without resetting active voices, notes, or controller state.
    pub fn update(&mut self, settings: &SynthSettings) {
        self.settings = settings.normalized();
        self.amp = EnvelopeCoefficients::new(self.settings.amp, self.rate);
        self.modulation = EnvelopeCoefficients::new(self.settings.modulation, self.rate);
        self.output_gain = 10.0_f32.powf(self.settings.output_db / 20.0);
        self.control_clock = 0;
    }

    pub fn active_voice_count(&self) -> usize {
        self.voices.iter().filter(|voice| voice.active).count()
    }

    /// Output replaces the supplied buffers. Unsorted events are supported;
    /// equal-offset events retain caller order. Events outside the block are
    /// ignored, and invalid MIDI data never starts or releases a voice.
    pub fn process(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        events: &[(PluginNoteEvent, i32)],
    ) {
        self.process_with_controls(left, right, events, &[]);
    }

    pub(crate) fn process_with_controls(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        events: &[(PluginNoteEvent, i32)],
        controls: &[(usize, crate::midi_expression::MidiControl)],
    ) {
        use crate::midi_expression::MidiControl;
        left.fill(0.0);
        right.fill(0.0);
        let frames = left.len().min(right.len());
        let mut start = 0;
        let mut controls = controls.iter().copied().peekable();
        while start < frames {
            while let Some((_, control)) = controls.next_if(|(offset, _)| *offset == start) {
                match control {
                    MidiControl::PitchBend(value) => self.pitch_bend(value),
                    MidiControl::Modulation(value) => self.control_change(1, value),
                    MidiControl::Sustain(value) => self.control_change(64, value),
                }
            }
            for &(event, id) in events {
                if event.offset == start {
                    self.event(event, id);
                }
            }
            let end = events
                .iter()
                .filter_map(|(event, _)| {
                    (event.offset > start && event.offset < frames).then_some(event.offset)
                })
                .min()
                .unwrap_or(frames)
                .min(controls.peek().map_or(frames, |&(offset, _)| offset));
            self.render(&mut left[start..end], &mut right[start..end]);
            start = end;
        }
    }

    fn render(&mut self, left: &mut [f32], right: &mut [f32]) {
        let gain = self.output_gain * self.volume * self.expression;
        for (left, right) in left.iter_mut().zip(right) {
            let lfo = match self.settings.lfo.shape {
                LfoShape::Sine => (self.lfo_phase as f32 * TAU).sin(),
                LfoShape::Triangle => 1.0 - 4.0 * (self.lfo_phase as f32 - 0.5).abs(),
            };
            self.lfo_phase += f64::from(self.settings.lfo.rate_hz / self.rate);
            self.lfo_phase -= self.lfo_phase.floor();
            let mut sum = [0.0; 2];
            for voice in &mut self.voices {
                if !voice.active {
                    continue;
                }
                if self.control_clock == 0 {
                    voice.configure(&self.settings, self.rate, lfo, self.wheel, self.bend);
                }
                let sample = voice.next(&self.settings, &self.tables, self.amp, self.modulation);
                sum[0] += sample[0];
                sum[1] += sample[1];
            }
            self.control_clock = (self.control_clock + 1) % CONTROL_INTERVAL;
            for (channel, sample) in sum.into_iter().enumerate() {
                let dc = sample - self.previous_input[channel]
                    + self.dc_coefficient * self.dc_state[channel];
                self.previous_input[channel] = sample;
                self.dc_state[channel] = if dc.abs() < 1.0e-20 { 0.0 } else { dc };
                let value = (dc * gain).tanh();
                if channel == 0 {
                    *left = value;
                } else {
                    *right = value;
                }
            }
        }
    }

    fn event(&mut self, event: PluginNoteEvent, id: i32) {
        if event.note > 127 || !event.velocity.is_finite() || !(0.0..=1.0).contains(&event.velocity)
        {
            return;
        }
        if !event.on || event.velocity == 0.0 {
            let identified = self.voices.iter().position(|voice| {
                voice.active && voice.id == id && voice.note == event.note && voice.key_down
            });
            let anonymous = || {
                self.voices
                    .iter()
                    .enumerate()
                    .filter(|(_, voice)| {
                        voice.active && voice.id < 0 && voice.note == event.note && voice.key_down
                    })
                    .min_by_key(|(_, voice)| voice.age)
                    .map(|(index, _)| index)
            };
            if let Some(index) = if id >= 0 { identified } else { anonymous() } {
                self.voices[index].key_down = false;
                if !self.sustain {
                    self.voices[index].release(self.amp, self.modulation);
                }
            }
            return;
        }
        let same_id = (id >= 0)
            .then(|| {
                self.voices
                    .iter()
                    .position(|voice| voice.active && voice.id == id)
            })
            .flatten();
        let free = self.voices.iter().position(|voice| !voice.active);
        let index = same_id.or(free).unwrap_or_else(|| {
            self.voices
                .iter()
                .enumerate()
                .min_by(|(_, first), (_, second)| {
                    let first_released = first.amp.stage == Stage::Release;
                    let second_released = second.amp.stage == Stage::Release;
                    second_released.cmp(&first_released).then_with(|| {
                        if first_released && second_released {
                            first.amp.value.total_cmp(&second.amp.value)
                        } else {
                            first.age.cmp(&second.age)
                        }
                    })
                })
                .map(|(index, _)| index)
                .unwrap_or(0)
        });
        let old = self.voices[index];
        self.age = self.age.wrapping_add(1);
        let mut voice = Voice {
            active: true,
            id,
            note: event.note,
            velocity: event.velocity,
            key_down: true,
            age: self.age,
            noise: (self.age as u32).wrapping_mul(0x9e37_79b9) ^ (u32::from(event.note) + 1),
            steal_tail: if old.active { old.last } else { [0.0; 2] },
            steal_remaining: if old.active { STEAL_FADE_SAMPLES } else { 0 },
            ..Voice::default()
        };
        if voice.noise == 0 {
            voice.noise = 1;
        }
        voice.amp.start(self.amp);
        voice.modulation.start(self.modulation);
        let lfo = match self.settings.lfo.shape {
            LfoShape::Sine => (self.lfo_phase as f32 * TAU).sin(),
            LfoShape::Triangle => 1.0 - 4.0 * (self.lfo_phase as f32 - 0.5).abs(),
        };
        voice.configure(&self.settings, self.rate, lfo, self.wheel, self.bend);
        self.voices[index] = voice;
    }

    /// Reset all musical state so an offline render starts deterministically.
    pub fn panic(&mut self) {
        self.voices.fill(Voice::default());
        self.age = 0;
        self.control_clock = 0;
        self.lfo_phase = 0.0;
        self.sustain = false;
        self.wheel = 0.0;
        self.volume = 1.0;
        self.expression = 1.0;
        self.bend = 0.0;
        self.previous_input = [0.0; 2];
        self.dc_state = [0.0; 2];
    }

    /// Release just the selected source IDs, even if the pedal is held. This
    /// lets sequence edits/record-arm preserve independent live-input voices.
    pub fn release_voices(&mut self, ids: &HashSet<i32>) {
        for voice in &mut self.voices {
            if voice.active && ids.contains(&voice.id) {
                voice.release(self.amp, self.modulation);
            }
        }
    }

    pub fn control_change(&mut self, controller: u8, value: u8) {
        if controller > 127 || value > 127 {
            return;
        }
        match controller {
            1 => self.wheel = f32::from(value) / 127.0,
            7 => self.volume = f32::from(value) / 127.0,
            11 => self.expression = f32::from(value) / 127.0,
            64 => {
                self.sustain = value >= 64;
                if !self.sustain {
                    for voice in &mut self.voices {
                        if voice.active && !voice.key_down {
                            voice.release(self.amp, self.modulation);
                        }
                    }
                }
            }
            120 => self.panic(),
            121 => {
                self.wheel = 0.0;
                self.volume = 1.0;
                self.expression = 1.0;
                self.bend = 0.0;
                self.control_change(64, 0);
            }
            123 => {
                for voice in &mut self.voices {
                    voice.key_down = false;
                    if !self.sustain {
                        voice.release(self.amp, self.modulation);
                    }
                }
            }
            _ => {}
        }
        self.control_clock = 0;
    }

    /// MIDI's 14-bit bend range with a fixed ±2 semitone instrument range.
    pub fn pitch_bend(&mut self, value: u16) {
        let value = value.min(16383);
        self.bend = if value >= 8192 {
            f32::from(value - 8192) * (2.0 / 8191.0)
        } else {
            -(f32::from(8192 - value)) * (2.0 / 8192.0)
        };
        self.control_clock = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(note: u8, velocity: f32, on: bool, offset: usize, id: i32) -> (PluginNoteEvent, i32) {
        (
            PluginNoteEvent {
                note,
                velocity,
                on,
                offset,
            },
            id,
        )
    }

    fn render(
        synth: &mut NativeSynth,
        frames: usize,
        events: &[(PluginNoteEvent, i32)],
    ) -> (Vec<f32>, Vec<f32>) {
        let mut left = vec![0.0; frames];
        let mut right = vec![0.0; frames];
        synth.process(&mut left, &mut right, events);
        (left, right)
    }

    fn rms(samples: &[f32]) -> f64 {
        (samples
            .iter()
            .map(|sample| f64::from(*sample).powi(2))
            .sum::<f64>()
            / samples.len().max(1) as f64)
            .sqrt()
    }

    fn peak(samples: &[f32]) -> f32 {
        samples
            .iter()
            .map(|sample| sample.abs())
            .fold(0.0, f32::max)
    }

    fn plain_sine() -> SynthSettings {
        SynthSettings {
            osc1: OscillatorSettings {
                waveform: Waveform::Sine,
                level: 1.0,
                ..OscillatorSettings::default()
            },
            osc2: OscillatorSettings {
                level: 0.0,
                ..OscillatorSettings::default()
            },
            amp: EnvelopeSettings {
                attack_ms: 0.0,
                decay_ms: 0.0,
                sustain: 1.0,
                release_ms: 20.0,
            },
            cutoff_hz: 20000.0,
            key_tracking: 0.0,
            resonance: 0.0,
            stereo_width: 0.0,
            output_db: -18.0,
            ..SynthSettings::default()
        }
    }

    #[test]
    fn presets_validate_match_and_keep_parameter_values_authoritative() {
        for preset in SynthPreset::ALL {
            let settings = preset.settings();
            settings.validate().unwrap();
            assert_eq!(settings.matching_preset(), Some(preset));
            let encoded =
                serde_json::to_string(&NativeInstrument::Synth(settings.clone())).unwrap();
            let restored: NativeInstrument = serde_json::from_str(&encoded).unwrap();
            assert_eq!(restored, NativeInstrument::Synth(settings.clone()));
            assert_eq!(restored.name(), "Noctave Synth");
            assert_eq!(
                restored.release_seconds(),
                f64::from(settings.amp.release_ms) / 1000.0
            );
            let mut edited = settings;
            edited.cutoff_hz += 1.0;
            assert_eq!(edited.matching_preset(), None);
            let restored: SynthSettings =
                serde_json::from_str(&serde_json::to_string(&edited).unwrap()).unwrap();
            assert_eq!(restored.cutoff_hz, edited.cutoff_hz);
        }
    }

    #[test]
    fn portable_presets_roundtrip_validate_and_reject_oversized_files() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("custom.noctave-synth.json");
        let mut settings = SynthPreset::DreamPad.settings();
        settings.cutoff_hz = 4321.0;
        settings.preset = None;
        save_preset(&settings, &file).unwrap();
        assert_eq!(load_preset(&file).unwrap(), settings);
        let original = std::fs::read(&file).unwrap();
        settings.output_db = f32::NAN;
        assert!(save_preset(&settings, &file).is_err());
        assert_eq!(std::fs::read(&file).unwrap(), original);
        std::fs::write(&file, [b' '; 65537]).unwrap();
        assert!(load_preset(&file).unwrap_err().contains("64 KiB"));
        std::fs::write(&file, b"{}").unwrap();
        assert!(load_preset(&file).is_err());
        settings.output_db = 9.0;
        std::fs::write(&file, serde_json::to_vec(&settings).unwrap()).unwrap();
        assert!(load_preset(&file).is_err());
    }

    #[test]
    fn non_finite_and_out_of_range_settings_are_rejected_and_safely_normalized() {
        let invalid = SynthSettings {
            cutoff_hz: f32::NAN,
            output_db: f32::INFINITY,
            osc1: OscillatorSettings {
                semitones: i8::MAX,
                level: f32::NAN,
                detune_cents: -999.0,
                ..OscillatorSettings::default()
            },
            amp: EnvelopeSettings {
                sustain: f32::NAN,
                release_ms: f32::NEG_INFINITY,
                ..EnvelopeSettings::default()
            },
            routes: [ModulationRoute {
                amount: f32::INFINITY,
                ..ModulationRoute::default()
            }; 4],
            ..SynthSettings::default()
        };
        assert!(invalid.validate().is_err());
        invalid.normalized().validate().unwrap();
        let mut synth = NativeSynth::new(&invalid, 0);
        let (left, right) = render(&mut synth, 1024, &[note(69, 1.0, true, 0, 1)]);
        assert!(
            left.iter()
                .chain(&right)
                .all(|sample| sample.is_finite() && sample.abs() <= 1.0)
        );
    }

    #[test]
    fn event_offsets_and_unsorted_events_are_sample_accurate() {
        let settings = plain_sine();
        let mut synth = NativeSynth::new(&settings, 48000);
        let (left, _) = render(
            &mut synth,
            768,
            &[note(69, 0.0, false, 400, 8), note(69, 1.0, true, 128, 8)],
        );
        assert_eq!(peak(&left[..128]), 0.0);
        assert!(peak(&left[129..400]) > 0.02);
        let mut expected = NativeSynth::new(&settings, 48000);
        let (prefix, _) = render(&mut expected, 128, &[]);
        let (body, _) = render(&mut expected, 272, &[note(69, 1.0, true, 0, 8)]);
        let (release, _) = render(&mut expected, 368, &[note(69, 0.0, false, 0, 8)]);
        let complete: Vec<f32> = prefix.into_iter().chain(body).chain(release).collect();
        assert_eq!(left, complete);
        let mut ignored = NativeSynth::new(&settings, 48000);
        let (left, _) = render(&mut ignored, 32, &[note(69, 1.0, true, 32, 1)]);
        assert_eq!(peak(&left), 0.0);
        assert_eq!(ignored.active_voice_count(), 0);
    }

    #[test]
    fn rendering_does_not_depend_on_block_boundaries_at_multiple_rates() {
        for rate in [22050, 44100, 48000, 96000] {
            let settings = SynthPreset::ShoegazeCloud.settings();
            let mut whole = NativeSynth::new(&settings, rate);
            let all_events = [
                note(48, 0.81, true, 0, 1),
                note(55, 0.67, true, 359, 2),
                note(48, 0.0, false, 1700, 1),
            ];
            let expected = render(&mut whole, 4096, &all_events);
            for block in [1, 7, 31, 256, 513] {
                let mut synth = NativeSynth::new(&settings, rate);
                let mut left = Vec::new();
                let mut right = Vec::new();
                for offset in (0..4096).step_by(block) {
                    let size = block.min(4096 - offset);
                    let events: Vec<_> = all_events
                        .iter()
                        .filter(|(event, _)| event.offset >= offset && event.offset < offset + size)
                        .map(|(event, id)| {
                            (
                                PluginNoteEvent {
                                    offset: event.offset - offset,
                                    ..*event
                                },
                                *id,
                            )
                        })
                        .collect();
                    let result = render(&mut synth, size, &events);
                    left.extend(result.0);
                    right.extend(result.1);
                }
                assert_eq!((left, right), expected, "rate={rate}, block={block}");
            }
        }
    }

    #[test]
    fn matching_ids_preserve_overlapping_same_pitch_and_live_notes() {
        let settings = plain_sine();
        let mut synth = NativeSynth::new(&settings, 48000);
        render(
            &mut synth,
            512,
            &[
                note(60, 0.8, true, 0, 10),
                note(60, 0.6, true, 0, 1_000_060),
            ],
        );
        assert_eq!(synth.active_voice_count(), 2);
        synth.release_voices(&HashSet::from([10]));
        render(&mut synth, 1500, &[]);
        assert_eq!(synth.active_voice_count(), 1);
        assert_eq!(
            synth.voices.iter().find(|voice| voice.active).unwrap().id,
            1_000_060
        );
        render(&mut synth, 1500, &[note(60, 0.0, false, 0, 10)]);
        assert_eq!(synth.active_voice_count(), 1);
        let (left, _) = render(&mut synth, 512, &[]);
        assert!(rms(&left) > 0.01);
        render(&mut synth, 1500, &[note(60, 0.0, false, 0, 1_000_060)]);
        assert_eq!(synth.active_voice_count(), 0);
    }

    #[test]
    fn stale_releases_cannot_cut_a_reused_id_with_another_pitch() {
        let mut synth = NativeSynth::new(&plain_sine(), 48000);
        render(&mut synth, 256, &[note(60, 1.0, true, 0, 17)]);
        render(
            &mut synth,
            256,
            &[note(64, 1.0, true, 0, 17), note(60, 0.0, false, 50, 17)],
        );
        assert_eq!(synth.active_voice_count(), 1);
        let voice = synth.voices.iter().find(|voice| voice.active).unwrap();
        assert_eq!(voice.note, 64);
        assert!(voice.key_down);
    }

    #[test]
    fn anonymous_overlapping_notes_release_one_oldest_voice_at_a_time() {
        let mut synth = NativeSynth::new(&plain_sine(), 48000);
        render(
            &mut synth,
            256,
            &[note(64, 1.0, true, 0, -1), note(64, 1.0, true, 4, -1)],
        );
        render(&mut synth, 1500, &[note(64, 0.0, false, 0, -1)]);
        assert_eq!(synth.active_voice_count(), 1);
        assert_eq!(
            synth.voices.iter().find(|voice| voice.active).unwrap().age,
            2
        );
        render(&mut synth, 1500, &[note(64, 0.0, false, 0, -1)]);
        assert_eq!(synth.active_voice_count(), 0);
    }

    #[test]
    fn sustain_and_targeted_release_preserve_independent_sources() {
        let mut synth = NativeSynth::new(&plain_sine(), 48000);
        synth.control_change(64, 127);
        render(
            &mut synth,
            512,
            &[note(60, 1.0, true, 0, 1), note(67, 1.0, true, 0, 2)],
        );
        render(
            &mut synth,
            1500,
            &[note(60, 0.0, false, 0, 1), note(67, 0.0, false, 0, 2)],
        );
        assert_eq!(synth.active_voice_count(), 2);
        synth.release_voices(&HashSet::from([1]));
        render(&mut synth, 1500, &[]);
        assert_eq!(synth.active_voice_count(), 1);
        assert_eq!(
            synth.voices.iter().find(|voice| voice.active).unwrap().id,
            2
        );
        synth.control_change(64, 0);
        render(&mut synth, 1500, &[]);
        assert_eq!(synth.active_voice_count(), 0);
    }

    #[test]
    fn fixed_polyphony_steals_released_voice_before_held_voice() {
        let mut synth = NativeSynth::new(&plain_sine(), 48000);
        let events: Vec<_> = (0..SYNTH_POLYPHONY)
            .map(|index| note(48 + index as u8, 0.8, true, 0, index as i32))
            .collect();
        render(&mut synth, 256, &events);
        assert_eq!(synth.active_voice_count(), SYNTH_POLYPHONY);
        render(&mut synth, 1, &[note(58, 0.0, false, 0, 10)]);
        render(&mut synth, 32, &[note(96, 1.0, true, 0, 96)]);
        assert_eq!(synth.active_voice_count(), SYNTH_POLYPHONY);
        assert!(
            !synth
                .voices
                .iter()
                .any(|voice| voice.active && voice.id == 10)
        );
        assert!(
            synth
                .voices
                .iter()
                .any(|voice| voice.active && voice.id == 0)
        );
        assert!(
            synth
                .voices
                .iter()
                .any(|voice| voice.active && voice.id == 96)
        );
        render(&mut synth, 32, &[note(97, 1.0, true, 0, 97)]);
        assert!(
            !synth
                .voices
                .iter()
                .any(|voice| voice.active && voice.id == 0)
        );
        let (left, right) = render(&mut synth, 512, &[]);
        assert!(
            left.iter()
                .chain(&right)
                .all(|value| value.is_finite() && value.abs() <= 1.0)
        );
    }

    #[test]
    fn panic_is_silent_and_resets_noise_lfo_and_controller_state_deterministically() {
        let mut settings = SynthPreset::NeonLead.settings();
        settings.noise_level = 0.2;
        let mut synth = NativeSynth::new(&settings, 48000);
        let initial = render(&mut synth, 3000, &[note(69, 0.81, true, 0, 3)]);
        synth.control_change(1, 127);
        synth.control_change(7, 40);
        synth.control_change(11, 20);
        synth.control_change(64, 127);
        synth.pitch_bend(16383);
        render(&mut synth, 2000, &[]);
        synth.panic();
        assert_eq!(synth.active_voice_count(), 0);
        let silence = render(&mut synth, 16, &[]);
        assert_eq!(peak(&silence.0), 0.0);
        synth.panic();
        assert_eq!(
            render(&mut synth, 3000, &[note(69, 0.81, true, 0, 3)]),
            initial
        );
    }

    #[test]
    fn velocity_expression_and_pitch_bend_have_audible_correct_effects() {
        let settings = plain_sine();
        let mut soft = NativeSynth::new(&settings, 48000);
        let mut loud = NativeSynth::new(&settings, 48000);
        let soft = render(&mut soft, 6000, &[note(69, 0.2, true, 0, 1)]).0;
        let loud_audio = render(&mut loud, 6000, &[note(69, 1.0, true, 0, 1)]).0;
        assert!(rms(&loud_audio[500..]) > rms(&soft[500..]) * 2.0);
        loud.control_change(11, 0);
        assert_eq!(peak(&render(&mut loud, 512, &[]).0), 0.0);
        loud.control_change(121, 0);
        assert!(peak(&render(&mut loud, 512, &[]).0) > 0.01);
        loud.pitch_bend(16383);
        render(&mut loud, 1024, &[]);
        let voice = loud.voices.iter().find(|voice| voice.active).unwrap();
        let hz = voice.osc1.target_increment * 48000.0;
        assert!((hz - 440.0 * 2.0_f64.powf(2.0 / 12.0)).abs() < 0.002);
        loud.pitch_bend(0);
        render(&mut loud, 1024, &[]);
        let hz = loud
            .voices
            .iter()
            .find(|voice| voice.active)
            .unwrap()
            .osc1
            .target_increment
            * 48000.0;
        assert!((hz - 440.0 * 2.0_f64.powf(-2.0 / 12.0)).abs() < 0.002);
    }

    #[test]
    fn every_modulation_destination_changes_the_sound() {
        let mut base = plain_sine();
        base.cutoff_hz = 800.0;
        base.osc1.waveform = Waveform::Saw;
        let reference = render(
            &mut NativeSynth::new(&base, 48000),
            4096,
            &[note(60, 0.8, true, 0, 1)],
        );
        for destination in ModDestination::ALL
            .into_iter()
            .filter(|destination| *destination != ModDestination::Off)
        {
            let mut settings = base.clone();
            settings.routes[0] = ModulationRoute {
                source: ModSource::Velocity,
                destination,
                amount: 0.35,
            };
            let actual = render(
                &mut NativeSynth::new(&settings, 48000),
                4096,
                &[note(60, 0.8, true, 0, 1)],
            );
            assert_ne!(actual, reference, "{destination:?}");
            assert!(
                actual
                    .0
                    .iter()
                    .chain(&actual.1)
                    .all(|sample| sample.is_finite())
            );
        }
    }

    #[test]
    fn timbre_updates_keep_held_voice_and_do_not_retrigger_its_envelope() {
        let mut synth = NativeSynth::new(&plain_sine(), 48000);
        render(&mut synth, 1000, &[note(60, 1.0, true, 0, 123)]);
        let age = synth.voices.iter().find(|voice| voice.active).unwrap().age;
        synth.update(&SynthPreset::NeonLead.settings());
        let (left, right) = render(&mut synth, 2048, &[]);
        assert_eq!(synth.active_voice_count(), 1);
        let voice = synth.voices.iter().find(|voice| voice.active).unwrap();
        assert_eq!(voice.id, 123);
        assert_eq!(voice.age, age);
        assert!(voice.key_down);
        assert!(rms(&left) + rms(&right) > 0.01);
    }

    #[test]
    fn release_duration_and_percussive_sustain_zero_end_voices() {
        for rate in [22050, 44100, 48000, 96000] {
            let mut settings = plain_sine();
            settings.amp.release_ms = 37.0;
            let mut synth = NativeSynth::new(&settings, rate);
            render(&mut synth, 512, &[note(69, 1.0, true, 0, 1)]);
            let release_samples = (0.037 * rate as f64).round() as usize;
            render(
                &mut synth,
                release_samples - 1,
                &[note(69, 0.0, false, 0, 1)],
            );
            assert_eq!(synth.active_voice_count(), 1);
            render(&mut synth, 1, &[]);
            assert_eq!(synth.active_voice_count(), 0);
            let mut pluck = SynthPreset::GlassBell.settings();
            pluck.amp.decay_ms = 10.0;
            let mut synth = NativeSynth::new(&pluck, rate);
            render(
                &mut synth,
                (rate / 20) as usize,
                &[note(69, 1.0, true, 0, 1)],
            );
            assert_eq!(synth.active_voice_count(), 0);
        }
    }

    fn bin_amplitude(samples: &[f32], bin: usize) -> f64 {
        let mut real = 0.0;
        let mut imaginary = 0.0;
        for (index, sample) in samples.iter().enumerate() {
            let angle = std::f64::consts::TAU * bin as f64 * index as f64 / samples.len() as f64;
            real += f64::from(*sample) * angle.cos();
            imaginary -= f64::from(*sample) * angle.sin();
        }
        real.hypot(imaginary) * 2.0 / samples.len() as f64
    }

    #[test]
    fn bandlimited_mipmaps_reject_folded_harmonics_and_preserve_fundamental() {
        let bank = shared_tables();
        const FRAMES: usize = 8192;
        const BIN: usize = 777;
        for rate in [22050, 44100, 48000, 96000] {
            let frequency = rate as f32 * BIN as f32 / FRAMES as f32;
            for waveform in Waveform::ALL {
                let mut oscillator = Oscillator::default();
                oscillator.configure(
                    frequency,
                    rate as f32,
                    OscillatorSettings {
                        waveform,
                        ..OscillatorSettings::default()
                    },
                    0.0,
                );
                let samples: Vec<_> = (0..FRAMES)
                    .map(|_| {
                        let result = bank.read(oscillator.phase, &oscillator);
                        oscillator.advance();
                        result
                    })
                    .collect();
                let fundamental = bin_amplitude(&samples, BIN);
                assert!(fundamental > 0.6, "{waveform:?} @ {rate}: {fundamental}");
                for harmonic in 5..=32 {
                    let folded = (BIN * harmonic) % FRAMES;
                    let bin = folded.min(FRAMES - folded);
                    if bin == BIN || bin == BIN * 2 || bin == BIN * 3 || bin == BIN * 4 {
                        continue;
                    }
                    let alias = bin_amplitude(&samples, bin);
                    assert!(
                        alias / fundamental < 0.0003,
                        "{waveform:?} @ {rate}: harmonic {harmonic} folds to {bin}, {alias}"
                    );
                }
            }
        }
        // A plain discontinuous saw at the same pitch contains readily
        // measured aliases. This ensures the rejection check is discriminating.
        let naive: Vec<_> = (0..FRAMES)
            .map(|index| 2.0 * ((index * BIN) % FRAMES) as f32 / FRAMES as f32 - 1.0)
            .collect();
        let folded_fifth = FRAMES - BIN * 5;
        assert!(bin_amplitude(&naive, folded_fifth) > 0.08);
    }

    #[test]
    fn complete_wave_morph_cycle_preserves_fundamental_phase_and_continuity() {
        let bank = shared_tables();
        const FRAMES: usize = 8192;
        const BIN: usize = 73;
        let frequency = 48000.0 * BIN as f32 / FRAMES as f32;
        for waveform in Waveform::ALL {
            let mut previous_fundamental: Option<f64> = None;
            for step in 0..=16 {
                let mut oscillator = Oscillator::default();
                oscillator.configure(
                    frequency,
                    48000.0,
                    OscillatorSettings {
                        waveform,
                        morph: step as f32 / 16.0,
                        ..OscillatorSettings::default()
                    },
                    0.0,
                );
                let mut sine_projection = 0.0;
                let mut cosine_projection = 0.0;
                for index in 0..FRAMES {
                    let sample = f64::from(bank.read(oscillator.phase, &oscillator));
                    let angle = std::f64::consts::TAU * BIN as f64 * index as f64 / FRAMES as f64;
                    sine_projection += sample * angle.sin();
                    cosine_projection += sample * angle.cos();
                    oscillator.advance();
                }
                let fundamental = sine_projection * 2.0 / FRAMES as f64;
                let quadrature = cosine_projection * 2.0 / FRAMES as f64;
                // Signed projection catches phase inversion as well as a
                // disappearing fundamental; magnitude alone misses inversion.
                assert!(
                    fundamental > 0.6,
                    "{waveform:?}, morph={step}/16: {fundamental}"
                );
                assert!(
                    quadrature.abs() < 0.0001,
                    "{waveform:?}, morph={step}/16: {quadrature}"
                );
                if let Some(previous) = previous_fundamental {
                    assert!((fundamental - previous).abs() < 0.05);
                }
                previous_fundamental = Some(fundamental);
            }
            let next_waveform = Waveform::ALL[(waveform.index() + 1) % Waveform::ALL.len()];
            let mut last = Oscillator::default();
            let mut next = Oscillator::default();
            last.configure(
                frequency,
                48000.0,
                OscillatorSettings {
                    waveform,
                    morph: 1.0,
                    ..OscillatorSettings::default()
                },
                0.0,
            );
            next.configure(
                frequency,
                48000.0,
                OscillatorSettings {
                    waveform: next_waveform,
                    morph: 0.0,
                    ..OscillatorSettings::default()
                },
                0.0,
            );
            for phase in [0.0, 0.07, 0.13, 0.28, 0.49, 0.67, 0.88] {
                assert!((bank.read(phase, &last) - bank.read(phase, &next)).abs() < 0.000002);
            }
        }
    }

    #[test]
    fn conservative_mipmap_crossfades_are_continuous_and_below_nyquist() {
        let bank = shared_tables();
        for octave in 1..9 {
            let frequency = 48000.0 * 0.45 / MAX_HARMONICS as f32 * 2.0_f32.powi(octave - 1);
            let mut below = Oscillator::default();
            let mut above = Oscillator::default();
            below.configure(
                frequency * 0.999999,
                48000.0,
                OscillatorSettings::default(),
                0.0,
            );
            above.configure(
                frequency * 1.000001,
                48000.0,
                OscillatorSettings::default(),
                0.0,
            );
            let harmonics = MAX_HARMONICS >> above.mip;
            assert!(harmonics as f32 * frequency * 1.000001 < 48000.0 * 0.45);
            for phase in [0.07, 0.13, 0.28, 0.49, 0.67, 0.88] {
                assert!((bank.read(phase, &below) - bank.read(phase, &above)).abs() < 0.0001);
            }
        }
    }

    #[test]
    fn all_presets_sound_and_extreme_modulated_polyphony_remains_finite() {
        for rate in [8000, 22050, 44100, 48000, 96000] {
            for preset in SynthPreset::ALL {
                let mut synth = NativeSynth::new(&preset.settings(), rate);
                let frames = (rate / 5) as usize;
                let (left, right) = render(&mut synth, frames, &[note(60, 0.85, true, 0, 1)]);
                assert!(peak(&left) + peak(&right) > 0.0001, "{preset:?} @ {rate}");
                assert!(
                    left.iter()
                        .chain(&right)
                        .all(|sample| sample.is_finite() && sample.abs() <= 1.0)
                );
            }
        }
        let mut settings = SynthSettings {
            cutoff_hz: 20000.0,
            resonance: 1.0,
            filter_env_amount: 8.0,
            output_db: 6.0,
            sub_level: 1.0,
            noise_level: 1.0,
            routes: [ModulationRoute {
                source: ModSource::Lfo,
                destination: ModDestination::FilterCutoff,
                amount: 1.0,
            }; 4],
            ..SynthSettings::default()
        };
        settings.osc1.semitones = 24;
        settings.osc2.semitones = -24;
        settings.osc2.level = 1.0;
        settings.lfo.rate_hz = 20.0;
        for rate in [8000, 22050, 48000, 96000] {
            let mut synth = NativeSynth::new(&settings, rate);
            let events: Vec<_> = (0..128)
                .map(|note_number| {
                    note(
                        note_number,
                        1.0,
                        true,
                        note_number as usize,
                        i32::from(note_number),
                    )
                })
                .collect();
            let (left, right) = render(&mut synth, 8192, &events);
            assert!(
                left.iter()
                    .chain(&right)
                    .all(|sample| sample.is_finite() && sample.abs() <= 1.0),
                "rate={rate}"
            );
            assert_eq!(synth.active_voice_count(), SYNTH_POLYPHONY);
            synth.panic();
            assert_eq!(peak(&render(&mut synth, 128, &[]).0), 0.0);
        }
    }

    #[test]
    fn invalid_midi_never_changes_voice_ownership() {
        let mut synth = NativeSynth::new(&plain_sine(), 48000);
        let invalid = [
            note(200, 1.0, true, 0, 1),
            note(60, f32::NAN, true, 0, 2),
            note(60, 1.1, true, 0, 3),
        ];
        assert_eq!(peak(&render(&mut synth, 32, &invalid).0), 0.0);
        assert_eq!(synth.active_voice_count(), 0);
        render(&mut synth, 32, &[note(60, 1.0, true, 0, 1)]);
        render(&mut synth, 32, &[note(60, f32::NAN, false, 0, 1)]);
        assert_eq!(synth.active_voice_count(), 1);
        synth.control_change(64, 255);
        assert!(!synth.sustain);
        render(&mut synth, 1500, &[note(60, 0.0, true, 0, 1)]);
        assert_eq!(synth.active_voice_count(), 0);
    }
}
