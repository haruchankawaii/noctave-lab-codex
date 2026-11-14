//! Original acoustic-character percussion, generated entirely from synthesis.
//!
//! Membrane/shell modes, velocity-sensitive stick excitation, noisy snare
//! wires, and dense colored cymbal wash form a compact, playable approximation
//! of an acoustic kit. Acoustic reference measurements guide its voicing;
//! this is not a complete physical simulation or an exact kit replica.
//! Complex damped rotations follow the modal-filter approach described by
//! Skare/Abel, DAFx 2019, doi-less proceedings paper 48; no recordings, tables
//! from commercial kits, or research implementation code are included.
//!
//! Voices and modal banks have fixed capacity. The small stereo room allocates
//! its delay storage only in `new`, outside rendering. Events, strikes, choke,
//! controls, and processing never allocate or acquire a lock.

use crate::plugins::PluginNoteEvent;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::f32::consts::{PI, TAU};
use std::io::Read;
use std::path::Path;

pub const DRUM_POLYPHONY: usize = 32;
/// Increment whenever audible changes must invalidate native render caches.
pub const DRUM_RENDER_VERSION: u32 = 3;
const MODES: usize = 32;
const METAL_MODES: usize = 256;
const STEAL_FADE: u32 = 64;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum DrumPiece {
    Kick,
    Snare,
    Rim,
    LowTom,
    MidTom,
    HighTom,
    ClosedHat,
    PedalHat,
    OpenHat,
    Crash,
    Ride,
    RideBell,
}

impl DrumPiece {
    pub const ALL: [Self; 12] = [
        Self::Kick,
        Self::Snare,
        Self::Rim,
        Self::LowTom,
        Self::MidTom,
        Self::HighTom,
        Self::ClosedHat,
        Self::PedalHat,
        Self::OpenHat,
        Self::Crash,
        Self::Ride,
        Self::RideBell,
    ];

    pub fn index(self) -> usize {
        match self {
            Self::Kick => 0,
            Self::Snare => 1,
            Self::Rim => 2,
            Self::LowTom => 3,
            Self::MidTom => 4,
            Self::HighTom => 5,
            Self::ClosedHat => 6,
            Self::PedalHat => 7,
            Self::OpenHat => 8,
            Self::Crash => 9,
            Self::Ride => 10,
            Self::RideBell => 11,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Kick => "Kick",
            Self::Snare => "Snare",
            Self::Rim => "Rim / sidestick",
            Self::LowTom => "Low tom",
            Self::MidTom => "Mid tom",
            Self::HighTom => "High tom",
            Self::ClosedHat => "Closed hi-hat",
            Self::PedalHat => "Pedal hi-hat",
            Self::OpenHat => "Open hi-hat",
            Self::Crash => "Crash",
            Self::Ride => "Ride",
            Self::RideBell => "Ride bell",
        }
    }

    /// General MIDI's canonical note for this articulation.
    pub fn midi_note(self) -> u8 {
        match self {
            Self::Kick => 36,
            Self::Snare => 38,
            Self::Rim => 37,
            Self::LowTom => 41,
            Self::MidTom => 47,
            Self::HighTom => 50,
            Self::ClosedHat => 42,
            Self::PedalHat => 44,
            Self::OpenHat => 46,
            Self::Crash => 49,
            Self::Ride => 51,
            Self::RideBell => 53,
        }
    }

    /// Compatible acoustic/electric snare, paired tom, and second cymbal notes.
    /// Unsupported percussion notes stay silent rather than inventing pitches.
    pub fn from_midi(note: u8) -> Option<Self> {
        match note {
            35 | 36 => Some(Self::Kick),
            38 | 40 => Some(Self::Snare),
            37 => Some(Self::Rim),
            41 | 43 => Some(Self::LowTom),
            45 | 47 => Some(Self::MidTom),
            48 | 50 => Some(Self::HighTom),
            42 => Some(Self::ClosedHat),
            44 => Some(Self::PedalHat),
            46 => Some(Self::OpenHat),
            49 | 52 | 55 | 57 => Some(Self::Crash),
            51 | 59 => Some(Self::Ride),
            53 => Some(Self::RideBell),
            _ => None,
        }
    }

    fn is_metal(self) -> bool {
        matches!(
            self,
            Self::ClosedHat
                | Self::PedalHat
                | Self::OpenHat
                | Self::Crash
                | Self::Ride
                | Self::RideBell
        )
    }

    fn t60(self) -> f32 {
        match self {
            Self::Kick => 0.56,
            Self::Snare => 0.64,
            Self::Rim => 0.22,
            Self::LowTom => 1.36,
            Self::MidTom => 1.12,
            Self::HighTom => 0.9,
            Self::ClosedHat => 0.62,
            Self::PedalHat => 0.40,
            Self::OpenHat => 3.4,
            Self::Crash => 4.8,
            Self::Ride => 4.7,
            Self::RideBell => 4.5,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct DrumPieceSettings {
    pub tuning_semitones: f32,
    /// Multiplier of the articulation's acoustic decay; not seconds.
    pub decay: f32,
    pub body: f32,
    pub attack: f32,
    pub brightness: f32,
    pub level_db: f32,
    /// Listener-perspective position; width scales this without changing notes.
    pub pan: f32,
}

impl Default for DrumPieceSettings {
    fn default() -> Self {
        Self {
            tuning_semitones: 0.0,
            decay: 1.0,
            body: 0.65,
            attack: 0.65,
            brightness: 0.6,
            level_db: 0.0,
            pan: 0.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DrumSettings {
    /// Factory identity is informational; all saved sound parameters win.
    pub preset: Option<DrumPreset>,
    pub pieces: [DrumPieceSettings; 12],
    pub room_mix: f32,
    pub room_size: f32,
    pub width: f32,
    pub output_db: f32,
    /// Repeatable small contact/tuning/decay variations, never timing offsets.
    pub humanize: f32,
}

impl Default for DrumSettings {
    fn default() -> Self {
        DrumPreset::NaturalStudio.settings()
    }
}

impl DrumSettings {
    pub fn validate(&self) -> Result<(), String> {
        let range = |value: f32, min: f32, max: f32, label: &str| {
            if value.is_finite() && (min..=max).contains(&value) {
                Ok(())
            } else {
                Err(format!(
                    "Drum {label} must be finite and between {min} and {max}"
                ))
            }
        };
        for piece in self.pieces {
            range(piece.tuning_semitones, -12.0, 12.0, "tuning")?;
            range(piece.decay, 0.2, 3.0, "decay")?;
            range(piece.body, 0.0, 1.0, "body")?;
            range(piece.attack, 0.0, 1.0, "attack")?;
            range(piece.brightness, 0.0, 1.0, "brightness")?;
            range(piece.level_db, -24.0, 6.0, "piece level")?;
            range(piece.pan, -1.0, 1.0, "pan")?;
        }
        range(self.room_mix, 0.0, 1.0, "room mix")?;
        range(self.room_size, 0.0, 1.0, "room size")?;
        range(self.width, 0.0, 1.0, "width")?;
        range(self.output_db, -36.0, 6.0, "output gain")?;
        range(self.humanize, 0.0, 1.0, "humanize")?;
        Ok(())
    }

    pub fn normalized(&self) -> Self {
        let limit = |value: f32, low: f32, high: f32, fallback: f32| {
            if value.is_finite() {
                value.clamp(low, high)
            } else {
                fallback
            }
        };
        Self {
            preset: self.preset,
            pieces: self.pieces.map(|piece| DrumPieceSettings {
                tuning_semitones: limit(piece.tuning_semitones, -12.0, 12.0, 0.0),
                decay: limit(piece.decay, 0.2, 3.0, 1.0),
                body: limit(piece.body, 0.0, 1.0, 0.65),
                attack: limit(piece.attack, 0.0, 1.0, 0.65),
                brightness: limit(piece.brightness, 0.0, 1.0, 0.6),
                level_db: limit(piece.level_db, -24.0, 6.0, 0.0),
                pan: limit(piece.pan, -1.0, 1.0, 0.0),
            }),
            room_mix: limit(self.room_mix, 0.0, 1.0, 0.18),
            room_size: limit(self.room_size, 0.0, 1.0, 0.36),
            width: limit(self.width, 0.0, 1.0, 0.8),
            output_db: limit(self.output_db, -36.0, 6.0, -7.0),
            humanize: limit(self.humanize, 0.0, 1.0, 0.28),
        }
    }

    pub fn matching_preset(&self) -> Option<DrumPreset> {
        DrumPreset::ALL.into_iter().find(|preset| {
            let mut candidate = preset.settings();
            candidate.preset = self.preset;
            candidate == *self
        })
    }

    /// Include the quiet late mode/wash decay and then the stereo room's decay.
    /// Export/freeze use this instead of truncating cymbals after two seconds.
    pub fn tail_seconds(&self) -> f64 {
        let settings = self.normalized();
        let longest = DrumPiece::ALL
            .into_iter()
            .map(|piece| piece.t60() * settings.pieces[piece.index()].decay)
            .fold(0.0_f32, f32::max);
        let room = if settings.room_mix > 0.0 {
            1.5 * (0.16 + 0.9 * settings.room_size)
        } else {
            0.0
        };
        f64::from(1.72 * longest + room + 0.12)
    }
}

pub fn save_preset(settings: &DrumSettings, path: &Path) -> Result<(), String> {
    settings.validate()?;
    let bytes = serde_json::to_vec_pretty(settings).map_err(|error| error.to_string())?;
    crate::model::atomic_write(path, &bytes, false)
}

pub fn load_preset(path: &Path) -> Result<DrumSettings, String> {
    const MAX_BYTES: u64 = 64 * 1024;
    let file = std::fs::File::open(path)
        .map_err(|error| format!("Could not open drum preset: {error}"))?;
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("Could not read drum preset: {error}"))?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err("Drum preset exceeds the 64 KiB limit".into());
    }
    let settings: DrumSettings =
        serde_json::from_slice(&bytes).map_err(|error| format!("Invalid drum preset: {error}"))?;
    settings.validate()?;
    Ok(settings)
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum DrumPreset {
    NaturalStudio,
    ModernMetal,
    Djent,
    Shoegaze,
    PostRock,
    JRock,
    Jazz,
    Funk,
    Indie,
    VintageRock,
}

impl DrumPreset {
    pub const ALL: [Self; 10] = [
        Self::NaturalStudio,
        Self::ModernMetal,
        Self::Djent,
        Self::Shoegaze,
        Self::PostRock,
        Self::JRock,
        Self::Jazz,
        Self::Funk,
        Self::Indie,
        Self::VintageRock,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::NaturalStudio => "Natural Studio",
            Self::ModernMetal => "Modern Metal",
            Self::Djent => "Djent",
            Self::Shoegaze => "Shoegaze",
            Self::PostRock => "Post Rock",
            Self::JRock => "J-Rock",
            Self::Jazz => "Jazz",
            Self::Funk => "Funk",
            Self::Indie => "Indie",
            Self::VintageRock => "Vintage Rock",
        }
    }

    pub fn settings(self) -> DrumSettings {
        let natural = [
            (0.0, 0.90, 0.85, 0.55, 0.52, 0.0, 0.0),
            (0.0, 0.86, 0.55, 0.72, 0.64, -1.0, -0.10),
            (0.0, 0.85, 0.22, 0.83, 0.72, -4.0, -0.10),
            (0.0, 0.94, 0.82, 0.58, 0.56, -2.0, 0.48),
            (0.0, 1.00, 0.82, 0.58, 0.56, -2.0, 0.22),
            (0.0, 0.92, 0.82, 0.58, 0.56, -2.0, -0.28),
            (0.0, 0.90, 0.30, 0.60, 0.65, -7.0, -0.55),
            (0.0, 0.85, 0.30, 0.45, 0.60, -9.0, -0.55),
            (0.0, 1.00, 0.38, 0.62, 0.65, -6.0, -0.55),
            (0.0, 1.05, 0.60, 0.65, 0.65, -5.0, -0.62),
            (0.0, 1.00, 0.60, 0.78, 0.60, -6.0, 0.62),
            (0.0, 1.00, 0.82, 0.84, 0.74, -8.0, 0.62),
        ];
        let mut settings = DrumSettings {
            preset: Some(self),
            pieces: natural.map(
                |(tuning_semitones, decay, body, attack, brightness, level_db, pan)| {
                    DrumPieceSettings {
                        tuning_semitones,
                        decay,
                        body,
                        attack,
                        brightness,
                        level_db,
                        pan,
                    }
                },
            ),
            room_mix: 0.18,
            room_size: 0.36,
            width: 0.8,
            output_db: -7.0,
            humanize: 0.28,
        };
        let mut tune =
            |piece: DrumPiece, tuning: f32, decay: f32, body: f32, attack: f32, brightness: f32| {
                let piece = &mut settings.pieces[piece.index()];
                piece.tuning_semitones = tuning;
                piece.decay = decay;
                piece.body = body;
                piece.attack = attack;
                piece.brightness = brightness;
            };
        match self {
            Self::NaturalStudio => {}
            Self::ModernMetal => {
                tune(DrumPiece::Kick, -2.0, 0.67, 0.90, 0.95, 0.85);
                tune(DrumPiece::Snare, 2.0, 0.70, 0.64, 0.95, 0.84);
                for piece in [DrumPiece::LowTom, DrumPiece::MidTom, DrumPiece::HighTom] {
                    tune(piece, 0.0, 0.8, 0.86, 0.82, 0.72);
                }
                for piece in [
                    DrumPiece::ClosedHat,
                    DrumPiece::OpenHat,
                    DrumPiece::Crash,
                    DrumPiece::Ride,
                ] {
                    tune(piece, 0.0, 0.75, 0.55, 0.82, 0.75);
                }
                settings.room_mix = 0.10;
                settings.room_size = 0.28;
                settings.humanize = 0.12;
                settings.output_db = -9.0;
            }
            Self::Djent => {
                tune(DrumPiece::Kick, -3.0, 0.5, 0.84, 1.0, 0.98);
                tune(DrumPiece::Snare, 3.0, 0.58, 0.57, 0.98, 0.88);
                for piece in [DrumPiece::LowTom, DrumPiece::MidTom, DrumPiece::HighTom] {
                    tune(piece, -1.0, 0.64, 0.84, 0.9, 0.78);
                }
                for piece in [
                    DrumPiece::ClosedHat,
                    DrumPiece::PedalHat,
                    DrumPiece::OpenHat,
                ] {
                    tune(piece, 1.0, 0.65, 0.32, 0.85, 0.78);
                }
                settings.room_mix = 0.07;
                settings.room_size = 0.24;
                settings.humanize = 0.06;
                settings.output_db = -9.0;
            }
            Self::Shoegaze => {
                tune(DrumPiece::Kick, -2.0, 1.2, 0.95, 0.5, 0.4);
                tune(DrumPiece::Snare, -1.0, 1.4, 0.67, 0.62, 0.62);
                for piece in [DrumPiece::LowTom, DrumPiece::MidTom, DrumPiece::HighTom] {
                    tune(piece, -1.0, 1.35, 0.9, 0.55, 0.48);
                }
                for piece in [DrumPiece::OpenHat, DrumPiece::Crash, DrumPiece::Ride] {
                    tune(piece, -1.0, 1.65, 0.64, 0.65, 0.62);
                }
                settings.room_mix = 0.44;
                settings.room_size = 0.88;
                settings.width = 1.0;
                settings.humanize = 0.35;
                settings.output_db = -10.0;
            }
            Self::PostRock => {
                tune(DrumPiece::Kick, -1.0, 1.02, 0.92, 0.54, 0.45);
                tune(DrumPiece::Snare, 0.0, 1.2, 0.62, 0.65, 0.58);
                for piece in [DrumPiece::LowTom, DrumPiece::MidTom, DrumPiece::HighTom] {
                    tune(piece, -1.0, 1.3, 0.86, 0.52, 0.5);
                }
                for piece in [DrumPiece::OpenHat, DrumPiece::Crash, DrumPiece::Ride] {
                    tune(piece, 0.0, 1.25, 0.62, 0.64, 0.52);
                }
                settings.room_mix = 0.32;
                settings.room_size = 0.72;
                settings.width = 0.95;
                settings.humanize = 0.38;
                settings.output_db = -9.0;
            }
            Self::JRock => {
                tune(DrumPiece::Kick, -1.0, 0.82, 0.88, 0.83, 0.68);
                tune(DrumPiece::Snare, 3.0, 0.84, 0.60, 0.88, 0.75);
                for piece in [DrumPiece::LowTom, DrumPiece::MidTom, DrumPiece::HighTom] {
                    tune(piece, 2.0, 0.85, 0.82, 0.73, 0.68);
                }
                for piece in [
                    DrumPiece::ClosedHat,
                    DrumPiece::OpenHat,
                    DrumPiece::Crash,
                    DrumPiece::Ride,
                ] {
                    tune(piece, 0.0, 0.93, 0.55, 0.82, 0.72);
                }
                settings.room_mix = 0.18;
                settings.room_size = 0.4;
                settings.humanize = 0.2;
                settings.output_db = -8.0;
            }
            Self::Jazz => {
                tune(DrumPiece::Kick, 2.0, 1.3, 0.73, 0.3, 0.3);
                tune(DrumPiece::Snare, 1.0, 1.2, 0.43, 0.4, 0.47);
                for piece in [DrumPiece::LowTom, DrumPiece::MidTom, DrumPiece::HighTom] {
                    tune(piece, 3.0, 1.45, 0.82, 0.4, 0.48);
                }
                for piece in [
                    DrumPiece::ClosedHat,
                    DrumPiece::OpenHat,
                    DrumPiece::PedalHat,
                ] {
                    tune(piece, -1.0, 1.1, 0.48, 0.4, 0.43);
                }
                tune(DrumPiece::Ride, -1.0, 1.5, 0.5, 0.55, 0.43);
                tune(DrumPiece::RideBell, -1.0, 1.2, 0.72, 0.58, 0.50);
                settings.pieces[DrumPiece::Ride.index()].level_db = -1.0;
                settings.pieces[DrumPiece::RideBell.index()].level_db = -4.0;
                settings.room_mix = 0.25;
                settings.room_size = 0.56;
                settings.width = 0.88;
                settings.humanize = 0.66;
                settings.output_db = -8.0;
            }
            Self::Funk => {
                tune(DrumPiece::Kick, 2.0, 0.62, 0.80, 0.85, 0.66);
                tune(DrumPiece::Snare, 4.0, 0.65, 0.48, 0.95, 0.8);
                tune(DrumPiece::ClosedHat, 1.0, 0.65, 0.30, 0.85, 0.83);
                tune(DrumPiece::OpenHat, 1.0, 0.74, 0.35, 0.85, 0.83);
                settings.pieces[DrumPiece::ClosedHat.index()].level_db = -4.0;
                settings.room_mix = 0.12;
                settings.room_size = 0.32;
                settings.width = 0.7;
                settings.humanize = 0.33;
                settings.output_db = -8.0;
            }
            Self::Indie => {
                tune(DrumPiece::Kick, -1.0, 1.0, 0.90, 0.45, 0.42);
                tune(DrumPiece::Snare, -2.0, 1.1, 0.60, 0.65, 0.45);
                for piece in [DrumPiece::LowTom, DrumPiece::MidTom, DrumPiece::HighTom] {
                    tune(piece, 0.0, 1.15, 0.87, 0.5, 0.42);
                }
                for piece in [
                    DrumPiece::ClosedHat,
                    DrumPiece::OpenHat,
                    DrumPiece::Crash,
                    DrumPiece::Ride,
                ] {
                    tune(piece, -1.0, 1.15, 0.62, 0.52, 0.4);
                }
                settings.room_mix = 0.23;
                settings.room_size = 0.56;
                settings.humanize = 0.4;
                settings.output_db = -8.0;
            }
            Self::VintageRock => {
                tune(DrumPiece::Kick, -3.0, 1.35, 1.0, 0.5, 0.38);
                tune(DrumPiece::Snare, -2.0, 1.25, 0.72, 0.67, 0.42);
                for piece in [DrumPiece::LowTom, DrumPiece::MidTom, DrumPiece::HighTom] {
                    tune(piece, -2.0, 1.45, 0.95, 0.53, 0.43);
                }
                for piece in [
                    DrumPiece::ClosedHat,
                    DrumPiece::OpenHat,
                    DrumPiece::Crash,
                    DrumPiece::Ride,
                ] {
                    tune(piece, -1.0, 1.2, 0.68, 0.58, 0.45);
                }
                settings.room_mix = 0.32;
                settings.room_size = 0.7;
                settings.width = 0.88;
                settings.humanize = 0.45;
                settings.output_db = -8.0;
            }
        }
        settings
    }
}

fn db_gain(db: f32) -> f32 {
    10.0_f32.powf(db / 20.0)
}

fn random(state: &mut u32) -> f32 {
    *state ^= *state << 13;
    *state ^= *state >> 17;
    *state ^= *state << 5;
    (*state >> 8) as f32 * (2.0 / 16_777_216.0) - 1.0
}

fn decay_coefficient(t60: f32, rate: f32) -> f32 {
    (-6.907_755 / (t60.max(0.001) * rate)).exp()
}

#[derive(Clone, Copy, Default)]
struct Mode {
    real: f32,
    imaginary: f32,
    cosine: f32,
    sine: f32,
    radius: f32,
    base_angle: f32,
}

impl Mode {
    fn new(frequency: f32, t60: f32, amplitude: f32, phase: f32, rate: f32) -> Self {
        let angle = TAU * frequency / rate;
        let radius = decay_coefficient(t60, rate);
        Self {
            real: amplitude * phase.sin(),
            imaginary: -amplitude * phase.cos(),
            cosine: angle.cos() * radius,
            sine: angle.sin() * radius,
            radius,
            base_angle: angle,
        }
    }

    #[inline]
    fn next(&mut self) -> f32 {
        if self.real == 0.0 && self.imaginary == 0.0 {
            return 0.0;
        }
        let real = self.real * self.cosine - self.imaginary * self.sine;
        self.imaginary = self.real * self.sine + self.imaginary * self.cosine;
        self.real = real;
        if self.real.abs() + self.imaginary.abs() < 1.0e-20 {
            self.real = 0.0;
            self.imaginary = 0.0;
        }
        real
    }

    fn sweep(&mut self, amount: f32) {
        let angle = self.base_angle * (1.0 + amount);
        self.cosine = angle.cos() * self.radius;
        self.sine = angle.sin() * self.radius;
    }
}

#[derive(Clone, Copy, Default)]
struct NoiseColor {
    low: f32,
    low2: f32,
    low3: f32,
    high: f32,
    low_coefficient: f32,
    high_coefficient: f32,
    third_pole: bool,
}

impl NoiseColor {
    fn new(high_pass: f32, low_pass: f32, rate: f32) -> Self {
        Self {
            low_coefficient: 1.0 - (-TAU * low_pass.clamp(40.0, rate * 0.43) / rate).exp(),
            high_coefficient: 1.0 - (-TAU * high_pass.clamp(15.0, rate * 0.28) / rate).exp(),
            ..Self::default()
        }
    }

    fn softened(high_pass: f32, low_pass: f32, rate: f32) -> Self {
        Self {
            third_pole: true,
            ..Self::new(high_pass, low_pass, rate)
        }
    }

    #[inline]
    fn next(&mut self, input: f32) -> f32 {
        self.low += self.low_coefficient * (input - self.low);
        self.low2 += self.low_coefficient * (self.low - self.low2);
        let low_pass = if self.third_pole {
            self.low3 += self.low_coefficient * (self.low2 - self.low3);
            self.low3
        } else {
            self.low2
        };
        self.high += self.high_coefficient * (low_pass - self.high);
        low_pass - self.high
    }
}

#[derive(Clone, Copy, Default)]
struct BandPass {
    b0: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}

/// A plate needs hundreds of overlapping resonances rather than a few
/// unrelated pitched oscillators. Separate arrays keep the four simultaneous
/// damped rotations contiguous and allow a fixed-cost SIMD render loop.
#[derive(Clone, Copy)]
struct MetalBank {
    real: [f32; METAL_MODES],
    imaginary: [f32; METAL_MODES],
    cosine: [f32; METAL_MODES],
    sine: [f32; METAL_MODES],
    upper_mix: [f32; METAL_MODES],
    count: usize,
}

impl Default for MetalBank {
    fn default() -> Self {
        Self {
            real: [0.0; METAL_MODES],
            imaginary: [0.0; METAL_MODES],
            cosine: [0.0; METAL_MODES],
            sine: [0.0; METAL_MODES],
            upper_mix: [0.0; METAL_MODES],
            count: 0,
        }
    }
}

impl MetalBank {
    fn add(&mut self, frequency: f32, t60: f32, amplitude: f32, phase: f32, rate: f32) {
        if frequency > rate * 0.43 || self.count == METAL_MODES {
            return;
        }
        let mode = Mode::new(frequency, t60, amplitude, phase, rate);
        let index = self.count;
        self.real[index] = mode.real;
        self.imaginary[index] = mode.imaginary;
        self.cosine[index] = mode.cosine;
        self.sine[index] = mode.sine;
        self.upper_mix[index] = ((frequency - 2200.0) / 2800.0).clamp(0.0, 1.0);
        self.count += 1;
    }

    #[inline]
    fn next(&mut self) -> f32 {
        self.next_shaped(1.0, 1.0)
    }

    #[inline]
    fn next_shaped(&mut self, lower_gain: f32, upper_gain: f32) -> f32 {
        // SSE2 is part of the x86-64 ABI. No feature detection, allocation,
        // or mutable global state is needed on the audio thread.
        #[cfg(target_arch = "x86_64")]
        unsafe {
            use std::arch::x86_64::*;
            let mut sum = _mm_setzero_ps();
            let tiny = _mm_set1_ps(1.0e-20);
            let absolute = _mm_castsi128_ps(_mm_set1_epi32(0x7fff_ffff));
            // Arrays are valid through METAL_MODES; the rounded-up final
            // group consists of zero-initialized unused resonators.
            for index in (0..self.count.div_ceil(4) * 4).step_by(4) {
                let real = _mm_loadu_ps(self.real.as_ptr().add(index));
                let imaginary = _mm_loadu_ps(self.imaginary.as_ptr().add(index));
                let cosine = _mm_loadu_ps(self.cosine.as_ptr().add(index));
                let sine = _mm_loadu_ps(self.sine.as_ptr().add(index));
                let next_real = _mm_sub_ps(_mm_mul_ps(real, cosine), _mm_mul_ps(imaginary, sine));
                let next_imaginary =
                    _mm_add_ps(_mm_mul_ps(real, sine), _mm_mul_ps(imaginary, cosine));
                let magnitude = _mm_add_ps(
                    _mm_and_ps(next_real, absolute),
                    _mm_and_ps(next_imaginary, absolute),
                );
                let alive = _mm_cmpge_ps(magnitude, tiny);
                let next_real = _mm_and_ps(next_real, alive);
                _mm_storeu_ps(self.real.as_mut_ptr().add(index), next_real);
                _mm_storeu_ps(
                    self.imaginary.as_mut_ptr().add(index),
                    _mm_and_ps(next_imaginary, alive),
                );
                let contribution = if lower_gain == upper_gain {
                    _mm_mul_ps(next_real, _mm_set1_ps(lower_gain))
                } else {
                    let upper = _mm_loadu_ps(self.upper_mix.as_ptr().add(index));
                    let gain = _mm_add_ps(
                        _mm_set1_ps(lower_gain),
                        _mm_mul_ps(upper, _mm_set1_ps(upper_gain - lower_gain)),
                    );
                    _mm_mul_ps(next_real, gain)
                };
                sum = _mm_add_ps(sum, contribution);
            }
            let mut lanes = [0.0; 4];
            _mm_storeu_ps(lanes.as_mut_ptr(), sum);
            lanes.into_iter().sum()
        }
        #[cfg(not(target_arch = "x86_64"))]
        {
            let mut sums = [0.0; 4];
            for index in 0..self.count {
                let real = self.real[index] * self.cosine[index]
                    - self.imaginary[index] * self.sine[index];
                let imaginary = self.real[index] * self.sine[index]
                    + self.imaginary[index] * self.cosine[index];
                if real.abs() + imaginary.abs() < 1.0e-20 {
                    self.real[index] = 0.0;
                    self.imaginary[index] = 0.0;
                } else {
                    self.real[index] = real;
                    self.imaginary[index] = imaginary;
                    let gain = lower_gain + self.upper_mix[index] * (upper_gain - lower_gain);
                    sums[index % 4] += real * gain;
                }
            }
            sums.into_iter().sum()
        }
    }
}

impl BandPass {
    fn new(frequency: f32, q: f32, rate: f32) -> Self {
        let angle = TAU * frequency.clamp(40.0, rate * 0.4) / rate;
        let alpha = angle.sin() / (2.0 * q);
        let inverse = 1.0 / (1.0 + alpha);
        Self {
            b0: alpha * inverse,
            a1: -2.0 * angle.cos() * inverse,
            a2: (1.0 - alpha) * inverse,
            ..Self::default()
        }
    }

    #[inline]
    fn next(&mut self, input: f32) -> f32 {
        let result = self.b0 * input + self.z1;
        self.z1 = -self.a1 * result + self.z2;
        self.z2 = -self.b0 * input - self.a2 * result;
        // Wire contact stops between packets. Remove an inaudible finished
        // resonance before its recursive state reaches slow subnormals.
        // Clear both states together so a zero crossing cannot cut a ring.
        if self.z1.abs() + self.z2.abs() < 1.0e-20 {
            self.z1 = 0.0;
            self.z2 = 0.0;
        }
        result
    }
}

#[derive(Clone, Copy)]
struct Voice {
    active: bool,
    id: i32,
    piece: DrumPiece,
    age: u64,
    modes: [Mode; MODES],
    mode_count: usize,
    metal: MetalBank,
    samples_left: u32,
    noise: u32,
    color: NoiseColor,
    attack_color: NoiseColor,
    bands: [BandPass; 2],
    residual_color: [NoiseColor; 3],
    residual_envelope: [f32; 3],
    residual_decay: [f32; 3],
    contact_bands: [BandPass; 4],
    strike_frame: u32,
    wire_delay: u32,
    rate: f32,
    previous_head: f32,
    contact_hold: u32,
    contact_gap: u32,
    contact_envelope: f32,
    contact_decay: f32,
    contact_packets: u32,
    noise_envelope: f32,
    noise_decay: f32,
    attack_envelope: f32,
    attack_decay: f32,
    noise_gain: f32,
    attack_gain: f32,
    velocity_gain: f32,
    attack_ramp: f32,
    attack_step: f32,
    bloom: f32,
    bloom_step: f32,
    upper_bloom: f32,
    upper_bloom_step: f32,
    sweep: f32,
    sweep_decay: f32,
    control_clock: u8,
    fade_remaining: u32,
    fade_total: u32,
    steal_tail: [f32; 2],
    steal_remaining: u32,
    last: [f32; 2],
}

impl Default for Voice {
    fn default() -> Self {
        Self {
            active: false,
            id: -1,
            piece: DrumPiece::Kick,
            age: 0,
            modes: [Mode::default(); MODES],
            mode_count: 0,
            metal: MetalBank::default(),
            samples_left: 0,
            noise: 1,
            color: NoiseColor::default(),
            attack_color: NoiseColor::default(),
            bands: [BandPass::default(); 2],
            residual_color: [NoiseColor::default(); 3],
            residual_envelope: [0.0; 3],
            residual_decay: [0.0; 3],
            contact_bands: [BandPass::default(); 4],
            strike_frame: 0,
            wire_delay: 0,
            rate: 48000.0,
            previous_head: 0.0,
            contact_hold: 0,
            contact_gap: 0,
            contact_envelope: 0.0,
            contact_decay: 0.0,
            contact_packets: 0,
            noise_envelope: 0.0,
            noise_decay: 0.0,
            attack_envelope: 0.0,
            attack_decay: 0.0,
            noise_gain: 0.0,
            attack_gain: 0.0,
            velocity_gain: 0.0,
            attack_ramp: 0.0,
            attack_step: 1.0,
            bloom: 1.0,
            bloom_step: 1.0,
            upper_bloom: 1.0,
            upper_bloom_step: 1.0,
            sweep: 0.0,
            sweep_decay: 0.0,
            control_clock: 0,
            fade_remaining: 0,
            fade_total: 0,
            steal_tail: [0.0; 2],
            steal_remaining: 0,
            last: [0.0; 2],
        }
    }
}

// Coupled batter / resonant heads and enclosed air differ substantially from
// a single ideal membrane's Bessel zeros. The paired strong upper modes are
// informed by the dual-head measurements in KTH QPSR 38(1), 1997, pp.59–65.
// These original approximate ratios are shared by the three tom sizes.
const TOM_RATIOS: [f32; 14] = [
    1.0, 1.77, 1.89, 2.52, 2.97, 3.46, 4.02, 4.34, 4.93, 5.21, 5.88, 6.37, 7.06, 7.79,
];
const TOM_AMPLITUDES: [f32; 14] = [
    0.59, 0.39, 0.33, 0.19, 0.115, 0.083, 0.063, 0.047, 0.04, 0.031, 0.025, 0.020, 0.015, 0.011,
];

fn gaussian(value: f32, center: f32, width: f32) -> f32 {
    (-0.5 * ((value - center) / width).powi(2)).exp()
}

impl Voice {
    #[allow(clippy::too_many_arguments)]
    fn strike(
        piece: DrumPiece,
        settings: DrumPieceSettings,
        humanize: f32,
        velocity: f32,
        rate: f32,
        age: u64,
        id: i32,
    ) -> Self {
        let mut seed = (piece.index() as u32 + 1).wrapping_mul(0x1b87_3593);
        if humanize > 0.0 {
            seed ^= (age as u32).wrapping_mul(0x9e37_79b9);
        }
        if seed == 0 {
            seed = 1;
        }
        let variation = random(&mut seed);
        let tuning = settings.tuning_semitones + variation * humanize * 0.08;
        let pitch = 2.0_f32.powf(tuning / 12.0);
        let t60 = piece.t60()
            * settings.decay
            * (0.92 + 0.15 * velocity)
            * (1.0 + variation * humanize * 0.055);
        let brightness = settings.brightness * (0.6 + 0.4 * velocity);
        let contact = humanize * 0.185;
        let metal = piece.is_metal();
        let mut voice = Self {
            active: true,
            id,
            piece,
            age,
            rate,
            noise: seed,
            samples_left: (t60 * 1.5 * rate).ceil() as u32,
            velocity_gain: velocity.powf(1.32) * (1.0 + variation * humanize * 0.04),
            attack_ramp: 0.0,
            attack_step: 1.0 / (rate * if metal { 0.00045 } else { 0.0008 }),
            bloom: if matches!(piece, DrumPiece::Crash | DrumPiece::OpenHat) {
                0.0
            } else {
                1.0
            },
            bloom_step: 1.0
                - (-1.0
                    / (rate
                        * if piece == DrumPiece::Crash {
                            0.016
                        } else {
                            0.003
                        }))
                .exp(),
            noise_envelope: 1.0,
            noise_decay: decay_coefficient(t60 * 0.87, rate),
            attack_envelope: 1.0,
            attack_decay: decay_coefficient(if metal { 0.050 } else { 0.038 }, rate),
            sweep: if piece == DrumPiece::Kick {
                0.40 + 0.16 * velocity
            } else if !metal {
                0.07 + 0.055 * velocity
            } else {
                0.0
            },
            sweep_decay: (-1.0
                / (rate
                    * if piece == DrumPiece::Kick {
                        0.016
                    } else {
                        0.025
                    }))
            .exp(),
            ..Self::default()
        };
        if metal {
            voice.configure_metal(settings, brightness, pitch, contact, t60, rate);
        } else {
            voice.configure_head(settings, brightness, pitch, contact, t60, rate);
        }
        voice
    }

    fn add_mode(&mut self, frequency: f32, t60: f32, amplitude: f32, phase: f32, rate: f32) {
        // Discard modes above the supported bandwidth instead of reflecting
        // them below Nyquist when tuning up or using a low sample rate.
        if frequency > rate * 0.43 || self.mode_count == MODES {
            return;
        }
        self.modes[self.mode_count] = Mode::new(frequency, t60, amplitude, phase, rate);
        self.mode_count += 1;
    }

    fn configure_head(
        &mut self,
        settings: DrumPieceSettings,
        brightness: f32,
        pitch: f32,
        contact: f32,
        t60: f32,
        rate: f32,
    ) {
        let fundamental = match self.piece {
            DrumPiece::Kick => 57.0,
            DrumPiece::Snare => 183.0,
            DrumPiece::Rim => 820.0,
            DrumPiece::LowTom => 96.0,
            DrumPiece::MidTom => 137.0,
            DrumPiece::HighTom => 184.0,
            _ => unreachable!(),
        };
        let head_gain = 0.38 + 0.92 * settings.body;
        let (ratios, amplitudes): ([f32; 14], [f32; 14]) = match self.piece {
            DrumPiece::Kick => (
                [
                    1.0, 1.84, 2.72, 4.06, 6.14, 9.42, 14.8, 23.6, 31.1, 38.7, 48.1, 59.0, 71.7,
                    85.9,
                ],
                [
                    0.80, 0.46, 0.25, 0.115, 0.055, 0.035, 0.025, 0.028, 0.03, 0.042, 0.040, 0.030,
                    0.019, 0.010,
                ],
            ),
            DrumPiece::Snare => (
                [
                    1.0, 1.787, 1.22, 1.880, 2.371, 3.0, 3.715, 4.58, 5.738, 8.14, 10.49, 13.4,
                    16.27, 21.32,
                ],
                [
                    0.10, 0.46, 0.54, 0.18, 0.22, 0.43, 0.21, 0.29, 0.11, 0.16, 0.08, 0.055, 0.04,
                    0.028,
                ],
            ),
            DrumPiece::Rim => (
                [
                    1.0, 1.683, 2.478, 3.437, 4.38, 5.0, 5.827, 6.585, 7.14, 8.12, 9.0, 9.44,
                    10.52, 11.4,
                ],
                [
                    0.34, 0.21, 0.25, 0.20, 0.17, 0.13, 0.105, 0.065, 0.04, 0.03, 0.02, 0.015,
                    0.011, 0.008,
                ],
            ),
            _ => (TOM_RATIOS, TOM_AMPLITUDES),
        };
        for (index, ratio) in ratios.into_iter().enumerate() {
            let frequency = fundamental * pitch * ratio;
            let variation = 1.0 + random(&mut self.noise) * contact;
            let spectral = if index < 3 {
                1.0
            } else {
                0.28 + 1.05 * brightness
            };
            let damping = match self.piece {
                DrumPiece::Kick => {
                    t60 * if index == 0 {
                        0.94
                    } else {
                        0.34 / (1.0 + index as f32 * 0.24)
                    }
                }
                DrumPiece::Snare => {
                    t60 * if index < 4 {
                        if index == 0 { 0.25 } else { 0.40 }
                    } else if index < 9 {
                        0.34
                    } else if index == 9 {
                        0.27
                    } else {
                        0.18 / (1.0 + (index - 9) as f32 * 0.10)
                    }
                }
                DrumPiece::Rim => t60 / (1.0 + index as f32 * 0.25),
                _ => t60 / (1.0 + index as f32 * 0.16),
            };
            let phase = random(&mut self.noise) * 0.08;
            self.add_mode(
                frequency,
                damping,
                amplitudes[index] * head_gain * spectral * variation,
                phase,
                rate,
            );
        }
        // Closely coupled shell modes add a wooden initial impact while the
        // low head/air pair carries the decaying pitch and beating.
        for (index, frequency) in [
            731.0, 1183.0, 1741.0, 2683.0, 3449.0, 4507.0, 6079.0, 7717.0,
        ]
        .into_iter()
        .enumerate()
        {
            let frequency = frequency * pitch;
            let amplitude =
                0.04 * (0.35 + settings.attack) * (0.4 + brightness) / (1.0 + index as f32 * 0.4);
            let phase = random(&mut self.noise) * 0.2;
            self.add_mode(
                frequency,
                (0.065 + 0.016 * settings.body) * settings.decay,
                amplitude,
                phase,
                rate,
            );
        }
        self.color = NoiseColor::new(
            if self.piece == DrumPiece::Snare {
                760.0
            } else {
                180.0
            },
            2800.0 + 9500.0 * brightness,
            rate,
        );
        self.attack_color = NoiseColor::new(
            if self.piece == DrumPiece::Kick {
                1100.0
            } else {
                1300.0
            },
            if self.piece == DrumPiece::Snare {
                4100.0 + 2600.0 * brightness
            } else {
                2800.0 + 8500.0 * brightness
            },
            rate,
        );
        self.bands = [
            BandPass::new(2100.0 * pitch, 0.75, rate),
            BandPass::new(4200.0 * pitch, 0.8, rate),
        ];
        self.noise_gain = if self.piece == DrumPiece::Snare {
            // The coupled heads supply chest, while the moving wires must
            // remain clearly audible through the body of an acoustic snare.
            // Narrowed wire bandwidth permits stronger contact without the
            // excessive >8 kHz hiss of the first synthesis version.
            1.55 + 1.7 * brightness
        } else if self.piece == DrumPiece::Rim {
            0.055
        } else {
            0.075
        };
        self.attack_gain = match self.piece {
            DrumPiece::Kick => 0.38 + 1.35 * settings.attack,
            DrumPiece::Snare => 0.26 + 0.95 * settings.attack,
            DrumPiece::Rim => 0.14 + 0.5 * settings.attack,
            _ => 0.18 + 0.43 * settings.attack,
        };
        if self.piece == DrumPiece::Snare {
            // The stick crack precedes delayed, membrane-driven wire contact.
            // Independent bands have unequal decays and different resonant
            // wire lengths, so the response is a rattle rather than one hiss.
            self.bloom = 0.0;
            self.wire_delay = (rate * 0.0012).round() as u32;
            self.bloom_step = 1.0 - (-1.0 / (rate * 0.0022)).exp();
            self.noise_decay = decay_coefficient(t60 * 0.50, rate);
            self.residual_color = [
                NoiseColor::new(500.0, 2800.0, rate),
                NoiseColor::new(1500.0, 4000.0 + brightness * 1000.0, rate),
                NoiseColor::new(4300.0, 5800.0 + brightness * 600.0, rate),
            ];
            self.residual_envelope = [1.0; 3];
            self.residual_decay =
                [0.30, 0.50, 0.21].map(|factor| decay_coefficient(t60 * factor, rate));
            self.contact_bands = [
                BandPass::new(450.0 * pitch, 2.1, rate),
                BandPass::new(1450.0 * pitch, 2.6, rate),
                BandPass::new(3550.0 * pitch, 2.1, rate),
                BandPass::new(5900.0 * pitch, 1.7, rate),
            ];
            self.contact_decay = (-1.0 / (rate * 0.00065)).exp();
        } else {
            self.noise_decay = decay_coefficient(
                if self.piece == DrumPiece::Rim {
                    0.1
                } else {
                    0.05
                },
                rate,
            );
        }
    }

    fn configure_metal(
        &mut self,
        settings: DrumPieceSettings,
        brightness: f32,
        pitch: f32,
        contact: f32,
        t60: f32,
        rate: f32,
    ) {
        // These shared plate resonances approximate broad frequency regions
        // measured in the CC0 Virtuosity acoustic ride. No sample is embedded:
        // all frequencies, coefficients and excitation are synthesized here.
        // Bow and cup strikes use the same geometry, changing excitation only.
        const RIDE_PLATE: [f32; 20] = [
            287.0, 381.0, 445.0, 510.0, 812.0, 1331.0, 1738.0, 2063.0, 2168.0, 2349.0, 2643.0,
            2953.0, 2994.0, 3287.0, 3463.0, 3703.0, 4181.0, 4811.0, 5739.0, 6893.0,
        ];
        let scale = match self.piece {
            DrumPiece::Crash => 0.86,
            DrumPiece::Ride | DrumPiece::RideBell => 1.0,
            DrumPiece::PedalHat => 1.52,
            _ => 1.46,
        };
        let ride = matches!(self.piece, DrumPiece::Ride | DrumPiece::RideBell);
        let bell = self.piece == DrumPiece::RideBell;
        for index in 0..METAL_MODES {
            // Uneven closely spaced modes create beating. Jitter is part of
            // the plate geometry and is identical for bow/bell articulations;
            // velocity and round robin vary contact strengths, not the plate.
            let base = if let Some(&frequency) = RIDE_PLATE.get(index) {
                frequency
            } else {
                let position =
                    (index - RIDE_PLATE.len()) as f32 / (METAL_MODES - RIDE_PLATE.len() - 1) as f32;
                let mut geometry_seed = (index as u32 + 1).wrapping_mul(0x517c_c1b7);
                350.0 + 15900.0 * position.powf(1.18) + random(&mut geometry_seed) * 21.0
            };
            let frequency = base * scale * pitch;
            let cutoff = match self.piece {
                DrumPiece::Crash => 4800.0 + 1800.0 * brightness,
                DrumPiece::OpenHat => 6600.0 + 2400.0 * brightness,
                DrumPiece::ClosedHat | DrumPiece::PedalHat => 8500.0 + 3600.0 * brightness,
                _ => 8200.0 + 4300.0 * brightness,
            };
            let edge = 1.0 / (1.0 + (frequency / cutoff).powi(6));
            let low_body = 0.42 + settings.body * gaussian(base, 1400.0, 1000.0);
            let excitation = if bell {
                0.06 + 2.35 * gaussian(base, 2700.0, 850.0) + 3.25 * gaussian(base, 4800.0, 750.0)
            } else if ride {
                0.55 + 1.25 * gaussian(base, 3500.0, 1150.0)
            } else if self.piece == DrumPiece::OpenHat {
                0.28 + 2.8 * gaussian(base, 480.0, 155.0) + 1.15 * gaussian(base, 3700.0, 2000.0)
            } else if matches!(self.piece, DrumPiece::ClosedHat | DrumPiece::PedalHat) {
                (0.28 + 1.55 * gaussian(frequency, 6000.0, 2300.0))
                    * (0.10 + 0.90 * ((frequency - 750.0) / 1800.0).clamp(0.0, 1.0))
            } else {
                0.40 + 1.90 * gaussian(frequency, 4300.0, 1800.0)
            };
            let mut amplitude = 0.0175 * low_body * excitation * edge;
            if index < RIDE_PLATE.len() && ride {
                amplitude *= if bell && (7..=17).contains(&index) {
                    2.9
                } else if !bell && [2, 3, 8, 10, 12, 13, 14].contains(&index) {
                    3.2
                } else {
                    1.0
                };
            }
            // High modes lose energy first; differently damped neighboring
            // modes continuously change the shimmer throughout the tail.
            let frequency_damping = match self.piece {
                DrumPiece::RideBell => 0.95 + 0.10 * (base / 3900.0).powf(0.65),
                DrumPiece::Ride => 0.90 + 0.18 * (base / 3900.0).powf(0.65),
                DrumPiece::ClosedHat | DrumPiece::PedalHat | DrumPiece::OpenHat => {
                    0.90 + 0.12 * (base / 3900.0).powf(0.65)
                }
                _ => 0.90 + 0.38 * (base / 3900.0).powf(0.65) + 0.38 * (frequency / 6500.0).powi(2),
            };
            let damping = t60 / frequency_damping;
            let amplitude = amplitude * (1.0 + random(&mut self.noise) * contact);
            let phase = random(&mut self.noise) * PI;
            self.metal.add(frequency, damping, amplitude, phase, rate);
        }
        let high_pass = if self.piece == DrumPiece::Crash {
            430.0
        } else if matches!(self.piece, DrumPiece::Ride | DrumPiece::RideBell) {
            720.0
        } else {
            1800.0
        };
        self.color = NoiseColor::new(high_pass * pitch, 3200.0 + brightness * 12500.0, rate);
        self.attack_color = NoiseColor::new(
            1700.0,
            if self.piece == DrumPiece::Crash {
                3500.0 + 2000.0 * brightness
            } else {
                5000.0 + 9500.0 * brightness
            },
            rate,
        );
        self.bands = [
            BandPass::new(2700.0 * scale * pitch, 0.85, rate),
            BandPass::new(6300.0 * scale * pitch, 0.6, rate),
        ];
        self.noise_gain = match self.piece {
            DrumPiece::Crash => 0.53 + 0.38 * brightness,
            DrumPiece::Ride => 0.18 + 0.17 * brightness,
            DrumPiece::RideBell => 0.045 + 0.09 * brightness,
            DrumPiece::PedalHat => 0.64 + 0.28 * brightness,
            _ => 0.48 + 0.38 * brightness,
        };
        self.attack_gain = 0.22 + 0.65 * settings.attack;
        if self.piece == DrumPiece::Crash {
            self.attack_gain *= 0.12;
        } else if matches!(self.piece, DrumPiece::ClosedHat | DrumPiece::PedalHat) {
            self.attack_gain *= 0.46;
        } else if self.piece == DrumPiece::RideBell {
            self.attack_gain *= 0.65;
        }
        self.residual_color = if self.piece == DrumPiece::Crash {
            [
                NoiseColor::softened(650.0, 3600.0 + brightness * 500.0, rate),
                NoiseColor::softened(1700.0, 4300.0 + brightness * 600.0, rate),
                NoiseColor::softened(5500.0, 6000.0 + brightness * 600.0, rate),
            ]
        } else if self.piece == DrumPiece::OpenHat {
            [
                NoiseColor::new(1200.0, 4200.0 + brightness * 800.0, rate),
                NoiseColor::new(2500.0, 6000.0 + brightness * 1200.0, rate),
                NoiseColor::new(6000.0, 8500.0 + brightness * 1500.0, rate),
            ]
        } else {
            [
                NoiseColor::new(high_pass, 3900.0 + brightness * 1800.0, rate),
                NoiseColor::new(2600.0, 7700.0 + brightness * 2800.0, rate),
                NoiseColor::new(6500.0, 12000.0 + brightness * 6000.0, rate),
            ]
        };
        self.residual_envelope = [1.0; 3];
        let residual_times = if matches!(
            self.piece,
            DrumPiece::ClosedHat | DrumPiece::PedalHat | DrumPiece::OpenHat
        ) {
            [0.90, 0.78, 0.53]
        } else {
            [0.85, 0.70, 0.40]
        };
        self.residual_decay = residual_times.map(|factor| decay_coefficient(t60 * factor, rate));
        if self.piece == DrumPiece::Crash {
            self.bloom = 0.02;
            self.upper_bloom = 0.0;
            let velocity = self.velocity_gain.powf(1.0 / 1.32).min(1.0);
            let rise_seconds = 0.020 + 0.045 * velocity * velocity;
            self.bloom_step = 1.0 - (-1.0 / (rate * rise_seconds)).exp();
            let upper_rise_seconds = 0.040 + 0.135 * velocity * velocity;
            self.upper_bloom_step = 1.0 - (-1.0 / (rate * upper_rise_seconds)).exp();
        } else if matches!(
            self.piece,
            DrumPiece::ClosedHat | DrumPiece::PedalHat | DrumPiece::OpenHat
        ) {
            self.bloom = 0.0;
            self.bloom_step = 1.0
                - (-1.0
                    / (rate
                        * if self.piece == DrumPiece::OpenHat {
                            0.020
                        } else {
                            0.004
                        }))
                .exp();
        }
    }

    fn fade(&mut self, samples: u32) {
        if self.fade_total == 0 || samples < self.fade_remaining {
            self.fade_remaining = samples.max(1);
            self.fade_total = self.fade_remaining;
        }
    }

    fn next(&mut self) -> f32 {
        if !self.active {
            return 0.0;
        }
        if self.control_clock == 0 && self.sweep > 0.00001 {
            // Kick tension falls fastest; tom/snare have a much smaller pitch
            // relaxation. Updating only the two low modes is inexpensive and
            // keeps the woody upper strike detail stable.
            for mode in &mut self.modes[..self.mode_count.min(3)] {
                mode.sweep(self.sweep);
            }
        }
        self.control_clock = (self.control_clock + 1) & 15;
        self.sweep *= self.sweep_decay;
        if self.sweep < 1.0e-20 {
            self.sweep = 0.0;
        }
        let mut modal = 0.0;
        for mode in &mut self.modes[..self.mode_count] {
            modal += mode.next();
        }
        modal += if self.piece == DrumPiece::Crash {
            self.metal
                .next_shaped(0.035 + self.bloom * 0.965, self.upper_bloom)
        } else {
            self.metal.next()
        };
        let noise = random(&mut self.noise);
        let colored = self.color.next(noise);
        let metallic = self.piece.is_metal();
        let snare = self.piece == DrumPiece::Snare;
        let wire = if metallic || snare {
            let mut residual = [0.0; 3];
            for (index, sample) in residual.iter_mut().enumerate() {
                let input = random(&mut self.noise);
                *sample = self.residual_color[index].next(input) * self.residual_envelope[index];
                self.residual_envelope[index] *= self.residual_decay[index];
                if self.residual_envelope[index] < 1.0e-20 {
                    self.residual_envelope[index] = 0.0;
                }
            }
            if snare {
                // A positive head crossing can initiate one short collision
                // packet, followed by a minimum free-flight interval. The
                // excitation depends on head velocity and lasts 0.3–1.7 ms;
                // it is not a per-sample thresholded white-noise generator.
                let head_velocity = modal - self.previous_head;
                let crossing = modal > 0.0 && self.previous_head <= 0.0;
                self.previous_head = modal;
                self.contact_gap = self.contact_gap.saturating_sub(1);
                if self.strike_frame >= self.wire_delay
                    && self.contact_gap == 0
                    && crossing
                    && head_velocity > 0.00004
                    && noise > -0.35
                {
                    let contact_length = 0.0003 + (noise + 1.0) * 0.0007;
                    self.contact_hold = (self.rate * contact_length).ceil() as u32;
                    self.contact_gap = self.contact_hold + (self.rate * 0.0014).ceil() as u32;
                    self.contact_envelope = (0.32 + head_velocity * 20.0).min(1.5);
                    self.contact_packets = self.contact_packets.saturating_add(1);
                }
                let contact = if self.contact_hold > 0 {
                    self.contact_hold -= 1;
                    let excitation = noise * self.contact_envelope;
                    self.contact_envelope *= self.contact_decay;
                    excitation
                } else {
                    self.contact_envelope = 0.0;
                    0.0
                };
                let mut ringing = 0.0;
                for (index, band) in self.contact_bands.iter_mut().enumerate() {
                    ringing += band.next(contact) * [0.30, 0.65, 0.85, 0.22][index];
                }
                let membrane = 0.52 + (modal * 3.4).abs().min(1.1);
                (residual[0] * 0.68 + residual[1] * 0.82 + residual[2] * 0.08) * membrane
                    + ringing * self.noise_envelope * (0.65 + membrane * 0.35)
            } else if self.piece == DrumPiece::Crash {
                (residual[0] * 0.75 * self.bloom
                    + residual[1] * 1.25 * self.upper_bloom
                    + residual[2] * 0.08 * self.upper_bloom)
                    * (0.85 + (modal * 2.0).abs().min(0.30))
            } else if self.piece == DrumPiece::OpenHat {
                (residual[0] * 0.74 + residual[1] * 0.85 + residual[2] * 0.25)
                    * (0.85 + (modal * 2.0).abs().min(0.30))
            } else if matches!(self.piece, DrumPiece::ClosedHat | DrumPiece::PedalHat) {
                (residual[0] * 0.42 + residual[1] * 0.92 + residual[2] * 0.65)
                    * (0.85 + (modal * 2.0).abs().min(0.30))
            } else {
                (residual[0] * 0.82 + residual[1] * 0.88 + residual[2] * 0.9)
                    * (0.85 + (modal * 2.0).abs().min(0.30))
            }
        } else {
            let band1 = self.bands[0].next(colored);
            let band2 = self.bands[1].next(colored);
            (colored + 0.34 * band1 + 0.22 * band2) * self.noise_envelope
        };
        if self.strike_frame >= self.wire_delay {
            self.bloom += self.bloom_step * (1.0 - self.bloom);
            self.upper_bloom += self.upper_bloom_step * (1.0 - self.upper_bloom);
        }
        let transient = self.attack_color.next(noise) * self.attack_envelope * self.attack_gain;
        let wash = wire
            * self.noise_gain
            * if self.piece == DrumPiece::Crash {
                1.0
            } else {
                self.bloom
            };
        self.noise_envelope *= self.noise_decay;
        self.attack_envelope *= self.attack_decay;
        if self.attack_envelope < 1.0e-20 {
            self.attack_envelope = 0.0;
        }
        self.attack_ramp = (self.attack_ramp + self.attack_step).min(1.0);
        self.strike_frame = self.strike_frame.saturating_add(1);
        let fade = if self.fade_total == 0 {
            1.0
        } else {
            self.fade_remaining as f32 / self.fade_total as f32
        };
        let value = (modal + transient + wash) * self.velocity_gain * self.attack_ramp * fade;
        self.samples_left = self.samples_left.saturating_sub(1);
        if self.fade_total != 0 {
            self.fade_remaining = self.fade_remaining.saturating_sub(1);
        }
        if self.samples_left == 0 || (self.fade_total != 0 && self.fade_remaining == 0) {
            self.active = false;
        }
        value
    }
}

struct RoomLine {
    buffer: Vec<f32>,
    index: usize,
    delay: f32,
    delay_target: usize,
    damp: f32,
    feedback: f32,
    feedback_target: f32,
}

struct Room {
    lines: [RoomLine; 4],
    rate: f32,
    low_pass: f32,
    smoothing: f32,
}

impl Room {
    const TIMES: [f32; 4] = [0.0137, 0.0179, 0.0227, 0.0293];

    fn new(rate: f32, size: f32) -> Self {
        let mut room = Self {
            lines: Self::TIMES.map(|time| RoomLine {
                buffer: vec![0.0; (time * 1.8 * rate).ceil() as usize + 2],
                index: 0,
                delay: 1.0,
                delay_target: 1,
                damp: 0.0,
                feedback: 0.0,
                feedback_target: 0.0,
            }),
            rate,
            low_pass: 0.0,
            smoothing: 1.0 - (-1.0 / (rate * 0.04)).exp(),
        };
        room.configure(size);
        for line in &mut room.lines {
            line.delay = line.delay_target as f32;
            line.feedback = line.feedback_target;
        }
        room
    }

    fn configure(&mut self, size: f32) {
        self.low_pass =
            1.0 - (-TAU * (6200.0 - 3000.0 * size).min(self.rate * 0.4) / self.rate).exp();
        let t60 = 0.16 + 0.9 * size;
        for (line, time) in self.lines.iter_mut().zip(Self::TIMES) {
            line.delay_target = ((time * (0.6 + 1.2 * size) * self.rate).round() as usize)
                .clamp(1, line.buffer.len() - 1);
            line.feedback_target = decay_coefficient(t60, self.rate).powi(line.delay_target as i32);
        }
    }

    #[inline]
    fn next(&mut self, input: [f32; 2]) -> [f32; 2] {
        let mut delayed = [0.0; 4];
        for (index, line) in self.lines.iter_mut().enumerate() {
            // Interpolated taps and a 40 ms glide keep an edited room size
            // from jumping abruptly to unrelated samples in a ringing tank.
            line.delay += self.smoothing * (line.delay_target as f32 - line.delay);
            line.feedback += self.smoothing * (line.feedback_target - line.feedback);
            let integer_delay = line.delay.floor() as usize;
            let fraction = line.delay - integer_delay as f32;
            let tap = (line.index + line.buffer.len() - integer_delay) % line.buffer.len();
            let older = if tap == 0 {
                line.buffer.len() - 1
            } else {
                tap - 1
            };
            let sample = line.buffer[tap] * (1.0 - fraction) + line.buffer[older] * fraction;
            line.damp += self.low_pass * (sample - line.damp);
            if line.damp.abs() < 1.0e-20 {
                line.damp = 0.0;
            }
            delayed[index] = line.damp;
        }
        let sum = delayed.iter().sum::<f32>() * 0.5;
        let injection = [
            input[0] * 0.5,
            input[1] * 0.5,
            (input[0] + input[1]) * 0.25,
            (input[0] - input[1]) * 0.25,
        ];
        for (index, line) in self.lines.iter_mut().enumerate() {
            // Orthogonal Householder scattering, with strictly lossy loops.
            line.buffer[line.index] = injection[index] + (sum - delayed[index]) * line.feedback;
            line.index += 1;
            if line.index == line.buffer.len() {
                line.index = 0;
            }
        }
        [
            (delayed[0] + delayed[1] - delayed[2] - delayed[3]) * 0.55,
            (delayed[0] - delayed[1] + delayed[2] - delayed[3]) * 0.55,
        ]
    }

    fn clear(&mut self) {
        for line in &mut self.lines {
            line.buffer.fill(0.0);
            line.index = 0;
            line.damp = 0.0;
            line.delay = line.delay_target as f32;
            line.feedback = line.feedback_target;
        }
    }
}

pub struct DrumSynth {
    settings: DrumSettings,
    rate: f32,
    voices: [Voice; DRUM_POLYPHONY],
    age: u64,
    room: Room,
    mix: [[f32; 2]; 12],
    mix_target: [[f32; 2]; 12],
    gain: f32,
    gain_target: f32,
    room_mix: f32,
    width: f32,
    smoothing: f32,
    volume: f32,
    expression: f32,
    previous_input: [f32; 2],
    dc_state: [f32; 2],
    dc_coefficient: f32,
}

impl DrumSynth {
    /// Defensively clamp rates to the same 8..384 kHz range as Noctave Synth.
    /// The project/audio contract validates rates before replacing a source.
    pub fn new(settings: &DrumSettings, sample_rate: u32) -> Self {
        let settings = settings.normalized();
        let rate = sample_rate.clamp(8000, 384000) as f32;
        let mix = Self::piece_mix(&settings);
        let gain = db_gain(settings.output_db);
        Self {
            room: Room::new(rate, settings.room_size),
            rate,
            voices: [Voice::default(); DRUM_POLYPHONY],
            age: 0,
            mix,
            mix_target: mix,
            gain,
            gain_target: gain,
            room_mix: settings.room_mix,
            width: settings.width,
            settings,
            smoothing: 1.0 - (-1.0 / (rate * 0.008)).exp(),
            volume: 1.0,
            expression: 1.0,
            previous_input: [0.0; 2],
            dc_state: [0.0; 2],
            dc_coefficient: (-TAU * 12.0 / rate).exp(),
        }
    }

    fn piece_mix(settings: &DrumSettings) -> [[f32; 2]; 12] {
        settings.pieces.map(|piece| {
            let pan = piece.pan * settings.width;
            let gain = db_gain(piece.level_db);
            [
                ((1.0 - pan) * 0.5).sqrt() * gain,
                ((1.0 + pan) * 0.5).sqrt() * gain,
            ]
        })
    }

    /// Shape/tension/decay controls affect future strikes. Live level and pan
    /// changes glide over 8 ms so editing does not cut a ringing cymbal.
    pub fn update(&mut self, settings: &DrumSettings) {
        let settings = settings.normalized();
        self.mix_target = Self::piece_mix(&settings);
        self.gain_target = db_gain(settings.output_db);
        if settings.room_size != self.settings.room_size {
            self.room.configure(settings.room_size);
        }
        self.settings = settings;
    }

    pub fn active_voice_count(&self) -> usize {
        self.voices.iter().filter(|voice| voice.active).count()
    }

    /// Replace both buffers. Unsorted/equal-offset events keep caller order;
    /// events outside the common buffer length are ignored.
    pub fn process(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        events: &[(PluginNoteEvent, i32)],
    ) {
        left.fill(0.0);
        right.fill(0.0);
        let frames = left.len().min(right.len());
        let mut start = 0;
        while start < frames {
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
                .unwrap_or(frames);
            self.render(&mut left[start..end], &mut right[start..end]);
            start = end;
        }
    }

    fn event(&mut self, event: PluginNoteEvent, id: i32) {
        if !event.on
            || event.velocity == 0.0
            || !event.velocity.is_finite()
            || !(0.0..=1.0).contains(&event.velocity)
        {
            return;
        }
        let Some(piece) = DrumPiece::from_midi(event.note) else {
            return;
        };
        if matches!(piece, DrumPiece::ClosedHat | DrumPiece::PedalHat) {
            let samples = (self.rate * 0.007).ceil() as u32;
            for voice in &mut self.voices {
                if voice.active && voice.piece == DrumPiece::OpenHat {
                    voice.fade(samples);
                }
            }
        }
        let free = self.voices.iter().position(|voice| !voice.active);
        // A source ID owns a sequence/live key, not a unique one-shot voice:
        // repeated rides, crashes, and toms may ring over each other naturally.
        let index = free.unwrap_or_else(|| {
            self.voices
                .iter()
                .enumerate()
                .min_by(|(_, first), (_, second)| {
                    // Preserve a loud newly struck kick/snare; choose an already
                    // choked voice first, then the quietest late tail.
                    let first_fading = first.fade_total != 0;
                    let second_fading = second.fade_total != 0;
                    second_fading.cmp(&first_fading).then_with(|| {
                        let first_level = first.last[0].abs() + first.last[1].abs();
                        let second_level = second.last[0].abs() + second.last[1].abs();
                        first_level
                            .total_cmp(&second_level)
                            .then(first.age.cmp(&second.age))
                    })
                })
                .map(|(index, _)| index)
                .unwrap_or(0)
        });
        let old = self.voices[index];
        self.age = self.age.wrapping_add(1);
        let mut voice = Voice::strike(
            piece,
            self.settings.pieces[piece.index()],
            self.settings.humanize,
            event.velocity,
            self.rate,
            self.age,
            id,
        );
        if old.active {
            voice.steal_tail = old.last;
            voice.steal_remaining = STEAL_FADE;
        }
        self.voices[index] = voice;
    }

    fn render(&mut self, left: &mut [f32], right: &mut [f32]) {
        for (left, right) in left.iter_mut().zip(right) {
            for (mix, target) in self.mix.iter_mut().zip(self.mix_target) {
                for channel in 0..2 {
                    mix[channel] += self.smoothing * (target[channel] - mix[channel]);
                }
            }
            self.gain += self.smoothing * (self.gain_target - self.gain);
            self.room_mix += self.smoothing * (self.settings.room_mix - self.room_mix);
            self.width += self.smoothing * (self.settings.width - self.width);
            let mut dry = [0.0; 2];
            for voice in &mut self.voices {
                if !voice.active {
                    continue;
                }
                let sample = voice.next();
                let mix = self.mix[voice.piece.index()];
                let mut output = [sample * mix[0], sample * mix[1]];
                if voice.steal_remaining > 0 {
                    let fade = voice.steal_remaining as f32 / STEAL_FADE as f32;
                    output[0] += voice.steal_tail[0] * fade;
                    output[1] += voice.steal_tail[1] * fade;
                    voice.steal_remaining -= 1;
                }
                voice.last = output;
                dry[0] += output[0];
                dry[1] += output[1];
            }
            let wet = self.room.next(dry);
            let mid = (wet[0] + wet[1]) * 0.5;
            let side = (wet[0] - wet[1]) * 0.5 * self.width;
            let room_gain = self.room_mix * 0.85;
            let dry_gain = 1.0 - self.room_mix * 0.20;
            let sum = [
                dry[0] * dry_gain + (mid + side) * room_gain,
                dry[1] * dry_gain + (mid - side) * room_gain,
            ];
            let gain = self.gain * self.volume * self.expression;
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

    /// Clear ringing pieces, room, controller state, and variation seed. Fresh
    /// offline rendering is therefore reproducible regardless of block size.
    pub fn panic(&mut self) {
        self.voices.fill(Voice::default());
        self.age = 0;
        self.room.clear();
        self.previous_input = [0.0; 2];
        self.dc_state = [0.0; 2];
        self.volume = 1.0;
        self.expression = 1.0;
        self.mix = self.mix_target;
        self.gain = self.gain_target;
        self.room_mix = self.settings.room_mix;
        self.width = self.settings.width;
    }

    /// A short smooth cleanup for removed clips/changed sources. Ordinary
    /// musical note-off is ignored, as acoustic drum strikes are one-shots.
    pub fn release_voices(&mut self, ids: &HashSet<i32>) {
        let samples = (self.rate * 0.008).ceil() as u32;
        for voice in &mut self.voices {
            if voice.active && ids.contains(&voice.id) {
                voice.fade(samples);
            }
        }
    }

    pub fn control_change(&mut self, controller: u8, value: u8) {
        if controller > 127 || value > 127 {
            return;
        }
        match controller {
            7 => self.volume = f32::from(value) / 127.0,
            11 => self.expression = f32::from(value) / 127.0,
            120 => self.panic(),
            121 => {
                self.volume = 1.0;
                self.expression = 1.0;
            }
            123 => {
                let samples = (self.rate * 0.008).ceil() as u32;
                for voice in &mut self.voices {
                    if voice.active {
                        voice.fade(samples);
                    }
                }
            }
            // Sustain and melodic modulation do not alter the acoustic kit.
            _ => {}
        }
    }

    /// General MIDI percussion preserves its tuning under melodic bend.
    /// Individual piece tuning is controlled explicitly by saved kit settings.
    pub fn pitch_bend(&mut self, _value: u16) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(piece: DrumPiece, velocity: f32, offset: usize, id: i32) -> (PluginNoteEvent, i32) {
        (
            PluginNoteEvent {
                note: piece.midi_note(),
                velocity,
                on: true,
                offset,
            },
            id,
        )
    }

    fn dry() -> DrumSettings {
        DrumSettings {
            room_mix: 0.0,
            humanize: 0.0,
            width: 0.0,
            ..DrumSettings::default()
        }
    }

    fn render(
        settings: &DrumSettings,
        rate: u32,
        frames: usize,
        block: usize,
        events: &[(PluginNoteEvent, i32)],
    ) -> [Vec<f32>; 2] {
        let mut engine = DrumSynth::new(settings, rate);
        let mut output = [vec![0.0; frames], vec![0.0; frames]];
        for start in (0..frames).step_by(block) {
            let end = (start + block).min(frames);
            let local: Vec<_> = events
                .iter()
                .filter_map(|&(mut event, id)| {
                    if event.offset >= start && event.offset < end {
                        event.offset -= start;
                        Some((event, id))
                    } else {
                        None
                    }
                })
                .collect();
            let [left, right] = &mut output;
            engine.process(&mut left[start..end], &mut right[start..end], &local);
        }
        output
    }

    fn rms(samples: &[f32]) -> f32 {
        (samples.iter().map(|sample| sample * sample).sum::<f32>() / samples.len() as f32).sqrt()
    }

    fn spectrum(samples: &[f32]) -> Vec<f32> {
        let size = samples.len().next_power_of_two();
        let mut buffer = vec![[0.0_f32; 2]; size];
        for (index, &sample) in samples.iter().enumerate() {
            let window = 0.5 - 0.5 * (TAU * index as f32 / (samples.len() - 1) as f32).cos();
            buffer[index][0] = sample * window;
        }
        // Test-only radix-two FFT keeps spectral assertions independent of
        // production DSP and avoids a runtime dependency solely for tests.
        let mut reversed = 0;
        for index in 1..size {
            let mut bit = size >> 1;
            while reversed & bit != 0 {
                reversed ^= bit;
                bit >>= 1;
            }
            reversed ^= bit;
            if index < reversed {
                buffer.swap(index, reversed);
            }
        }
        let mut length = 2;
        while length <= size {
            let angle = -TAU / length as f32;
            let root = [angle.cos(), angle.sin()];
            for start in (0..size).step_by(length) {
                let mut rotation = [1.0_f32, 0.0_f32];
                for offset in 0..length / 2 {
                    let first = buffer[start + offset];
                    let second = buffer[start + offset + length / 2];
                    let transformed = [
                        second[0] * rotation[0] - second[1] * rotation[1],
                        second[0] * rotation[1] + second[1] * rotation[0],
                    ];
                    buffer[start + offset] = [first[0] + transformed[0], first[1] + transformed[1]];
                    buffer[start + offset + length / 2] =
                        [first[0] - transformed[0], first[1] - transformed[1]];
                    rotation = [
                        rotation[0] * root[0] - rotation[1] * root[1],
                        rotation[0] * root[1] + rotation[1] * root[0],
                    ];
                }
            }
            length *= 2;
        }
        buffer[..size / 2]
            .iter()
            .map(|value| value[0] * value[0] + value[1] * value[1])
            .collect()
    }

    fn energy_between(spectrum: &[f32], rate: f32, low: f32, high: f32) -> f32 {
        let bin_hz = rate / (spectrum.len() * 2) as f32;
        spectrum
            .iter()
            .enumerate()
            .filter(|(index, _)| {
                let frequency = *index as f32 * bin_hz;
                frequency >= low && frequency <= high
            })
            .map(|(_, value)| *value)
            .sum()
    }

    #[test]
    fn all_presets_are_valid_complete_original_settings() {
        assert_eq!(DRUM_RENDER_VERSION, 3);
        assert_eq!(
            DrumSettings::default(),
            DrumPreset::NaturalStudio.settings()
        );
        for preset in DrumPreset::ALL {
            let settings = preset.settings();
            settings.validate().unwrap();
            assert_eq!(settings.normalized(), settings);
            assert_eq!(settings.matching_preset(), Some(preset));
            assert!(settings.tail_seconds() > 3.0 && settings.tail_seconds() < 20.0);
            let json = serde_json::to_vec(&settings).unwrap();
            assert_eq!(
                serde_json::from_slice::<DrumSettings>(&json).unwrap(),
                settings
            );
        }
        let mut custom = DrumPreset::Djent.settings();
        custom.preset = Some(DrumPreset::Jazz);
        assert_eq!(custom.matching_preset(), Some(DrumPreset::Djent));
        custom.pieces[DrumPiece::Snare.index()].decay += 0.01;
        assert_eq!(custom.matching_preset(), None);
    }

    #[test]
    fn settings_reject_invalid_and_normalize_defensively() {
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -13.0, 13.0] {
            let mut settings = dry();
            settings.pieces[3].tuning_semitones = bad;
            assert!(settings.validate().is_err());
            settings.normalized().validate().unwrap();
        }
        let mut settings = dry();
        settings.room_mix = 1.01;
        assert!(settings.validate().is_err());
        settings.room_mix = 1.0;
        settings.output_db = -36.0;
        settings.pieces.fill(DrumPieceSettings {
            tuning_semitones: -12.0,
            decay: 0.2,
            body: 0.0,
            attack: 0.0,
            brightness: 0.0,
            level_db: -24.0,
            pan: -1.0,
        });
        settings.validate().unwrap();
        assert_eq!(settings.normalized(), settings);
        settings.pieces.fill(DrumPieceSettings {
            tuning_semitones: 12.0,
            decay: 3.0,
            body: 1.0,
            attack: 1.0,
            brightness: 1.0,
            level_db: 6.0,
            pan: 1.0,
        });
        settings.output_db = 6.0;
        settings.validate().unwrap();
        assert_eq!(settings.normalized(), settings);
    }

    #[test]
    fn portable_preset_is_atomic_bounded_and_validated() {
        let directory =
            std::env::temp_dir().join(format!("noctave-drums-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join("kit.json");
        let mut settings = DrumPreset::Shoegaze.settings();
        settings.pieces[2].level_db = -3.7;
        save_preset(&settings, &path).unwrap();
        assert_eq!(load_preset(&path).unwrap(), settings);
        let original = std::fs::read(&path).unwrap();
        settings.pieces[2].decay = f32::NAN;
        assert!(save_preset(&settings, &path).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), original);
        std::fs::write(&path, vec![b' '; 65537]).unwrap();
        assert!(load_preset(&path).unwrap_err().contains("64 KiB"));
        std::fs::write(&path, b"{}").unwrap();
        assert!(load_preset(&path).is_err());
        std::fs::remove_file(&path).unwrap();
        std::fs::remove_dir(&directory).unwrap();
    }

    #[test]
    fn gm_aliases_and_unsupported_notes_are_explicit() {
        for piece in DrumPiece::ALL {
            assert_eq!(DrumPiece::from_midi(piece.midi_note()), Some(piece));
        }
        for (note, piece) in [
            (35, DrumPiece::Kick),
            (40, DrumPiece::Snare),
            (43, DrumPiece::LowTom),
            (45, DrumPiece::MidTom),
            (48, DrumPiece::HighTom),
            (57, DrumPiece::Crash),
            (59, DrumPiece::Ride),
        ] {
            assert_eq!(DrumPiece::from_midi(note), Some(piece));
        }
        assert_eq!(DrumPiece::from_midi(60), None);
        let unknown = (
            PluginNoteEvent {
                note: 60,
                velocity: 1.0,
                on: true,
                offset: 0,
            },
            1,
        );
        assert!(
            render(&dry(), 48000, 512, 128, &[unknown])[0]
                .iter()
                .all(|sample| *sample == 0.0)
        );
    }

    #[test]
    fn every_articulation_is_audible_finite_and_has_headroom() {
        for piece in DrumPiece::ALL {
            let output = render(&dry(), 48000, 12000, 128, &[hit(piece, 0.9, 0, 1)]);
            let peak = output[0]
                .iter()
                .copied()
                .map(f32::abs)
                .fold(0.0_f32, f32::max);
            let energy = rms(&output[0][..6000]);
            assert!(peak > 0.025 && peak < 0.88, "{} peak {peak}", piece.name());
            assert!(energy > 0.003, "{} rms {energy}", piece.name());
            assert!(
                output
                    .iter()
                    .flatten()
                    .all(|sample| sample.is_finite() && sample.abs() <= 1.0)
            );
        }
    }

    #[test]
    fn kick_body_is_low_and_cymbals_are_broadband_instead_of_pitched_beeps() {
        let settings = dry();
        let kick = render(
            &settings,
            48000,
            16384,
            128,
            &[hit(DrumPiece::Kick, 0.9, 0, 1)],
        );
        let kick_spectrum = spectrum(&kick[0]);
        let low = energy_between(&kick_spectrum, 48000.0, 35.0, 250.0);
        let high = energy_between(&kick_spectrum, 48000.0, 1000.0, 18000.0);
        assert!(low > high * 8.0, "kick low {low}, high {high}");
        for piece in [DrumPiece::ClosedHat, DrumPiece::Crash, DrumPiece::Ride] {
            let output = render(&settings, 48000, 16384, 128, &[hit(piece, 0.9, 0, 1)]);
            let spectrum = spectrum(&output[0]);
            let total = spectrum.iter().sum::<f32>();
            let max_bin = spectrum.iter().copied().fold(0.0_f32, f32::max);
            let high = energy_between(&spectrum, 48000.0, 1800.0, 16000.0);
            assert!(
                max_bin / total < 0.18,
                "{} is excessively tonal: {}",
                piece.name(),
                max_bin / total
            );
            assert!(
                high / total > 0.35,
                "{} lacks metallic spectrum: {}",
                piece.name(),
                high / total
            );
        }
    }

    #[test]
    fn tom_contains_coupled_head_air_pair_and_correct_tuning() {
        let mut settings = dry();
        let tom = &mut settings.pieces[DrumPiece::MidTom.index()];
        tom.attack = 0.0;
        tom.body = 1.0;
        tom.brightness = 1.0;
        let output = render(
            &settings,
            48000,
            16384,
            128,
            &[hit(DrumPiece::MidTom, 0.9, 0, 1)],
        );
        let tom_spectrum = spectrum(&output[0][2400..]);
        let inharmonic = energy_between(&tom_spectrum, 48000.0, 235.0, 251.0)
            + energy_between(&tom_spectrum, 48000.0, 252.0, 266.0);
        let harmonics = energy_between(&tom_spectrum, 48000.0, 270.0, 280.0)
            + energy_between(&tom_spectrum, 48000.0, 405.0, 417.0);
        assert!(
            inharmonic > harmonics * 5.0,
            "coupled head / air modes {inharmonic}, harmonic leakage {harmonics}"
        );
        let body = energy_between(&tom_spectrum, 48000.0, 129.0, 145.0);
        assert!(
            inharmonic > body * 0.04,
            "the coupled head pair must survive the initial contact"
        );
        let strongest = tom_spectrum
            .iter()
            .enumerate()
            .max_by(|(_, a), (_, b)| a.total_cmp(b))
            .unwrap()
            .0;
        let peak_frequency = strongest as f32 * 48000.0 / (tom_spectrum.len() * 2) as f32;
        assert!(
            (peak_frequency - 137.0).abs() < 5.0,
            "tom fundamental {peak_frequency}"
        );
        settings.pieces[DrumPiece::MidTom.index()].tuning_semitones = 12.0;
        let raised = render(
            &settings,
            48000,
            16384,
            128,
            &[hit(DrumPiece::MidTom, 0.9, 0, 1)],
        );
        let raised = spectrum(&raised[0][2400..]);
        let strongest = raised
            .iter()
            .enumerate()
            .max_by(|(_, a), (_, b)| a.total_cmp(b))
            .unwrap()
            .0;
        let frequency = strongest as f32 * 48000.0 / (raised.len() * 2) as f32;
        assert!(
            (frequency - 274.0).abs() < 6.0,
            "raised tom fundamental {frequency}"
        );
    }

    #[test]
    fn ride_bow_and_bell_share_plate_geometry_with_distinct_strike_spectra() {
        let settings = DrumPieceSettings::default();
        let bow = Voice::strike(DrumPiece::Ride, settings, 0.0, 0.9, 48000.0, 1, 1);
        let bell = Voice::strike(DrumPiece::RideBell, settings, 0.0, 0.9, 48000.0, 1, 1);
        assert_eq!(bow.metal.count, METAL_MODES);
        assert_eq!(bell.metal.count, METAL_MODES);
        for index in 0..METAL_MODES {
            let bow_angle = bow.metal.sine[index].atan2(bow.metal.cosine[index]);
            let bell_angle = bell.metal.sine[index].atan2(bell.metal.cosine[index]);
            assert!((bow_angle - bell_angle).abs() < 0.000001);
        }
        let bow = render(
            &dry(),
            48000,
            16384,
            128,
            &[hit(DrumPiece::Ride, 0.9, 0, 1)],
        );
        let bell = render(
            &dry(),
            48000,
            16384,
            128,
            &[hit(DrumPiece::RideBell, 0.9, 0, 1)],
        );
        let bow_spectrum = spectrum(&bow[0][720..12000]);
        let bell_spectrum = spectrum(&bell[0][720..12000]);
        let cup = energy_between(&bell_spectrum, 48000.0, 1800.0, 5500.0);
        let gong = energy_between(&bell_spectrum, 48000.0, 250.0, 800.0);
        assert!(cup > gong * 20.0, "bell cup {cup}, low gong {gong}");
        let bow_low =
            energy_between(&bow_spectrum, 48000.0, 250.0, 800.0) / bow_spectrum.iter().sum::<f32>();
        let bell_low = gong / bell_spectrum.iter().sum::<f32>();
        assert!(bow_low > bell_low * 4.0, "bow {bow_low}, bell {bell_low}");
    }

    #[test]
    fn vectorized_plate_matches_scalar_rotations_with_partial_final_groups() {
        for count in [0, 1, 2, 3, 4, 7, 31, 255, 256] {
            let mut vectorized = MetalBank::default();
            let mut modes = [Mode::default(); METAL_MODES];
            for (index, mode) in modes.iter_mut().enumerate().take(count) {
                let frequency = 270.0 + index as f32 * 67.0;
                let decay = 0.11 + index as f32 * 0.005;
                let amplitude = 0.012 / (1.0 + index as f32 * 0.012);
                let phase = index as f32 * 0.433;
                vectorized.add(frequency, decay, amplitude, phase, 48000.0);
                *mode = Mode::new(frequency, decay, amplitude, phase, 48000.0);
            }
            assert_eq!(vectorized.count, count);
            for (lower, upper) in [(1.0, 1.0), (0.85, 0.12), (0.12, 0.85)] {
                let mut shaped = vectorized;
                let mut scalar_modes = modes;
                for _ in 0..512 {
                    let mut lanes = [0.0; 4];
                    for (index, mode) in scalar_modes.iter_mut().enumerate().take(count) {
                        let gain = lower + shaped.upper_mix[index] * (upper - lower);
                        lanes[index % 4] += mode.next() * gain;
                    }
                    let scalar: f32 = lanes.into_iter().sum();
                    assert!(
                        (shaped.next_shaped(lower, upper) - scalar).abs() < 0.000001,
                        "mode count {count}, lower {lower}, upper {upper}"
                    );
                }
                assert!(shaped.real[count..].iter().all(|value| *value == 0.0));
                assert!(shaped.imaginary[count..].iter().all(|value| *value == 0.0));
                assert!(shaped.upper_mix[count..].iter().all(|value| *value == 0.0));
            }
        }
    }

    #[test]
    fn low_rate_plate_culls_high_modes_and_keeps_simd_padding_silent() {
        let mut voice = Voice::strike(
            DrumPiece::RideBell,
            DrumPieceSettings::default(),
            0.0,
            0.9,
            8000.0,
            1,
            1,
        );
        assert!(voice.metal.count > 4 && voice.metal.count < METAL_MODES);
        // The actual retained low-rate bank exercises a partially used SIMD
        // group, in addition to all boundary lengths tested above.
        assert_ne!(voice.metal.count % 4, 0);
        let count = voice.metal.count;
        for index in 0..count {
            let frequency = voice.metal.sine[index].atan2(voice.metal.cosine[index]) * 8000.0 / TAU;
            assert!(frequency <= 8000.0 * 0.43 + 0.01);
        }
        for _ in 0..8000 {
            assert!(voice.next().is_finite());
        }
        assert!(voice.metal.real[count..].iter().all(|value| *value == 0.0));
        assert!(
            voice.metal.imaginary[count..]
                .iter()
                .all(|value| *value == 0.0)
        );
        assert!(
            voice.metal.upper_mix[count..]
                .iter()
                .all(|value| *value == 0.0)
        );
    }

    #[test]
    fn cymbal_residual_darkens_and_crash_blooms_after_stick_contact() {
        let output = render(
            &dry(),
            48000,
            72000,
            128,
            &[hit(DrumPiece::Crash, 0.95, 0, 1)],
        );
        // Compare the developed wash to the later ring, after its upper
        // frequencies have bloomed; the stick is intentionally warmer.
        let early = spectrum(&output[0][14400..19200]);
        let late = spectrum(&output[0][52800..57600]);
        let high_fraction = |bins: &[f32]| {
            energy_between(bins, 48000.0, 6500.0, 16000.0) / bins.iter().sum::<f32>()
        };
        assert!(high_fraction(&early) > high_fraction(&late) * 1.5);
        let mut voice = Voice::strike(
            DrumPiece::Crash,
            DrumPieceSettings::default(),
            0.0,
            0.95,
            48000.0,
            1,
            1,
        );
        let initial = voice.bloom;
        for _ in 0..4800 {
            voice.next();
        }
        assert!(initial < 0.1 && voice.bloom > voice.upper_bloom);
        assert!(voice.upper_bloom > 0.4 && voice.upper_bloom < 0.7);
    }

    #[test]
    fn developed_crash_peak_follows_stick_and_avoids_excessive_upper_air() {
        let output = render(
            &dry(),
            48000,
            48000,
            128,
            &[hit(DrumPiece::Crash, 0.95, 0, 1)],
        );
        let peak_window = output[0]
            .chunks(240)
            .enumerate()
            .max_by(|(_, first), (_, second)| rms(first).total_cmp(&rms(second)))
            .unwrap()
            .0;
        let peak_seconds = peak_window as f32 * 0.005;
        assert!(
            (0.08..=0.45).contains(&peak_seconds),
            "crash RMS peak {peak_seconds} s"
        );
        let body = spectrum(&output[0][720..14400]);
        let total = body.iter().sum::<f32>();
        let presence = energy_between(&body, 48000.0, 2000.0, 8000.0) / total;
        let air = energy_between(&body, 48000.0, 8000.0, 24000.0) / total;
        assert!(presence > 0.55, "crash presence {presence}");
        assert!(air < 0.08, "crash upper air {air}");
    }

    #[test]
    fn snare_preserves_low_mid_shell_body_instead_of_upper_air_hiss() {
        let output = render(
            &dry(),
            48000,
            16384,
            128,
            &[hit(DrumPiece::Snare, 0.95, 0, 1)],
        );
        let body = spectrum(&output[0][720..14400]);
        let total = body.iter().sum::<f32>();
        let chest = energy_between(&body, 48000.0, 500.0, 1000.0) / total;
        let air = energy_between(&body, 48000.0, 8000.0, 24000.0) / total;
        let low = energy_between(&body, 48000.0, 20.0, 200.0) / total;
        assert!(chest > 0.10, "snare 500–1000 Hz body {chest}");
        assert!(air < 0.08, "snare upper air {air}");
        assert!(low < 0.10, "snare low membrane dominates body {low}");
    }

    #[test]
    fn snare_balance_retains_audible_wire_without_becoming_a_tom_or_hiss() {
        for velocity in [0.60, 0.95] {
            let output = render(
                &dry(),
                48000,
                16384,
                128,
                &[hit(DrumPiece::Snare, velocity, 0, 1)],
            );
            let body = spectrum(&output[0][720..14400]);
            let total = body.iter().sum::<f32>();
            let heads = energy_between(&body, 48000.0, 200.0, 500.0) / total;
            let shell = energy_between(&body, 48000.0, 500.0, 1000.0) / total;
            let wire = energy_between(&body, 48000.0, 1000.0, 8000.0) / total;
            let air = energy_between(&body, 48000.0, 8000.0, 24000.0) / total;
            assert!(
                (0.35..=0.65).contains(&heads),
                "snare head fraction {heads}, velocity {velocity}"
            );
            assert!(
                shell >= 0.10,
                "snare shell fraction {shell}, velocity {velocity}"
            );
            assert!(
                wire >= 0.20,
                "snare wire fraction {wire}, velocity {velocity}"
            );
            assert!(air < 0.08, "snare upper air {air}, velocity {velocity}");
        }
    }

    #[test]
    fn hat_and_bell_have_acoustic_length_rings_with_distinct_spectra() {
        for (piece, time_seconds, minimum_fraction) in [
            (DrumPiece::ClosedHat, 0.20, 0.045),
            (DrumPiece::OpenHat, 1.0, 0.040),
            (DrumPiece::RideBell, 1.0, 0.08),
        ] {
            let output = render(&dry(), 48000, 72000, 128, &[hit(piece, 0.95, 0, 1)]);
            let initial_peak = output[0][..12000]
                .chunks(240)
                .map(rms)
                .fold(0.0_f32, f32::max);
            let start = (time_seconds * 48000.0) as usize;
            let tail = rms(&output[0][start..start + 2400]);
            assert!(
                tail > initial_peak * minimum_fraction,
                "{} ring ratio {}",
                piece.name(),
                tail / initial_peak
            );
            if piece == DrumPiece::ClosedHat {
                let body = spectrum(&output[0][720..12000]);
                let total = body.iter().sum::<f32>();
                let low_plate = energy_between(&body, 48000.0, 500.0, 1000.0) / total;
                let sizzle = energy_between(&body, 48000.0, 4000.0, 8000.0) / total;
                assert!(
                    low_plate < 0.08 && sizzle > 0.25,
                    "closed hat low {low_plate}, sizzle {sizzle}"
                );
            }
        }
    }

    #[test]
    fn snare_wire_contact_follows_body_and_has_unequal_band_decays() {
        let mut voice = Voice::strike(
            DrumPiece::Snare,
            DrumPieceSettings::default(),
            0.0,
            0.9,
            48000.0,
            1,
            1,
        );
        for _ in 0..voice.wire_delay {
            voice.next();
        }
        assert_eq!(voice.bloom, 0.0);
        for _ in 0..480 {
            voice.next();
        }
        assert!(voice.bloom > 0.97);
        assert!(voice.residual_envelope[1] > voice.residual_envelope[0]);
        assert!(voice.residual_envelope[0] > voice.residual_envelope[2]);
        let output = render(
            &dry(),
            48000,
            16384,
            128,
            &[hit(DrumPiece::Snare, 0.95, 0, 1)],
        );
        let body = spectrum(&output[0][720..6000]);
        let membrane = energy_between(&body, 48000.0, 160.0, 580.0);
        let wires = energy_between(&body, 48000.0, 1500.0, 9500.0);
        assert!(membrane > wires * 0.3 && wires > membrane * 0.025);
    }

    #[test]
    fn snare_contact_packets_have_free_flight_gaps_and_stop_without_head_motion() {
        let mut voice = Voice::strike(
            DrumPiece::Snare,
            DrumPieceSettings::default(),
            0.0,
            0.95,
            48000.0,
            1,
            1,
        );
        let mut contact_frames = 0;
        for _ in 0..7200 {
            voice.next();
            contact_frames += usize::from(voice.contact_hold > 0);
        }
        assert!(voice.contact_packets > 3 && voice.contact_packets < 60);
        assert!(
            contact_frames > 30 && contact_frames < 7200 / 3,
            "contact duration {contact_frames}"
        );
        // A quiet stationary head cannot keep generating contact packets.
        voice.modes.fill(Mode::default());
        let previous_packets = voice.contact_packets;
        for _ in 0..2400 {
            voice.next();
        }
        assert_eq!(voice.contact_packets, previous_packets);
        assert_eq!(voice.contact_hold, 0);
        assert_eq!(voice.contact_envelope, 0.0);
    }

    #[test]
    fn kick_has_short_low_mid_punch_and_beater_above_sub_body() {
        let output = render(
            &dry(),
            48000,
            12000,
            128,
            &[hit(DrumPiece::Kick, 0.95, 0, 1)],
        );
        assert!(rms(&output[0][..480]) > rms(&output[0][6000..7920]) * 2.0);
        let transient = spectrum(&output[0][..1440]);
        let body = energy_between(&transient, 48000.0, 35.0, 100.0);
        let thump = energy_between(&transient, 48000.0, 100.0, 260.0);
        let beater = energy_between(&transient, 48000.0, 1800.0, 6500.0);
        assert!(thump > body * 0.08, "kick body {body}, low-mid {thump}");
        assert!(beater > body * 0.002, "kick body {body}, beater {beater}");
        let late = spectrum(&output[0][6000..7440]);
        assert!(beater > energy_between(&late, 48000.0, 1800.0, 6500.0) * 100.0);
    }

    #[test]
    fn velocity_changes_strike_spectrum_as_well_as_level() {
        let settings = dry();
        let soft = render(
            &settings,
            48000,
            12000,
            128,
            &[hit(DrumPiece::Snare, 0.3, 0, 1)],
        );
        let hard = render(
            &settings,
            48000,
            12000,
            128,
            &[hit(DrumPiece::Snare, 0.95, 0, 1)],
        );
        assert!(rms(&hard[0]) > rms(&soft[0]) * 3.5);
        let soft_spectrum = spectrum(&soft[0]);
        let hard_spectrum = spectrum(&hard[0]);
        let soft_presence = energy_between(&soft_spectrum, 48000.0, 3000.0, 16000.0)
            / soft_spectrum.iter().sum::<f32>();
        let hard_presence = energy_between(&hard_spectrum, 48000.0, 3000.0, 16000.0)
            / hard_spectrum.iter().sum::<f32>();
        assert!(
            hard_presence > soft_presence * 1.03,
            "soft {soft_presence}, hard {hard_presence}"
        );
    }

    #[test]
    fn open_hat_chokes_smoothly_with_closed_or_pedal_and_note_off_does_not_choke() {
        let settings = dry();
        let open = hit(DrumPiece::OpenHat, 0.9, 0, 7);
        let normal = render(&settings, 48000, 36000, 128, &[open]);
        let off = (
            PluginNoteEvent {
                on: false,
                offset: 500,
                ..open.0
            },
            open.1,
        );
        assert_eq!(normal, render(&settings, 48000, 36000, 127, &[open, off]));
        for piece in [DrumPiece::ClosedHat, DrumPiece::PedalHat] {
            let mut quiet_hat = settings.clone();
            quiet_hat.pieces[piece.index()].level_db = -24.0;
            let choked = render(
                &quiet_hat,
                48000,
                36000,
                128,
                &[open, hit(piece, 0.7, 12000, 8)],
            );
            assert!(rms(&choked[0][22000..]) < rms(&normal[0][22000..]) * 0.03);
            let max_step = choked[0][11990..12400]
                .windows(2)
                .map(|pair| (pair[1] - pair[0]).abs())
                .fold(0.0_f32, f32::max);
            assert!(max_step < 0.18, "choke jump {max_step}");
        }
    }

    #[test]
    fn sample_offsets_block_partition_and_round_robin_are_repeatable() {
        let settings = DrumPreset::Jazz.settings();
        let events = [
            hit(DrumPiece::Snare, 0.7, 2000, 5),
            hit(DrumPiece::OpenHat, 0.85, 33, 2),
            hit(DrumPiece::Kick, 0.9, 0, 1),
            hit(DrumPiece::ClosedHat, 0.7, 2000, 4),
            hit(DrumPiece::Snare, 0.7, 7000, 6),
            hit(DrumPiece::Crash, 0.8, 4096, 3),
        ];
        let reference = render(&settings, 48000, 16000, 16000, &events);
        for block in [1, 63, 127, 128, 257, 2048] {
            assert_eq!(
                reference,
                render(&settings, 48000, 16000, block, &events),
                "block {block}"
            );
        }
        let shifted = render(
            &dry(),
            48000,
            4096,
            128,
            &[hit(DrumPiece::Snare, 0.7, 111, 1)],
        );
        let immediate = render(
            &dry(),
            48000,
            3985,
            128,
            &[hit(DrumPiece::Snare, 0.7, 0, 1)],
        );
        assert!(shifted[0][..111].iter().all(|value| *value == 0.0));
        assert_eq!(shifted[0][111..], immediate[0]);
        let repeated = render(
            &dry(),
            48000,
            12000,
            128,
            &[
                hit(DrumPiece::Snare, 0.7, 0, 1),
                hit(DrumPiece::Snare, 0.7, 6000, 2),
            ],
        );
        assert_ne!(repeated[0][..1000], repeated[0][6000..7000]);
    }

    #[test]
    fn room_and_listener_width_are_stereo_without_dry_note_delay() {
        let mut settings = dry();
        settings.width = 1.0;
        settings.room_mix = 0.6;
        let stereo = render(
            &settings,
            48000,
            24000,
            128,
            &[hit(DrumPiece::Snare, 0.9, 0, 1)],
        );
        assert!(stereo[0][..128].iter().any(|sample| *sample != 0.0));
        let difference: Vec<_> = stereo[0]
            .iter()
            .zip(&stereo[1])
            .map(|(l, r)| l - r)
            .collect();
        assert!(rms(&difference) > 0.001);
        settings.width = 0.0;
        let mono = render(
            &settings,
            48000,
            24000,
            128,
            &[hit(DrumPiece::Snare, 0.9, 0, 1)],
        );
        assert_eq!(mono[0], mono[1]);
    }

    #[test]
    fn live_piece_level_and_pan_edit_preserves_ringing_voice() {
        let mut settings = dry();
        settings.width = 1.0;
        settings.pieces[DrumPiece::RideBell.index()].pan = 1.0;
        let mut engine = DrumSynth::new(&settings, 48000);
        let mut left = [0.0; 4096];
        let mut right = [0.0; 4096];
        engine.process(
            &mut left,
            &mut right,
            &[hit(DrumPiece::RideBell, 0.9, 0, 1)],
        );
        assert!(rms(&right) > 0.005 && rms(&left) < 0.000001);
        settings.pieces[DrumPiece::RideBell.index()].pan = -1.0;
        settings.pieces[DrumPiece::RideBell.index()].level_db = -10.0;
        engine.update(&settings);
        engine.process(&mut left, &mut right, &[]);
        assert_eq!(engine.active_voice_count(), 1);
        assert!(rms(&left[3000..]) > rms(&right[3000..]) * 50.0);
    }

    #[test]
    fn long_cymbal_tail_is_present_and_export_estimate_is_conservative() {
        let mut settings = dry();
        settings.pieces[DrumPiece::Crash.index()].decay = 1.4;
        let tail = settings.tail_seconds();
        let output = render(
            &settings,
            48000,
            (tail * 48000.0).ceil() as usize,
            128,
            &[hit(DrumPiece::Crash, 0.9, 0, 1)],
        );
        assert!(rms(&output[0][96000..120000]) > 0.0001);
        assert!(rms(&output[0][output[0].len() - 2400..]) < 0.000001);
        assert!(tail > 8.0);
    }

    #[test]
    fn selective_release_preserves_other_drums_and_panic_clears_room_and_seed() {
        let settings = DrumSettings::default();
        let mut engine = DrumSynth::new(&settings, 48000);
        let mut left = [0.0; 1024];
        let mut right = [0.0; 1024];
        let events = [
            hit(DrumPiece::OpenHat, 0.9, 0, 1),
            hit(DrumPiece::Crash, 0.8, 0, 2),
        ];
        engine.process(&mut left, &mut right, &events);
        let reference = [left, right];
        engine.release_voices(&HashSet::from([1]));
        engine.process(&mut left, &mut right, &[]);
        assert_eq!(engine.active_voice_count(), 1);
        engine.panic();
        engine.process(&mut left, &mut right, &[]);
        assert_eq!(engine.active_voice_count(), 0);
        assert!(left.iter().chain(&right).all(|sample| *sample == 0.0));
        engine.process(&mut left, &mut right, &events);
        assert_eq!([left, right], reference);
    }

    #[test]
    fn repeated_same_source_id_keeps_natural_overlapping_one_shots() {
        let mut engine = DrumSynth::new(&dry(), 48000);
        let mut left = [0.0; 1024];
        let mut right = [0.0; 1024];
        engine.process(&mut left, &mut right, &[hit(DrumPiece::Ride, 0.8, 0, 51)]);
        engine.process(&mut left, &mut right, &[hit(DrumPiece::Ride, 0.8, 0, 51)]);
        assert_eq!(engine.active_voice_count(), 2);
        engine.release_voices(&HashSet::from([51]));
        engine.process(&mut left, &mut right, &[]);
        assert_eq!(engine.active_voice_count(), 0);
    }

    #[test]
    fn zero_humanize_is_identical_and_enabled_variation_is_repeatable() {
        let settings = DrumPieceSettings::default();
        let mut first = Voice::strike(DrumPiece::Snare, settings, 0.0, 0.8, 48000.0, 1, 1);
        let mut second = Voice::strike(DrumPiece::Snare, settings, 0.0, 0.8, 48000.0, 2, 1);
        for _ in 0..2000 {
            assert_eq!(first.next(), second.next());
        }
        let mut first = Voice::strike(DrumPiece::Snare, settings, 0.6, 0.8, 48000.0, 1, 1);
        let mut second = Voice::strike(DrumPiece::Snare, settings, 0.6, 0.8, 48000.0, 2, 1);
        let mut repeat = Voice::strike(DrumPiece::Snare, settings, 0.6, 0.8, 48000.0, 1, 1);
        let mut different = false;
        for _ in 0..2000 {
            let sample = first.next();
            assert_eq!(sample, repeat.next());
            different |= sample != second.next();
        }
        assert!(different);
    }

    #[test]
    fn dead_attack_and_upper_modes_do_not_leave_subnormal_work_in_long_tails() {
        let settings = DrumPieceSettings {
            decay: 3.0,
            ..DrumPieceSettings::default()
        };
        let mut voice = Voice::strike(DrumPiece::Crash, settings, 0.5, 0.8, 48000.0, 1, 1);
        for _ in 0..48000 {
            voice.next();
        }
        assert!(voice.active);
        assert_eq!(voice.attack_envelope, 0.0);
        let mut mode = Mode::new(1741.0, 0.07, 0.1, 0.0, 48000.0);
        for _ in 0..48000 {
            mode.next();
        }
        assert_eq!(mode.real, 0.0);
        assert_eq!(mode.imaginary, 0.0);
    }

    #[test]
    fn wire_band_impulse_decay_reaches_exact_silence_before_subnormal_states() {
        for rate in [8000.0, 48000.0, 384000.0] {
            for (frequency, q) in [(450.0, 2.1), (1450.0, 2.6), (3550.0, 2.1), (7300.0, 1.7)] {
                let mut band = BandPass::new(frequency, q, rate);
                assert!(band.next(1.0).abs() > 0.0001);
                for _ in 0..(rate * 0.25) as usize {
                    let output = band.next(0.0);
                    assert!(output.is_finite() && !output.is_subnormal());
                    assert!(!band.z1.is_subnormal() && !band.z2.is_subnormal());
                }
                assert_eq!(band.z1, 0.0);
                assert_eq!(band.z2, 0.0);
                assert_eq!(band.next(0.0), 0.0);
            }
        }
        // A single small state at a normal phase crossing must retain the
        // other state's audible energy instead of independently truncating it.
        let mut band = BandPass::new(1450.0, 2.6, 48000.0);
        band.z1 = 0.0;
        band.z2 = 0.01;
        band.next(0.0);
        assert_eq!(band.z1, 0.01);
        assert_eq!(band.z2, 0.0);
        assert!(band.next(0.0).abs() > 0.001);
    }

    #[test]
    fn room_size_edit_glides_taps_without_resetting_the_ring() {
        let mut room = Room::new(48000.0, 0.1);
        for frame in 0..2400 {
            room.next(if frame == 0 { [1.0, 0.0] } else { [0.0; 2] });
        }
        let delay = room.lines[0].delay;
        let energy = room.lines[0]
            .buffer
            .iter()
            .map(|sample| sample * sample)
            .sum::<f32>();
        assert!(energy > 0.0);
        room.configure(1.0);
        assert_eq!(room.lines[0].delay, delay);
        assert_eq!(
            room.lines[0]
                .buffer
                .iter()
                .map(|sample| sample * sample)
                .sum::<f32>(),
            energy
        );
        room.next([0.0; 2]);
        assert!(room.lines[0].delay > delay);
        assert!(room.lines[0].delay < room.lines[0].delay_target as f32);
        room.clear();
        assert_eq!(room.lines[0].delay, room.lines[0].delay_target as f32);
    }

    #[test]
    fn controls_one_shots_and_invalid_events_are_safe() {
        let mut engine = DrumSynth::new(&dry(), 48000);
        let mut left = [0.0; 512];
        let mut right = [0.0; 512];
        let mut events: Vec<_> = [f32::NAN, f32::INFINITY, -0.1, 1.1]
            .into_iter()
            .map(|velocity| hit(DrumPiece::Kick, velocity, 0, 1))
            .collect();
        events.push(hit(DrumPiece::Kick, 1.0, 512, 1));
        events.push((
            PluginNoteEvent {
                note: 255,
                on: true,
                velocity: 1.0,
                offset: 0,
            },
            1,
        ));
        engine.process(&mut left, &mut right, &events);
        assert_eq!(engine.active_voice_count(), 0);
        engine.control_change(7, 0);
        engine.process(&mut left, &mut right, &[hit(DrumPiece::Snare, 0.8, 0, 1)]);
        assert!(left.iter().all(|sample| *sample == 0.0));
        engine.control_change(121, 0);
        engine.pitch_bend(16383);
        engine.process(&mut left, &mut right, &[]);
        assert!(rms(&left) > 0.001);
        engine.control_change(123, 0);
        engine.process(&mut left, &mut right, &[]);
        assert_eq!(engine.active_voice_count(), 0);
        engine.control_change(120, 0);
        engine.process(&mut left, &mut right, &[]);
        assert!(left.iter().chain(&right).all(|sample| *sample == 0.0));
        engine.control_change(255, 255);
        engine.process(&mut left, &mut right, &[hit(DrumPiece::Kick, 0.8, 0, 1)]);
        assert!(rms(&left) > 0.001);
    }

    #[test]
    fn dense_polyphony_and_extreme_rates_stay_finite_and_bounded() {
        let mut settings = dry();
        settings.output_db = 6.0;
        settings.humanize = 1.0;
        settings.room_mix = 1.0;
        settings.room_size = 1.0;
        settings.width = 1.0;
        for piece in &mut settings.pieces {
            piece.brightness = 1.0;
            piece.decay = 3.0;
            piece.attack = 1.0;
            piece.level_db = 6.0;
            piece.tuning_semitones = 12.0;
        }
        let events: Vec<_> = (0..48)
            .map(|index| hit(DrumPiece::ALL[index % 12], 1.0, index * 7, index as i32))
            .collect();
        for rate in [8000, 44100, 48000, 96000, 192000, 384000] {
            let output = render(&settings, rate, rate as usize / 20, 128, &events);
            assert!(
                output
                    .iter()
                    .flatten()
                    .all(|sample| sample.is_finite() && sample.abs() <= 1.0),
                "rate {rate}"
            );
        }
        let mut engine = DrumSynth::new(&settings, 48000);
        let mut left = [0.0; 512];
        let mut right = [0.0; 511];
        engine.process(&mut left, &mut right, &events);
        assert!(engine.active_voice_count() <= DRUM_POLYPHONY);
        assert_eq!(left[511], 0.0);
    }
}
