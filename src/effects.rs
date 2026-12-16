//! Saved native audio processors. DSP state is kept separately from projects.
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[path = "effect_presets.rs"]
mod presets;

/// Factory starting points. Only parameter settings change when applied; the
/// effect identity, bypass state and rack position remain intact.
pub struct EffectPreset {
    pub name: &'static str,
    pub genre: &'static str,
    pub description: &'static str,
    pub settings: EffectSettings,
}

pub const MAX_EFFECTS: usize = 24;

/// Window-size tradeoff for the streaming polyphonic pitch shifter. Changing
/// quality re-primes its buffers on the control worker, never in the callback.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum PitchQuality {
    Quick,
    #[default]
    Live,
    Detail,
}

impl PitchQuality {
    pub const fn analysis_frames(self) -> usize {
        match self {
            Self::Quick => 2048,
            Self::Live | Self::Detail => 4096,
        }
    }

    pub const fn synthesis_frames(self) -> usize {
        match self {
            Self::Quick | Self::Live => 512,
            Self::Detail => 4096,
        }
    }

    pub const fn latency_frames(self) -> usize {
        match self {
            Self::Quick => 1280,
            Self::Live => 2304,
            Self::Detail => 4096,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CabType {
    #[default]
    Combo1x12,
    Stack4x12,
    Open2x12,
    Vintage1x15,
}
impl CabType {
    pub const ALL: [Self; 4] = [
        Self::Combo1x12,
        Self::Stack4x12,
        Self::Open2x12,
        Self::Vintage1x15,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Combo1x12 => "1x12 Combo",
            Self::Stack4x12 => "4x12 Stack",
            Self::Open2x12 => "2x12 Open",
            Self::Vintage1x15 => "1x15 Vintage",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum EffectKind {
    Eq,
    DynamicEq,
    Spectrum,
    BusCompressor,
    Reverb,
    Delay,
    Chorus,
    Compressor,
    Saturation,
    Distortion,
    Overdrive,
    Fuzz,
    SuperThin,
    Limiter,
    Gain,
    StereoWidth,
    GuitarFocus,
    Forge,
    GuitarAmpCab,
    GuitarDenoise,
    PitchShift,
    /// Created from a selected plug-in, never from the native factory list.
    Vst3,
}
impl EffectKind {
    pub const ALL: [Self; 21] = [
        Self::Eq,
        Self::Spectrum,
        Self::DynamicEq,
        Self::BusCompressor,
        Self::Reverb,
        Self::Delay,
        Self::Chorus,
        Self::Compressor,
        Self::Saturation,
        Self::Distortion,
        Self::Overdrive,
        Self::Fuzz,
        Self::SuperThin,
        Self::Limiter,
        Self::Gain,
        Self::StereoWidth,
        Self::GuitarFocus,
        Self::Forge,
        Self::GuitarAmpCab,
        Self::GuitarDenoise,
        Self::PitchShift,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Self::Eq => "Parametric EQ",
            Self::Spectrum => "Spectrum Balance",
            Self::DynamicEq => "Dynamic EQ",
            Self::BusCompressor => "Bus Compressor",
            Self::Reverb => "Reverb",
            Self::Delay => "Delay",
            Self::Chorus => "Chorus",
            Self::Compressor => "Compressor",
            Self::Saturation => "Saturation",
            Self::Distortion => "Distortion",
            Self::Overdrive => "Overdrive",
            Self::Fuzz => "Fuzz",
            Self::SuperThin => "Super Thin",
            Self::Limiter => "Limiter",
            Self::Gain => "Utility Gain",
            Self::StereoWidth => "Stereo Width",
            Self::GuitarFocus => "Guitar Focus",
            Self::Forge => "Noctave Forge",
            Self::GuitarAmpCab => "Guitar Amp & Cab",
            Self::GuitarDenoise => "Guitar Denoise",
            Self::PitchShift => "Pitch Shift",
            Self::Vst3 => "VST3 effect",
        }
    }
    pub fn category(self) -> &'static str {
        match self {
            Self::Vst3 => "Plug-ins",
            Self::Eq | Self::DynamicEq | Self::Spectrum => "EQ & Filters",
            Self::Reverb | Self::Delay | Self::Chorus => "Space & Modulation",
            Self::Compressor | Self::BusCompressor | Self::Limiter => "Dynamics",
            Self::Saturation | Self::Gain | Self::StereoWidth => "Tone & Utility",
            Self::Distortion
            | Self::Overdrive
            | Self::Fuzz
            | Self::SuperThin
            | Self::GuitarFocus
            | Self::Forge
            | Self::GuitarAmpCab
            | Self::GuitarDenoise
            | Self::PitchShift => "Guitar & Drive",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum EqFilter {
    HighPass,
    LowShelf,
    Bell,
    HighShelf,
    LowPass,
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct EqBand {
    pub enabled: bool,
    pub filter: EqFilter,
    pub frequency_hz: f32,
    pub gain_db: f32,
    pub q: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum EffectSettings {
    Vst3 {
        plugin: crate::model::PluginRef,
    },
    Spectrum { bands: [EqBand; 8] },
    DynamicEq {
        frequency_hz: f32, q: f32, threshold_db: f32, range_db: f32,
        attack_ms: f32, release_ms: f32, listen: bool,
    },
    BusCompressor {
        threshold_db: f32, ratio: f32, attack_ms: f32, release_ms: f32,
        detector_hp: f32, makeup_db: f32, mix: f32, rms: bool,
    },
    Eq {
        bands: [EqBand; 8],
    },
    Reverb {
        mix: f32,
        size: f32,
        damping: f32,
        predelay_ms: f32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        decay_seconds: Option<f32>,
    },
    Delay {
        time_ms: f32,
        feedback: f32,
        mix: f32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        repeats_low_pass_hz: Option<f32>,
    },
    Chorus {
        rate_hz: f32,
        depth_ms: f32,
        mix: f32,
    },
    Compressor {
        threshold_db: f32,
        ratio: f32,
        attack_ms: f32,
        release_ms: f32,
        knee_db: f32,
        makeup_db: f32,
    },
    Saturation {
        drive_db: f32,
        mix: f32,
    },
    Distortion {
        drive_db: f32,
        tightness: f32,
        tone_hz: f32,
        presence: f32,
        gate_db: f32,
        output_db: f32,
        mix: f32,
    },
    Overdrive {
        drive_db: f32,
        tone_hz: f32,
        bite: f32,
        output_db: f32,
        mix: f32,
    },
    Fuzz {
        drive_db: f32,
        tone_hz: f32,
        bias: f32,
        sag: f32,
        output_db: f32,
        mix: f32,
    },
    SuperThin {
        low_cut_hz: f32,
        high_cut_hz: f32,
        focus_hz: f32,
        resonance: f32,
        edge: f32,
        output_db: f32,
        mix: f32,
    },
    Limiter {
        ceiling_db: f32,
        release_ms: f32,
        #[serde(default)]
        true_peak: bool,
    },
    Gain {
        gain_db: f32,
    },
    StereoWidth {
        width: f32,
    },
    GuitarFocus {
        low_cut_hz: f32,
        body_hz: f32,
        body_db: f32,
        definition: f32,
        input_trim_db: f32,
        mix: f32,
    },
    Forge {
        patch: Box<noctave_forge::Patch>,
        #[serde(default, skip_serializing_if = "noctave_forge::Assets::empty")]
        files: Box<noctave_forge::Assets>,
    },
    GuitarAmpCab {
        #[serde(default)]
        cabinet: CabType,
        gain_db: f32,
        bass_db: f32,
        mid_db: f32,
        treble_db: f32,
        presence_db: f32,
        cab_darken: f32,
        output_db: f32,
        mix: f32,
    },
    GuitarDenoise {
        noise_floor_db: f32,
        reduction_db: f32,
        sensitivity: f32,
        transient_protect: f32,
        release_ms: f32,
        hum_hz: f32,
        mix: f32,
    },
    PitchShift {
        #[serde(default)]
        quality: PitchQuality,
        semitones: f32,
        cents: f32,
        tone_preserve: f32,
        transient_protect: f32,
        output_db: f32,
        mix: f32,
    },
}
pub(crate) fn reverb_room_decay_seconds(size: f32) -> f64 {
    0.4 + f64::from(size) * 5.6
}

impl EffectSettings {
    pub fn automation_knob(&self) -> Option<(crate::automation::EffectParameter, f32)> {
        use crate::automation::EffectParameter::*;
        Some(match self {
            Self::Saturation { drive_db, .. } => (SaturationDrive, *drive_db),
            Self::Overdrive { drive_db, .. } => (OverdriveDrive, *drive_db),
            Self::Distortion { drive_db, .. } => (DistortionDrive, *drive_db),
            Self::Fuzz { drive_db, .. } => (FuzzDrive, *drive_db),
            Self::GuitarAmpCab { gain_db, .. } => (AmpGain, *gain_db),
            Self::Reverb { decay_seconds, size, .. } => (
                ReverbDecay,
                decay_seconds.unwrap_or_else(|| reverb_room_decay_seconds(*size) as f32)
            ),
            Self::Delay { feedback, .. } => (DelayFeedback, *feedback),
            _ => return None,
        })
    }

    pub fn presets(kind: EffectKind) -> Vec<EffectPreset> {
        presets::factory(kind)
    }
    pub fn kind(&self) -> EffectKind {
        match self {
            Self::Vst3 { .. } => EffectKind::Vst3,
            Self::Eq { .. } => EffectKind::Eq,
            Self::Spectrum { .. } => EffectKind::Spectrum,
            Self::DynamicEq { .. } => EffectKind::DynamicEq,
            Self::BusCompressor { .. } => EffectKind::BusCompressor,
            Self::Reverb { .. } => EffectKind::Reverb,
            Self::Delay { .. } => EffectKind::Delay,
            Self::Chorus { .. } => EffectKind::Chorus,
            Self::Compressor { .. } => EffectKind::Compressor,
            Self::Saturation { .. } => EffectKind::Saturation,
            Self::Distortion { .. } => EffectKind::Distortion,
            Self::Overdrive { .. } => EffectKind::Overdrive,
            Self::Fuzz { .. } => EffectKind::Fuzz,
            Self::SuperThin { .. } => EffectKind::SuperThin,
            Self::Limiter { .. } => EffectKind::Limiter,
            Self::Gain { .. } => EffectKind::Gain,
            Self::StereoWidth { .. } => EffectKind::StereoWidth,
            Self::GuitarFocus { .. } => EffectKind::GuitarFocus,
            Self::Forge { .. } => EffectKind::Forge,
            Self::GuitarAmpCab { .. } => EffectKind::GuitarAmpCab,
            Self::GuitarDenoise { .. } => EffectKind::GuitarDenoise,
            Self::PitchShift { .. } => EffectKind::PitchShift,
        }
    }
    pub fn new(kind: EffectKind) -> Self {
        match kind {
            // A factory-created external slot is deliberately invalid until
            // a concrete plug-in is selected. UI uses AudioEffect::vst3.
            EffectKind::Vst3 => Self::Vst3 {
                plugin: crate::model::PluginRef {
                    path: String::new(),
                    class_id: String::new(),
                    name: String::new(),
                    state: Vec::new(),
                    parameters: Default::default(),
                },
            },
            EffectKind::Spectrum => Self::Spectrum {
                bands: [EqBand { enabled: false, filter: EqFilter::Bell, frequency_hz: 1000., gain_db: 0., q: 1. };8],
            },
            EffectKind::DynamicEq => Self::DynamicEq {
                frequency_hz: 3200., q: 2., threshold_db: -26., range_db: -4., attack_ms: 4., release_ms: 110., listen: false,
            },
            EffectKind::BusCompressor => Self::BusCompressor {
                threshold_db: -18., ratio: 2., attack_ms: 25., release_ms: 140., detector_hp: 85., makeup_db: 0., mix: 1., rms: true,
            },
            EffectKind::Eq => Self::Eq {
                bands: [
                    EqBand {
                        enabled: false,
                        filter: EqFilter::HighPass,
                        frequency_hz: 30.0,
                        gain_db: 0.0,
                        q: 0.707,
                    },
                    EqBand {
                        enabled: true,
                        filter: EqFilter::LowShelf,
                        frequency_hz: 80.0,
                        gain_db: 0.0,
                        q: 0.707,
                    },
                    EqBand {
                        enabled: true,
                        filter: EqFilter::Bell,
                        frequency_hz: 250.0,
                        gain_db: 0.0,
                        q: 1.0,
                    },
                    EqBand {
                        enabled: true,
                        filter: EqFilter::Bell,
                        frequency_hz: 700.0,
                        gain_db: 0.0,
                        q: 1.0,
                    },
                    EqBand {
                        enabled: true,
                        filter: EqFilter::Bell,
                        frequency_hz: 2000.0,
                        gain_db: 0.0,
                        q: 1.0,
                    },
                    EqBand {
                        enabled: true,
                        filter: EqFilter::Bell,
                        frequency_hz: 6000.0,
                        gain_db: 0.0,
                        q: 1.0,
                    },
                    EqBand {
                        enabled: true,
                        filter: EqFilter::HighShelf,
                        frequency_hz: 12000.0,
                        gain_db: 0.0,
                        q: 0.707,
                    },
                    EqBand {
                        enabled: false,
                        filter: EqFilter::LowPass,
                        frequency_hz: 20000.0,
                        gain_db: 0.0,
                        q: 0.707,
                    },
                ],
            },
            EffectKind::Reverb => Self::Reverb {
                mix: 0.25,
                size: 0.5,
                damping: 0.5,
                predelay_ms: 15.0,
                decay_seconds: None,
            },
            EffectKind::Delay => Self::Delay {
                time_ms: 300.0,
                feedback: 0.35,
                mix: 0.25,
                repeats_low_pass_hz: None,
            },
            EffectKind::Chorus => Self::Chorus {
                rate_hz: 0.7,
                depth_ms: 3.0,
                mix: 0.35,
            },
            EffectKind::Compressor => Self::Compressor {
                threshold_db: -18.0,
                ratio: 4.0,
                attack_ms: 10.0,
                release_ms: 120.0,
                knee_db: 6.0,
                makeup_db: 0.0,
            },
            EffectKind::Saturation => Self::Saturation {
                drive_db: 6.0,
                mix: 0.5,
            },
            EffectKind::Distortion => Self::Distortion {
                drive_db: 28.0,
                tightness: 0.65,
                tone_hz: 6500.0,
                presence: 0.35,
                gate_db: -60.0,
                output_db: -6.0,
                mix: 1.0,
            },
            EffectKind::Overdrive => Self::Overdrive {
                drive_db: 14.0,
                tone_hz: 7000.0,
                bite: 0.4,
                output_db: -3.0,
                mix: 1.0,
            },
            EffectKind::Fuzz => Self::Fuzz {
                drive_db: 24.0,
                tone_hz: 4800.0,
                bias: 0.15,
                sag: 0.3,
                output_db: -7.0,
                mix: 1.0,
            },
            EffectKind::SuperThin => Self::SuperThin {
                low_cut_hz: 1100.0,
                high_cut_hz: 7000.0,
                focus_hz: 2400.0,
                resonance: 1.2,
                edge: 0.25,
                output_db: 0.0,
                mix: 1.0,
            },
            EffectKind::Limiter => Self::Limiter {
                ceiling_db: -1.0,
                release_ms: 80.0,
                true_peak: false,
            },
            EffectKind::Gain => Self::Gain { gain_db: 0.0 },
            EffectKind::StereoWidth => Self::StereoWidth { width: 1.0 },
            EffectKind::GuitarFocus => Self::GuitarFocus {
                low_cut_hz: 75.0,
                body_hz: 320.0,
                body_db: -4.0,
                definition: 0.45,
                input_trim_db: -6.0,
                mix: 1.0,
            },
            EffectKind::Forge => Self::Forge { patch: Box::new(noctave_forge::Patch::defaults()), files: Box::default() },
            EffectKind::GuitarAmpCab => Self::GuitarAmpCab {
                cabinet: CabType::Combo1x12,
                gain_db: 11.0,
                bass_db: 0.5,
                mid_db: 1.5,
                treble_db: 1.0,
                presence_db: 1.5,
                cab_darken: 0.35,
                output_db: -2.0,
                mix: 1.0,
            },
            EffectKind::GuitarDenoise => Self::GuitarDenoise {
                noise_floor_db: -70.0,
                reduction_db: 16.0,
                sensitivity: 1.0,
                transient_protect: 0.8,
                release_ms: 120.0,
                hum_hz: 0.0,
                mix: 1.0,
            },
            EffectKind::PitchShift => Self::PitchShift {
                quality: PitchQuality::Live,
                semitones: -12.0,
                cents: 0.0,
                tone_preserve: 0.7,
                transient_protect: 0.85,
                output_db: 0.0,
                mix: 1.0,
            },
        }
    }
    pub fn validate(&self) -> Result<(), String> {
        let range =
            |value: f32, low: f32, high: f32| value.is_finite() && (low..=high).contains(&value);
        let valid = match self {
            Self::Vst3 { plugin } => {
                !plugin.path.is_empty()
                    && plugin.class_id.len() == 32
                    && plugin
                        .class_id
                        .bytes()
                        .all(|value| value.is_ascii_hexdigit())
                    && plugin
                        .parameters
                        .values()
                        .all(|value| value.is_finite() && (0.0..=1.0).contains(value))
            }
            Self::DynamicEq { frequency_hz,q,threshold_db,range_db,attack_ms,release_ms,.. } =>
                range(*frequency_hz,20.,20000.) && range(*q,0.25,16.) && range(*threshold_db,-72.,0.)
                && range(*range_db,-18.,9.) && range(*attack_ms,0.1,150.) && range(*release_ms,5.,2000.),
            Self::BusCompressor { threshold_db,ratio,attack_ms,release_ms,detector_hp,makeup_db,mix,.. } =>
                range(*threshold_db,-72.,0.) && range(*ratio,1.,20.) && range(*attack_ms,0.1,150.)
                && range(*release_ms,5.,2000.) && range(*detector_hp,0.,500.)
                && range(*makeup_db,-12.,18.) && range(*mix,0.,1.),
            Self::Eq { bands } | Self::Spectrum { bands } => bands.iter().all(|band| {
                range(band.frequency_hz, 20.0, 20000.0)
                    && range(band.gain_db, -24.0, 24.0)
                    && range(band.q, 0.1, 18.0)
            }),
            Self::Reverb {
                mix,
                size,
                damping,
                predelay_ms,
                decay_seconds,
            } => {
                range(*mix, 0.0, 1.0)
                    && range(*size, 0.0, 1.0)
                    && range(*damping, 0.0, 1.0)
                    && range(*predelay_ms, 0.0, 200.0)
                    && decay_seconds.is_none_or(|value| range(value, 0.2, 12.0))
            }
            Self::Delay {
                time_ms,
                feedback,
                mix,
                repeats_low_pass_hz,
            } => {
                range(*time_ms, 1.0, 2000.0)
                    && range(*feedback, 0.0, 0.95)
                    && range(*mix, 0.0, 1.0)
                    && repeats_low_pass_hz.is_none_or(|value| range(value, 500.0, 16000.0))
            }
            Self::Chorus {
                rate_hz,
                depth_ms,
                mix,
            } => {
                range(*rate_hz, 0.05, 10.0) && range(*depth_ms, 0.1, 15.0) && range(*mix, 0.0, 1.0)
            }
            Self::Compressor {
                threshold_db,
                ratio,
                attack_ms,
                release_ms,
                knee_db,
                makeup_db,
            } => {
                range(*threshold_db, -60.0, 0.0)
                    && range(*ratio, 1.0, 20.0)
                    && range(*attack_ms, 0.1, 100.0)
                    && range(*release_ms, 10.0, 2000.0)
                    && range(*knee_db, 0.0, 24.0)
                    && range(*makeup_db, -12.0, 24.0)
            }
            Self::Saturation { drive_db, mix } => {
                range(*drive_db, 0.0, 36.0) && range(*mix, 0.0, 1.0)
            }
            Self::Distortion {
                drive_db,
                tightness,
                tone_hz,
                presence,
                gate_db,
                output_db,
                mix,
            } => {
                range(*drive_db, 0.0, 48.0)
                    && range(*tightness, 0.0, 1.0)
                    && range(*tone_hz, 1200.0, 16000.0)
                    && range(*presence, 0.0, 1.0)
                    && range(*gate_db, -80.0, 0.0)
                    && range(*output_db, -24.0, 12.0)
                    && range(*mix, 0.0, 1.0)
            }
            Self::Overdrive {
                drive_db,
                tone_hz,
                bite,
                output_db,
                mix,
            } => {
                range(*drive_db, 0.0, 36.0)
                    && range(*tone_hz, 700.0, 14000.0)
                    && range(*bite, 0.0, 1.0)
                    && range(*output_db, -24.0, 12.0)
                    && range(*mix, 0.0, 1.0)
            }
            Self::Fuzz {
                drive_db,
                tone_hz,
                bias,
                sag,
                output_db,
                mix,
            } => {
                range(*drive_db, 0.0, 48.0)
                    && range(*tone_hz, 500.0, 14000.0)
                    && range(*bias, -1.0, 1.0)
                    && range(*sag, 0.0, 1.0)
                    && range(*output_db, -24.0, 12.0)
                    && range(*mix, 0.0, 1.0)
            }
            Self::SuperThin {
                low_cut_hz,
                high_cut_hz,
                focus_hz,
                resonance,
                edge,
                output_db,
                mix,
            } => {
                range(*low_cut_hz, 100.0, 6000.0)
                    && range(*high_cut_hz, 1500.0, 18000.0)
                    && low_cut_hz < high_cut_hz
                    && range(*focus_hz, 300.0, 9000.0)
                    && range(*resonance, 0.2, 8.0)
                    && range(*edge, 0.0, 1.0)
                    && range(*output_db, -24.0, 12.0)
                    && range(*mix, 0.0, 1.0)
            }
            Self::Limiter {
                ceiling_db,
                release_ms,
                ..
            } => range(*ceiling_db, -24.0, 0.0) && range(*release_ms, 10.0, 2000.0),
            Self::Gain { gain_db } => range(*gain_db, -60.0, 24.0),
            Self::StereoWidth { width } => range(*width, 0.0, 2.0),
            Self::GuitarFocus {
                low_cut_hz,
                body_hz,
                body_db,
                definition,
                input_trim_db,
                mix,
            } => {
                range(*low_cut_hz, 30.0, 200.0)
                    && range(*body_hz, 150.0, 700.0)
                    && range(*body_db, -9.0, 3.0)
                    && range(*definition, 0.0, 1.0)
                    && range(*input_trim_db, -18.0, 6.0)
                    && range(*mix, 0.0, 1.0)
            }
            Self::Forge { patch, files } => patch.check() && files.check().is_ok(),
            Self::GuitarAmpCab {
                gain_db,
                bass_db,
                mid_db,
                treble_db,
                presence_db,
                cab_darken,
                output_db,
                mix,
                ..
            } => {
                range(*gain_db, 0.0, 42.0)
                    && range(*bass_db, -12.0, 12.0)
                    && range(*mid_db, -12.0, 12.0)
                    && range(*treble_db, -12.0, 12.0)
                    && range(*presence_db, -6.0, 12.0)
                    && range(*cab_darken, 0.0, 1.0)
                    && range(*output_db, -24.0, 12.0)
                    && range(*mix, 0.0, 1.0)
            }
            Self::GuitarDenoise {
                noise_floor_db,
                reduction_db,
                sensitivity,
                transient_protect,
                release_ms,
                hum_hz,
                mix,
            } => {
                range(*noise_floor_db, -100.0, -25.0)
                    && range(*reduction_db, 0.0, 30.0)
                    && range(*sensitivity, 0.5, 3.0)
                    && range(*transient_protect, 0.0, 1.0)
                    && range(*release_ms, 20.0, 500.0)
                    && hum_hz.is_finite()
                    && matches!(*hum_hz, 0.0 | 50.0 | 60.0)
                    && range(*mix, 0.0, 1.0)
            }
            Self::PitchShift {
                semitones,
                cents,
                tone_preserve,
                transient_protect,
                output_db,
                mix,
                ..
            } => {
                range(*semitones, -24.0, 12.0)
                    && range(*cents, -100.0, 100.0)
                    && range(*tone_preserve, 0.0, 1.0)
                    && range(*transient_protect, 0.0, 1.0)
                    && range(*output_db, -24.0, 12.0)
                    && range(*mix, 0.0, 1.0)
            }
        };
        if valid {
            Ok(())
        } else {
            Err(format!("Invalid {} parameters", self.kind().name()))
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AudioEffect {
    pub id: Uuid,
    pub enabled: bool,
    pub settings: EffectSettings,
}
impl AudioEffect {
    pub fn vst3(plugin: crate::model::PluginRef) -> Self {
        Self {
            id: Uuid::new_v4(),
            enabled: true,
            settings: EffectSettings::Vst3 { plugin },
        }
    }

    pub fn new(kind: EffectKind) -> Self {
        Self {
            id: Uuid::new_v4(),
            enabled: true,
            settings: EffectSettings::new(kind),
        }
    }
    pub fn kind(&self) -> EffectKind {
        self.settings.kind()
    }
}
pub fn validate_chain(effects: &[AudioEffect]) -> Result<(), String> {
    if effects.len() > MAX_EFFECTS {
        return Err(format!("A chain supports up to {MAX_EFFECTS} effects"));
    }
    let mut ids = std::collections::HashSet::new();
    for effect in effects {
        if !ids.insert(effect.id) {
            return Err("Duplicate effect ID in chain".into());
        }
        effect.settings.validate()?;
    }
    Ok(())
}
