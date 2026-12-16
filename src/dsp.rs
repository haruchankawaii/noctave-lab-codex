//! Native stereo effects, with all storage prepared outside `process`.
//!
//! EQ coefficients follow the RBJ Audio EQ Cookbook published by W3C:
//! https://www.w3.org/TR/audio-eq-cookbook/. The limiter supports both
//! sample-peak bounding and 4x oversampled intersample true-peak limiting.
use crate::effects::{
    AudioEffect, CabType, EffectSettings, EqBand, EqFilter, MAX_EFFECTS, reverb_room_decay_seconds,
};
use crate::automation::{AutomationLane, AutomationTarget};
use std::f64::consts::TAU;
use uuid::Uuid;

/// Persistent DSP state. `update` belongs on the render/control worker; only
/// `process` is intended for the audio path. Updating or reordering an existing
/// ID retains delay history, modulation phase and dynamics envelopes.
pub struct EffectChain {
    rate: u32,
    processors: Vec<EffectInstance>,
}

impl EffectChain {
    pub fn new(rate: u32) -> Self {
        Self {
            rate: rate.clamp(1, 384_000),
            processors: Vec::new(),
        }
    }

    pub fn update(&mut self, effects: &[AudioEffect]) {
        if self.processors.len() == effects.len()
            && self
                .processors
                .iter()
                .zip(effects)
                .all(|(instance, effect)| {
                    instance.id == effect.id
                        && instance.enabled == effect.enabled
                        && instance.settings == effect.settings
                })
        {
            return;
        }
        let mut previous = std::mem::take(&mut self.processors);
        let mut next = Vec::with_capacity(effects.len().min(MAX_EFFECTS));
        for effect in effects.iter().take(MAX_EFFECTS) {
            if matches!(effect.settings, EffectSettings::Vst3 { .. }) {
                // External processors belong to the ordered audio rack,
                // which supplies their audio buses and reports load errors.
                continue;
            }
            // Invalid duplicate IDs cannot alias one processor's mutable state.
            if next
                .iter()
                .any(|entry: &EffectInstance| entry.id == effect.id)
            {
                continue;
            }
            let mut instance = previous
                .iter()
                .position(|entry| {
                    entry.id == effect.id && entry.settings.kind() == effect.settings.kind()
                })
                .map(|index| previous.remove(index))
                .unwrap_or_else(|| EffectInstance::new(effect, self.rate));
            if instance.settings != effect.settings {
                instance.processor.update(&effect.settings, self.rate);
                instance.settings = effect.settings.clone();
                instance.automated_value = None;
            }
            if instance.enabled != effect.enabled
                && matches!(
                    instance.settings,
                    EffectSettings::Forge { .. } | EffectSettings::GuitarDenoise { .. } | EffectSettings::PitchShift { .. }
                )
            {
                // A suspended spectral queue belongs to the old input time.
                // Re-prime it on bypass changes instead of replaying stale audio.
                instance.processor.reset();
            }
            instance.enabled = effect.enabled;
            next.push(instance);
        }
        self.processors = next;
    }

    /// Processing neither allocates nor locks. Disabled instances are skipped
    /// completely, so an empty/bypassed chain preserves every input bit.
    pub fn process(&mut self, frames: &mut [[f32; 2]]) {
        self.process_with_sidechain(frames, None);
    }

    pub fn process_with_sidechain(&mut self, frames: &mut [[f32; 2]], key: Option<&[[f32; 2]]>) {
        self.process_automated(frames, key, None);
    }

    pub(crate) fn set_amp_tempo(&mut self, bpm: f64) {
        if bpm.is_finite() && bpm > 0. {
            for instance in &mut self.processors {
                if let Processor::Forge(amp) = &mut instance.processor {
                    amp.transport(bpm as f32, (4, 4));
                }
            }
        }
    }

    pub(crate) fn process_automated(
        &mut self,
        frames: &mut [[f32; 2]],
        key: Option<&[[f32; 2]]>,
        automation: Option<(&AutomationLane, &[f64])>,
    ) {
        for instance in &mut self.processors {
            if !instance.enabled {
                continue;
            }
            if let Some((lane, beats)) = automation
                && let Some((_, base)) = instance.settings.automation_knob()
            {
                for (frame, beat) in frames.iter_mut().zip(beats) {
                    let value = lane.value_at(*beat, base);
                    if instance.automated_value != Some(value) {
                        instance.processor.set_automation_knob(value, self.rate);
                        instance.automated_value = Some(value);
                    }
                    instance.processor.process(std::slice::from_mut(frame));
                }
            } else {
                if instance.automated_value.take().is_some()
                    && let Some((_, base)) = instance.settings.automation_knob()
                {
                    instance.processor.set_automation_knob(base, self.rate);
                }
                if let Processor::Compressor(compressor) = &mut instance.processor {
                    compressor.process_keyed(frames, key);
                } else if let Processor::Dynamics(d) = &mut instance.processor {
                    d.process(frames, key);
                } else {
                    instance.processor.process(frames);
                }
            }
            if let Some(meter)=&instance.analyzer { meter.send(frames,self.rate); }
        }
    }

    pub fn reset(&mut self) {
        for instance in &mut self.processors {
            instance.processor.reset();
        }
    }

    /// Estimated audible decay to -80 dB. Serial time effects add their tails.
    /// Offline callers may impose their own export duration ceiling.
    pub fn tail_seconds(&self) -> f64 {
        self.tail_seconds_automated(&[])
    }

    pub(crate) fn tail_seconds_automated(&self, lanes: &[AutomationLane]) -> f64 {
        self.processors
            .iter()
            .filter(|instance| instance.enabled)
            .map(|instance| {
                let mut tail = instance.processor.tail_seconds(self.rate);
                if let Some((parameter, _)) = instance.settings.automation_knob() {
                    let target = AutomationTarget::FxParameter { effect: instance.id, parameter };
                    let maximum = lanes.iter().filter(|lane| lane.target == target && !lane.bypassed)
                        .flat_map(|lane| &lane.points).map(|point| point.value).reduce(f32::max);
                    if let Some(maximum) = maximum {
                        tail = tail.max(instance.processor.automated_tail(maximum, self.rate));
                    }
                }
                tail
            })
            .sum()
    }

    /// Algorithmic latency, excluding intentional delay/reverb timing. Guitar
    /// oversampling adds 16 host frames per active stage, at every sample rate.
    pub fn latency_frames(&self) -> usize {
        self.processors
            .iter()
            .filter(|instance| instance.enabled)
            .map(|instance| instance.processor.latency_frames())
            .sum()
    }
}

struct EffectInstance {
    id: Uuid,
    enabled: bool,
    settings: EffectSettings,
    processor: Processor,
    automated_value: Option<f32>,
    analyzer: Option<std::sync::Arc<crate::spectrum::Tap>>,
}

impl EffectInstance {
    fn new(effect: &AudioEffect, rate: u32) -> Self {
        let mut processor = Processor::new(&effect.settings, rate);
        if let Processor::Dynamics(d) = &mut processor {
            d.meter = crate::mix_dynamics::meter(effect.id);
        }
        if let Processor::Forge(amp) = &mut processor {
            amp.monitor(noctave_forge::monitor(effect.id.as_u128()));
        }
        Self {
            id: effect.id,
            enabled: effect.enabled,
            settings: effect.settings.clone(),
            processor,
            automated_value: None,
            analyzer: matches!(effect.settings, EffectSettings::Spectrum{..}).then(||crate::spectrum::tap(effect.id,false)),
        }
    }
}

enum Processor {
    Dynamics(Box<crate::mix_dynamics::Dynamics>),
    PitchShift(Box<crate::pitch_shift::PitchShift>),
    GuitarDenoise(Box<crate::guitar_denoise::GuitarDenoise>),
    GuitarFocus(Box<crate::guitar_focus::GuitarFocus>),
    Forge(Box<noctave_forge::Engine>),
    GuitarAmpCab(Box<GuitarAmpCab>),
    Eq(Box<Equalizer>),
    Reverb(Box<Reverb>),
    Delay(Delay),
    Chorus(Chorus),
    Compressor(Compressor),
    Saturation(Saturation),
    Distortion(Box<GuitarProcessor>),
    Overdrive(Box<GuitarProcessor>),
    Fuzz(Box<GuitarProcessor>),
    SuperThin(Box<GuitarProcessor>),
    Limiter(Box<Limiter>),
    Gain(Gain),
    StereoWidth(SmoothedValue),
}

impl Processor {
    fn set_automation_knob(&mut self, value: f32, rate: u32) {
        match self {
            Self::Saturation(processor) => {
                processor.drive = db_gain(value);
                processor.normalization = processor.drive.tanh().recip();
            }
            Self::Distortion(processor) | Self::Overdrive(processor) | Self::Fuzz(processor) => {
                processor.drive.set(db_gain(value));
            }
            Self::GuitarAmpCab(processor) => processor.pre_gain.set(db_gain(value)),
            Self::Delay(processor) => processor.feedback = value,
            Self::Reverb(processor) => {
                processor.decay_seconds = f64::from(value);
                for comb in processor.combs.iter_mut().flatten() {
                    comb.set_decay(processor.decay_seconds, rate);
                }
            }
            _ => {}
        }
    }

    fn automated_tail(&self, value: f32, rate: u32) -> f64 {
        match self {
            Self::Delay(delay) if delay.mix.audible() => delay.tail_with_feedback(value, rate),
            Self::Reverb(reverb) if reverb.mix.audible() => {
                reverb.predelay as f64 / rate as f64
                    + f64::from(value) * (80.0 / 60.0)
                    + reverb.diffusion_seconds
            }
            _ => 0.0,
        }
    }

    fn new(settings: &EffectSettings, rate: u32) -> Self {
        let mut result = match settings {
            EffectSettings::Vst3 { .. } => {
                unreachable!("External processors are excluded by EffectChain::update")
            }
            EffectSettings::PitchShift { .. } => {
                Self::PitchShift(Box::new(crate::pitch_shift::PitchShift::new(rate)))
            }
            EffectSettings::GuitarDenoise { .. } => {
                Self::GuitarDenoise(Box::new(crate::guitar_denoise::GuitarDenoise::new(rate)))
            }
            EffectSettings::GuitarFocus { .. } => {
                Self::GuitarFocus(Box::new(crate::guitar_focus::GuitarFocus::new(rate)))
            }
            EffectSettings::Forge { patch, files } => {
                let mut amp = noctave_forge::Engine::new(rate as f32);
                // Install the IR/model before the cold reset, as in VST state
                // recall. A fade from a previous rig is only for live edits.
                let _ = amp.set_assets(files);
                amp.set_patch(**patch);
                amp.reset();
                Self::Forge(Box::new(amp))
            }
            EffectSettings::GuitarAmpCab { .. } => {
                Self::GuitarAmpCab(Box::new(GuitarAmpCab::new(rate)))
            }
            EffectSettings::DynamicEq { .. } | EffectSettings::BusCompressor { .. } => Self::Dynamics(Box::default()),
            EffectSettings::Eq { .. } | EffectSettings::Spectrum { .. } => Self::Eq(Box::new(Equalizer::new())),
            EffectSettings::Reverb { .. } => Self::Reverb(Box::new(Reverb::new(rate))),
            EffectSettings::Delay { .. } => Self::Delay(Delay::new(rate)),
            EffectSettings::Chorus { .. } => Self::Chorus(Chorus::new(rate)),
            EffectSettings::Compressor { .. } => Self::Compressor(Compressor::new()),
            EffectSettings::Saturation { .. } => Self::Saturation(Saturation::new(rate)),
            EffectSettings::Distortion { .. } => Self::Distortion(Box::new(GuitarProcessor::new(
                GuitarVoice::Distortion,
                rate,
            ))),
            EffectSettings::Overdrive { .. } => {
                Self::Overdrive(Box::new(GuitarProcessor::new(GuitarVoice::Overdrive, rate)))
            }
            EffectSettings::Fuzz { .. } => {
                Self::Fuzz(Box::new(GuitarProcessor::new(GuitarVoice::Fuzz, rate)))
            }
            EffectSettings::SuperThin { .. } => {
                Self::SuperThin(Box::new(GuitarProcessor::new(GuitarVoice::SuperThin, rate)))
            }
            EffectSettings::Limiter { .. } => Self::Limiter(Box::new(Limiter::new())),
            EffectSettings::Gain { .. } => Self::Gain(Gain::new(rate)),
            EffectSettings::StereoWidth { .. } => Self::StereoWidth(SmoothedValue::new(rate)),
        };
        result.update(settings, rate);
        result
    }

    fn update(&mut self, settings: &EffectSettings, rate: u32) {
        match (self, settings) {
            (Self::PitchShift(processor), EffectSettings::PitchShift { .. }) => {
                processor.update(settings, rate)
            }
            (Self::GuitarDenoise(processor), EffectSettings::GuitarDenoise { .. }) => {
                processor.update(settings, rate)
            }
            (Self::GuitarFocus(processor), EffectSettings::GuitarFocus { .. }) => {
                processor.update(settings, rate)
            }
            (Self::Forge(amp), EffectSettings::Forge { patch, files }) => {
                if amp.set_assets(files).is_ok() {
                    amp.set_patch(**patch);
                }
            }
            (Self::GuitarAmpCab(processor), EffectSettings::GuitarAmpCab { .. }) => {
                processor.update(settings, rate)
            }
            (Self::Dynamics(d), settings) => d.update(settings, rate),
            (Self::Eq(eq), EffectSettings::Eq { bands } | EffectSettings::Spectrum { bands }) => eq.update(bands, rate),
            (
                Self::Reverb(reverb),
                EffectSettings::Reverb {
                    mix,
                    size,
                    damping,
                    predelay_ms,
                    decay_seconds,
                },
            ) => reverb.update(*mix, *size, *damping, *predelay_ms, *decay_seconds, rate),
            (
                Self::Delay(delay),
                EffectSettings::Delay {
                    time_ms,
                    feedback,
                    mix,
                    repeats_low_pass_hz,
                },
            ) => {
                delay.update(*time_ms, *feedback, *mix, *repeats_low_pass_hz, rate);
            }
            (
                Self::Chorus(chorus),
                EffectSettings::Chorus {
                    rate_hz,
                    depth_ms,
                    mix,
                },
            ) => {
                chorus.update(*rate_hz, *depth_ms, *mix, rate);
            }
            (
                Self::Compressor(compressor),
                EffectSettings::Compressor {
                    threshold_db,
                    ratio,
                    attack_ms,
                    release_ms,
                    knee_db,
                    makeup_db,
                },
            ) => {
                compressor.threshold = clamp(*threshold_db, -60.0, 0.0, -18.0);
                compressor.slope = 1.0 / clamp(*ratio, 1.0, 20.0, 4.0) - 1.0;
                compressor.attack = time_coefficient(*attack_ms, 0.1, 100.0, 10.0, rate);
                compressor.release = time_coefficient(*release_ms, 10.0, 2000.0, 120.0, rate);
                compressor.knee = clamp(*knee_db, 0.0, 24.0, 6.0);
                compressor.makeup = db_gain(clamp(*makeup_db, -12.0, 24.0, 0.0));
            }
            (Self::Saturation(saturation), EffectSettings::Saturation { drive_db, mix }) => {
                saturation.drive = db_gain(clamp(*drive_db, 0.0, 36.0, 6.0));
                saturation.normalization = saturation.drive.tanh().recip();
                saturation.mix.set(clamp(*mix, 0.0, 1.0, 0.5));
            }
            (Self::Distortion(processor), EffectSettings::Distortion { .. })
            | (Self::Overdrive(processor), EffectSettings::Overdrive { .. })
            | (Self::Fuzz(processor), EffectSettings::Fuzz { .. })
            | (Self::SuperThin(processor), EffectSettings::SuperThin { .. }) => {
                processor.update(settings, rate);
            }
            (
                Self::Limiter(limiter),
                EffectSettings::Limiter {
                    ceiling_db,
                    release_ms,
                    true_peak,
                },
            ) => {
                limiter.ceiling = db_gain(clamp(*ceiling_db, -24.0, 0.0, -1.0));
                limiter.release = time_coefficient(*release_ms, 10.0, 2000.0, 80.0, rate);
                limiter.set_true_peak(*true_peak);
            }
            (Self::Gain(gain), EffectSettings::Gain { gain_db }) => {
                gain.level.set(db_gain(clamp(*gain_db, -60.0, 24.0, 0.0)));
            }
            (Self::StereoWidth(width), EffectSettings::StereoWidth { width: value }) => {
                width.set(clamp(*value, 0.0, 2.0, 1.0));
            }
            _ => {}
        }
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        match self {
            Self::PitchShift(processor) => processor.process(frames),
            Self::GuitarDenoise(processor) => processor.process(frames),
            Self::GuitarFocus(processor) => processor.process(frames),
            Self::Forge(processor) => processor.process(frames),
            Self::GuitarAmpCab(processor) => processor.process(frames),
            Self::Dynamics(d) => d.process(frames, None),
            Self::Eq(processor) => processor.process(frames),
            Self::Reverb(processor) => processor.process(frames),
            Self::Delay(processor) => processor.process(frames),
            Self::Chorus(processor) => processor.process(frames),
            Self::Compressor(processor) => processor.process(frames),
            Self::Saturation(processor) => processor.process(frames),
            Self::Distortion(processor)
            | Self::Overdrive(processor)
            | Self::Fuzz(processor)
            | Self::SuperThin(processor) => processor.process(frames),
            Self::Limiter(processor) => processor.process(frames),
            Self::Gain(processor) => processor.process(frames),
            Self::StereoWidth(width) => {
                for frame in frames {
                    let scale = width.next();
                    if scale == 1.0 {
                        continue;
                    }
                    let mid = (frame[0] + frame[1]) * 0.5;
                    let side = (frame[0] - frame[1]) * 0.5 * scale;
                    *frame = [mid + side, mid - side];
                }
            }
        }
    }

    fn reset(&mut self) {
        match self {
            Self::PitchShift(processor) => processor.reset(),
            Self::GuitarDenoise(processor) => processor.reset(),
            Self::GuitarFocus(processor) => processor.reset(),
            Self::Forge(processor) => processor.reset(),
            Self::GuitarAmpCab(processor) => processor.reset(),
            Self::Dynamics(d) => d.reset(),
            Self::Eq(processor) => processor.reset(),
            Self::Reverb(processor) => processor.reset(),
            Self::Delay(processor) => processor.reset(),
            Self::Chorus(processor) => {
                processor.line.reset();
                processor.phase = 0.0;
                processor.mix.reset();
            }
            Self::Compressor(processor) => processor.envelope = 0.0,
            Self::Limiter(processor) => processor.reset(),
            Self::Saturation(processor) => processor.mix.reset(),
            Self::Distortion(processor)
            | Self::Overdrive(processor)
            | Self::Fuzz(processor)
            | Self::SuperThin(processor) => processor.reset(),
            Self::Gain(processor) => processor.level.reset(),
            Self::StereoWidth(width) => width.reset(),
        }
    }

    fn tail_seconds(&self, rate: u32) -> f64 {
        match self {
            Self::PitchShift(processor) => processor.tail_seconds(rate),
            Self::GuitarDenoise(processor) => processor.tail_seconds(rate),
            Self::GuitarFocus(processor) => processor.tail_seconds(rate),
            Self::Forge(processor) => processor.tail_seconds(rate),
            Self::GuitarAmpCab(processor) => processor.tail_seconds(rate),
            Self::Eq(eq) => eq
                .bands
                .iter()
                .filter(|band| band.active)
                .map(|band| band.coefficients.tail_seconds(rate))
                .fold(0.0_f64, f64::max),
            Self::Distortion(processor)
            | Self::Overdrive(processor)
            | Self::Fuzz(processor)
            | Self::SuperThin(processor) => processor.tail_seconds(rate),
            Self::Delay(delay) if delay.mix.audible() => delay.tail_seconds(rate),
            Self::Reverb(reverb) if reverb.mix.audible() => {
                reverb.predelay as f64 / rate as f64
                    + reverb.decay_seconds * (80.0 / 60.0)
                    + reverb.diffusion_seconds
            }
            Self::Chorus(chorus) if chorus.mix.audible() => {
                (chorus.base_frames + chorus.depth_frames) as f64 / rate as f64
            }
            _ => 0.0,
        }
    }

    fn latency_frames(&self) -> usize {
        match self {
            Self::PitchShift(processor) => processor.latency_frames(),
            Self::Forge(processor) => processor.latency_frames(),
            Self::GuitarDenoise(processor) => processor.latency_frames(),
            Self::Limiter(limiter) if limiter.true_peak => LIMITER_TRUE_PEAK_LATENCY_FRAMES,
            Self::Distortion(processor)
            | Self::Overdrive(processor)
            | Self::Fuzz(processor)
            | Self::SuperThin(processor)
                if processor.mix.audible() =>
            {
                GUITAR_LATENCY_FRAMES
            }
            Self::GuitarAmpCab(processor) if processor.mix.audible() => GUITAR_LATENCY_FRAMES,
            _ => 0,
        }
    }
}

fn clamp(value: f32, minimum: f32, maximum: f32, fallback: f32) -> f32 {
    if value.is_finite() {
        value.clamp(minimum, maximum)
    } else {
        fallback
    }
}

fn db_gain(db: f32) -> f32 {
    10.0_f32.powf(db / 20.0)
}

fn clean(value: f32) -> f32 {
    if value.is_finite() { value } else { 0.0 }
}

fn state(value: f32) -> f32 {
    if value.is_finite() && value.abs() >= 1e-24 {
        value
    } else {
        0.0
    }
}

fn time_coefficient(ms: f32, low: f32, high: f32, fallback: f32, rate: u32) -> f32 {
    (-1.0 / (clamp(ms, low, high, fallback) * 0.001 * rate as f32)).exp()
}

/// Initial settings apply immediately. Later knob updates approach their new
/// gain/mix over 5 ms without allocating or changing the processor's history.
struct SmoothedValue {
    current: f32,
    target: f32,
    coefficient: f32,
    initialized: bool,
}

impl SmoothedValue {
    fn new(rate: u32) -> Self {
        Self {
            current: 0.0,
            target: 0.0,
            coefficient: (-1.0 / (rate as f32 * 0.005)).exp(),
            initialized: false,
        }
    }
    fn set(&mut self, value: f32) {
        self.target = value;
        if !self.initialized {
            self.current = value;
            self.initialized = true;
        }
    }
    fn next(&mut self) -> f32 {
        if (self.current - self.target).abs() < 1e-6 {
            self.current = self.target;
        } else {
            self.current = self.target + self.coefficient * (self.current - self.target);
        }
        self.current
    }
    fn audible(&self) -> bool {
        self.current > 0.0 || self.target > 0.0
    }
    fn reset(&mut self) {
        self.current = self.target;
    }
}

#[derive(Clone, Copy)]
struct BiquadCoefficients {
    b: [f64; 3],
    a: [f64; 2],
}

impl BiquadCoefficients {
    const IDENTITY: Self = Self {
        b: [1.0, 0.0, 0.0],
        a: [0.0; 2],
    };

    fn from_band(band: EqBand, rate: u32) -> Self {
        if !band.enabled {
            return Self::IDENTITY;
        }
        let gain = clamp(band.gain_db, -24.0, 24.0, 0.0) as f64;
        if gain == 0.0
            && matches!(
                band.filter,
                EqFilter::Bell | EqFilter::LowShelf | EqFilter::HighShelf
            )
        {
            return Self::IDENTITY;
        }
        let rate = rate.clamp(1, 384_000) as f64;
        let frequency = clamp(band.frequency_hz, 20.0, 20000.0, 1000.0) as f64;
        let omega = TAU * frequency.min(rate * 0.49) / rate;
        let (sin, cos) = omega.sin_cos();
        let alpha = sin / (2.0 * clamp(band.q, 0.1, 18.0, 0.707) as f64);
        let a = 10.0_f64.powf(gain / 40.0);
        let shelf = 2.0 * a.sqrt() * alpha;
        let (b, denominator) = match band.filter {
            EqFilter::HighPass => (
                [(1.0 + cos) / 2.0, -(1.0 + cos), (1.0 + cos) / 2.0],
                [1.0 + alpha, -2.0 * cos, 1.0 - alpha],
            ),
            EqFilter::LowPass => (
                [(1.0 - cos) / 2.0, 1.0 - cos, (1.0 - cos) / 2.0],
                [1.0 + alpha, -2.0 * cos, 1.0 - alpha],
            ),
            EqFilter::Bell => (
                [1.0 + alpha * a, -2.0 * cos, 1.0 - alpha * a],
                [1.0 + alpha / a, -2.0 * cos, 1.0 - alpha / a],
            ),
            EqFilter::LowShelf => (
                [
                    a * ((a + 1.0) - (a - 1.0) * cos + shelf),
                    2.0 * a * ((a - 1.0) - (a + 1.0) * cos),
                    a * ((a + 1.0) - (a - 1.0) * cos - shelf),
                ],
                [
                    (a + 1.0) + (a - 1.0) * cos + shelf,
                    -2.0 * ((a - 1.0) + (a + 1.0) * cos),
                    (a + 1.0) + (a - 1.0) * cos - shelf,
                ],
            ),
            EqFilter::HighShelf => (
                [
                    a * ((a + 1.0) + (a - 1.0) * cos + shelf),
                    -2.0 * a * ((a - 1.0) + (a + 1.0) * cos),
                    a * ((a + 1.0) + (a - 1.0) * cos - shelf),
                ],
                [
                    (a + 1.0) - (a - 1.0) * cos + shelf,
                    2.0 * ((a - 1.0) - (a + 1.0) * cos),
                    (a + 1.0) - (a - 1.0) * cos - shelf,
                ],
            ),
        };
        Self {
            b: b.map(|value| value / denominator[0]),
            a: [
                denominator[1] / denominator[0],
                denominator[2] / denominator[0],
            ],
        }
    }

    fn response_db(self, frequency: f64, rate: u32) -> f64 {
        let omega = TAU * frequency / rate.max(1) as f64;
        let (sin, cos) = omega.sin_cos();
        let (sin2, cos2) = (omega * 2.0).sin_cos();
        let nr = self.b[0] + self.b[1] * cos + self.b[2] * cos2;
        let ni = self.b[1] * sin + self.b[2] * sin2;
        let dr = 1.0 + self.a[0] * cos + self.a[1] * cos2;
        let di = self.a[0] * sin + self.a[1] * sin2;
        10.0 * ((nr * nr + ni * ni).max(1e-30) / (dr * dr + di * di).max(1e-30)).log10()
    }

    fn tail_seconds(self, rate: u32) -> f64 {
        let discriminant = self.a[0] * self.a[0] - 4.0 * self.a[1];
        let radius = if discriminant < 0.0 {
            self.a[1].max(0.0).sqrt()
        } else {
            let root = discriminant.sqrt();
            ((-self.a[0] + root) * 0.5)
                .abs()
                .max(((-self.a[0] - root) * 0.5).abs())
        };
        if radius > 0.0 && radius < 1.0 {
            (1e-4_f64.ln() / radius.ln() / rate.max(1) as f64).min(30.0)
        } else {
            0.0
        }
    }
}

/// Uses the same coefficients as the audible EQ; this is a filter-response
/// graph, not an analysis of the incoming signal.
pub fn eq_response_db(bands: &[EqBand; 8], frequency_hz: f32, sample_rate: u32) -> f32 {
    let rate = sample_rate.clamp(1, 384_000);
    let frequency = if frequency_hz.is_finite() {
        (frequency_hz as f64).clamp(0.0, rate as f64 * 0.4999)
    } else {
        1000.0_f64.min(rate as f64 * 0.4999)
    };
    bands
        .iter()
        .map(|band| BiquadCoefficients::from_band(*band, rate).response_db(frequency, rate))
        .sum::<f64>()
        .clamp(-300.0, 300.0) as f32
}

struct EqStage {
    coefficients: BiquadCoefficients,
    z: [[f64; 2]; 2],
    active: bool,
}

impl EqStage {
    fn new() -> Self {
        Self {
            coefficients: BiquadCoefficients::IDENTITY,
            z: [[0.0; 2]; 2],
            active: false,
        }
    }
}

struct Equalizer {
    bands: [EqStage; 8],
}

impl Equalizer {
    fn new() -> Self {
        Self {
            bands: std::array::from_fn(|_| EqStage::new()),
        }
    }

    fn update(&mut self, bands: &[EqBand; 8], rate: u32) {
        for (stage, band) in self.bands.iter_mut().zip(bands) {
            let active = band.enabled
                && (matches!(band.filter, EqFilter::HighPass | EqFilter::LowPass)
                    || clamp(band.gain_db, -24.0, 24.0, 0.0) != 0.0);
            if active != stage.active {
                stage.z = [[0.0; 2]; 2];
            }
            stage.active = active;
            stage.coefficients = BiquadCoefficients::from_band(*band, rate);
        }
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        for stage in &mut self.bands {
            if !stage.active {
                continue;
            }
            let coefficients = stage.coefficients;
            for frame in &mut *frames {
                for (sample, z) in frame.iter_mut().zip(&mut stage.z) {
                    let input = clean(*sample) as f64;
                    let output = coefficients.b[0] * input + z[0];
                    z[0] = coefficients.b[1] * input - coefficients.a[0] * output + z[1];
                    z[1] = coefficients.b[2] * input - coefficients.a[1] * output;
                    for value in z {
                        if !value.is_finite() || value.abs() < 1e-24 {
                            *value = 0.0;
                        }
                    }
                    *sample = clean(output as f32);
                }
            }
        }
    }

    fn reset(&mut self) {
        for band in &mut self.bands {
            band.z = [[0.0; 2]; 2];
        }
    }
}

struct StereoDelayLine {
    samples: Box<[[f32; 2]]>,
    write: usize,
}

impl StereoDelayLine {
    fn new(capacity: usize) -> Self {
        Self {
            samples: vec![[0.0; 2]; capacity.max(4)].into_boxed_slice(),
            write: 0,
        }
    }

    /// Read before writing the current sample: 1 frame means the preceding
    /// sample, with fractional interpolation between adjacent older frames.
    fn read(&self, delay: f32, channel: usize) -> f32 {
        let delay = delay.clamp(1.0, (self.samples.len() - 2) as f32);
        let integer = delay.floor() as usize;
        let fraction = delay - integer as f32;
        let a = (self.write + self.samples.len() - integer) % self.samples.len();
        let b = (a + self.samples.len() - 1) % self.samples.len();
        self.samples[a][channel] + (self.samples[b][channel] - self.samples[a][channel]) * fraction
    }

    fn push(&mut self, frame: [f32; 2]) {
        self.samples[self.write] = frame.map(state);
        self.write += 1;
        if self.write == self.samples.len() {
            self.write = 0;
        }
    }

    fn reset(&mut self) {
        self.samples.fill([0.0; 2]);
        self.write = 0;
    }
}

struct Delay {
    line: StereoDelayLine,
    frames: f32,
    feedback: f32,
    mix: SmoothedValue,
    repeats_pole: f32,
    filtered_repeat: [f32; 2],
}

impl Delay {
    fn new(rate: u32) -> Self {
        Self {
            line: StereoDelayLine::new(rate as usize * 2 + 4),
            frames: 1.0,
            feedback: 0.0,
            mix: SmoothedValue::new(rate),
            repeats_pole: 0.0,
            filtered_repeat: [0.0; 2],
        }
    }
    fn update(
        &mut self,
        time_ms: f32,
        feedback: f32,
        mix: f32,
        repeats_low_pass_hz: Option<f32>,
        rate: u32,
    ) {
        self.frames = (clamp(time_ms, 1.0, 2000.0, 300.0) * 0.001 * rate as f32).max(1.0);
        self.feedback = clamp(feedback, 0.0, 0.95, 0.35);
        self.mix.set(clamp(mix, 0.0, 1.0, 0.25));
        self.repeats_pole = repeats_low_pass_hz.map_or(0.0, |hz| {
            let hz = clamp(hz, 500.0, 16000.0, 4000.0).min(rate as f32 * 0.45);
            // Place the digital one-pole filter's -3 dB point at hz.
            let theta = std::f32::consts::TAU * hz / rate as f32;
            let k = 2.0 - theta.cos();
            (k + (k * k - 1.0).sqrt()).recip()
        });
        if self.repeats_pole == 0.0 {
            self.filtered_repeat = [0.0; 2];
        }
    }
    fn process(&mut self, frames: &mut [[f32; 2]]) {
        for frame in frames {
            let input = frame.map(clean);
            let mut wet: [f32; 2] = std::array::from_fn(|channel| self.line.read(self.frames, channel));
            if self.repeats_pole > 0.0 {
                for (tap, filtered) in wet.iter_mut().zip(&mut self.filtered_repeat) {
                    *filtered = state(*tap * (1.0 - self.repeats_pole) + *filtered * self.repeats_pole);
                    *tap = *filtered;
                }
            }
            self.line.push(std::array::from_fn(|channel| {
                clean(input[channel] + wet[channel] * self.feedback)
            }));
            let mix = self.mix.next();
            if mix > 0.0 {
                *frame = std::array::from_fn(|channel| {
                    clean(input[channel] * (1.0 - mix) + wet[channel] * mix)
                });
            }
        }
    }

    fn reset(&mut self) {
        self.line.reset();
        self.mix.reset();
        self.filtered_repeat = [0.0; 2];
    }

    fn tail_seconds(&self, rate: u32) -> f64 {
        self.tail_with_feedback(self.feedback, rate)
    }

    fn tail_with_feedback(&self, feedback: f32, rate: u32) -> f64 {
        let frames_to_threshold = |pole: f32| {
            if pole > 0.0 {
                (1e-4_f64.ln() / f64::from(pole).ln()).ceil()
            } else {
                0.0
            }
        };
        let repeats = frames_to_threshold(feedback) + 1.0;
        (f64::from(self.frames) + frames_to_threshold(self.repeats_pole)) * repeats / f64::from(rate)
    }
}

struct Chorus {
    line: StereoDelayLine,
    base_frames: f32,
    depth_frames: f32,
    increment: f64,
    phase: f64,
    mix: SmoothedValue,
}

impl Chorus {
    fn new(rate: u32) -> Self {
        Self {
            line: StereoDelayLine::new((rate as f64 * 0.032).ceil() as usize + 4),
            base_frames: rate as f32 * 0.016,
            depth_frames: 1.0,
            increment: 0.0,
            phase: 0.0,
            mix: SmoothedValue::new(rate),
        }
    }
    fn update(&mut self, rate_hz: f32, depth_ms: f32, mix: f32, rate: u32) {
        self.depth_frames = clamp(depth_ms, 0.1, 15.0, 3.0) * 0.001 * rate as f32;
        self.increment = clamp(rate_hz, 0.05, 10.0, 0.7) as f64 / rate as f64;
        self.mix.set(clamp(mix, 0.0, 1.0, 0.35));
    }
    fn process(&mut self, frames: &mut [[f32; 2]]) {
        for frame in frames {
            let input = frame.map(clean);
            let wet: [f32; 2] = std::array::from_fn(|channel| {
                let modulation = (TAU * (self.phase + channel as f64 * 0.25)).sin() as f32;
                self.line
                    .read(self.base_frames + modulation * self.depth_frames, channel)
            });
            self.line.push(input);
            self.phase = (self.phase + self.increment).fract();
            let mix = self.mix.next();
            if mix > 0.0 {
                *frame = std::array::from_fn(|channel| {
                    clean(input[channel] * (1.0 - mix) + wet[channel] * mix)
                });
            }
        }
    }
}

struct Comb {
    samples: Box<[f32]>,
    write: usize,
    length: usize,
    feedback: f32,
    damping: f32,
    filtered: f32,
    nominal_seconds: f64,
}

impl Comb {
    fn new(rate: u32, nominal: usize) -> Self {
        let nominal_seconds = nominal as f64 / 44100.0;
        let capacity = (nominal_seconds * rate as f64 * 1.6).ceil() as usize + 2;
        Self {
            samples: vec![0.0; capacity.max(2)].into_boxed_slice(),
            write: 0,
            length: 1,
            feedback: 0.0,
            damping: 0.0,
            filtered: 0.0,
            nominal_seconds,
        }
    }
    fn configure(&mut self, size: f32, damping: f32, decay: f64, rate: u32) {
        self.length = (self.nominal_seconds * (0.6 + size as f64) * rate as f64)
            .round()
            .max(1.0) as usize;
        self.length = self.length.min(self.samples.len());
        self.write %= self.length;
        self.set_decay(decay, rate);
        self.damping = 0.05 + damping * 0.9;
    }

    fn set_decay(&mut self, decay: f64, rate: u32) {
        self.feedback =
            (-3.0 * 10.0_f64.ln() * self.length as f64 / rate as f64 / decay).exp() as f32;
    }
    fn process(&mut self, input: f32) -> f32 {
        let delayed = self.samples[self.write];
        self.filtered = state(delayed * (1.0 - self.damping) + self.filtered * self.damping);
        self.samples[self.write] = state(input + self.filtered * self.feedback);
        self.write += 1;
        if self.write == self.length {
            self.write = 0;
        }
        delayed
    }
    fn reset(&mut self) {
        self.samples.fill(0.0);
        self.filtered = 0.0;
        self.write = 0;
    }
}

struct AllPass {
    samples: Box<[f32]>,
    write: usize,
}

impl AllPass {
    fn new(rate: u32, nominal: usize) -> Self {
        let length = (nominal as f64 / 44100.0 * rate as f64).round().max(1.0) as usize;
        Self {
            samples: vec![0.0; length].into_boxed_slice(),
            write: 0,
        }
    }
    fn process(&mut self, input: f32) -> f32 {
        let delayed = self.samples[self.write];
        let output = delayed - input * 0.5;
        self.samples[self.write] = state(input + output * 0.5);
        self.write += 1;
        if self.write == self.samples.len() {
            self.write = 0;
        }
        state(output)
    }
    fn reset(&mut self) {
        self.samples.fill(0.0);
        self.write = 0;
    }
}

struct Reverb {
    predelay_line: StereoDelayLine,
    predelay: f32,
    combs: [[Comb; 8]; 2],
    diffusion: [[AllPass; 4]; 2],
    decay_seconds: f64,
    diffusion_seconds: f64,
    mix: SmoothedValue,
}

impl Reverb {
    fn new(rate: u32) -> Self {
        const COMBS: [usize; 8] = [1116, 1188, 1277, 1356, 1422, 1491, 1557, 1617];
        const ALL_PASS: [usize; 4] = [556, 441, 341, 225];
        Self {
            predelay_line: StereoDelayLine::new((rate as f64 * 0.2).ceil() as usize + 4),
            predelay: 0.0,
            combs: std::array::from_fn(|channel| {
                std::array::from_fn(|index| Comb::new(rate, COMBS[index] + channel * 23))
            }),
            diffusion: std::array::from_fn(|channel| {
                std::array::from_fn(|index| AllPass::new(rate, ALL_PASS[index] + channel * 23))
            }),
            decay_seconds: 1.0,
            diffusion_seconds: 0.2,
            mix: SmoothedValue::new(rate),
        }
    }
    fn update(
        &mut self,
        mix: f32,
        size: f32,
        damping: f32,
        predelay_ms: f32,
        decay_seconds: Option<f32>,
        rate: u32,
    ) {
        self.mix.set(clamp(mix, 0.0, 1.0, 0.25));
        let size = clamp(size, 0.0, 1.0, 0.5);
        let damping = clamp(damping, 0.0, 1.0, 0.5);
        self.predelay = clamp(predelay_ms, 0.0, 200.0, 15.0) * 0.001 * rate as f32;
        self.decay_seconds = decay_seconds
            .map(|seconds| f64::from(clamp(seconds, 0.2, 12.0, 3.2)))
            .unwrap_or_else(|| reverb_room_decay_seconds(size));
        for comb in self.combs.iter_mut().flatten() {
            comb.configure(size, damping, self.decay_seconds, rate);
        }
        self.diffusion_seconds = self
            .diffusion
            .iter()
            .map(|channel| {
                channel
                    .iter()
                    .map(|allpass| allpass.samples.len() as f64 / rate as f64)
                    .sum::<f64>()
            })
            .fold(0.0_f64, f64::max)
            * (1e-4_f64.ln() / 0.5_f64.ln());
    }
    fn process(&mut self, frames: &mut [[f32; 2]]) {
        for frame in frames {
            let dry = frame.map(clean);
            let delayed = if self.predelay >= 1.0 {
                std::array::from_fn(|channel| self.predelay_line.read(self.predelay, channel))
            } else {
                dry
            };
            self.predelay_line.push(dry);
            let input = [
                delayed[0] * 0.7 + delayed[1] * 0.3,
                delayed[1] * 0.7 + delayed[0] * 0.3,
            ];
            let wet: [f32; 2] = std::array::from_fn(|channel| {
                let mut wet = self.combs[channel]
                    .iter_mut()
                    .map(|comb| comb.process(input[channel]))
                    .sum::<f32>()
                    * 0.125;
                for allpass in &mut self.diffusion[channel] {
                    wet = allpass.process(wet);
                }
                wet
            });
            let mix = self.mix.next();
            if mix > 0.0 {
                *frame = std::array::from_fn(|channel| {
                    clean(dry[channel] * (1.0 - mix) + wet[channel] * mix)
                });
            }
        }
    }
    fn reset(&mut self) {
        self.predelay_line.reset();
        self.mix.reset();
        for comb in self.combs.iter_mut().flatten() {
            comb.reset();
        }
        for allpass in self.diffusion.iter_mut().flatten() {
            allpass.reset();
        }
    }
}

struct Compressor {
    envelope: f32,
    threshold: f32,
    slope: f32,
    attack: f32,
    release: f32,
    knee: f32,
    makeup: f32,
}

impl Compressor {
    fn new() -> Self {
        Self {
            envelope: 0.0,
            threshold: -18.0,
            slope: -0.75,
            attack: 0.0,
            release: 0.0,
            knee: 6.0,
            makeup: 1.0,
        }
    }
    fn process(&mut self, frames: &mut [[f32; 2]]) {
        self.process_keyed(frames, None);
    }

    fn process_keyed(&mut self, frames: &mut [[f32; 2]], key: Option<&[[f32; 2]]>) {
        for (index, frame) in frames.iter_mut().enumerate() {
            let input = frame.map(clean);
            let detector = key.map_or(input, |key| {
                key.get(index).copied().unwrap_or([0.0; 2]).map(clean)
            });
            let level = detector[0].abs().max(detector[1].abs());
            let coefficient = if level > self.envelope {
                self.attack
            } else {
                self.release
            };
            self.envelope = state(level + coefficient * (self.envelope - level));
            let over = 20.0 * self.envelope.max(1e-12).log10() - self.threshold;
            let reduction = if self.knee > 0.0 && over.abs() < self.knee * 0.5 {
                self.slope * (over + self.knee * 0.5).powi(2) / (2.0 * self.knee)
            } else if over > 0.0 {
                self.slope * over
            } else {
                0.0
            };
            let gain = db_gain(reduction) * self.makeup;
            *frame = input.map(|sample| clean(sample * gain));
        }
    }
}

#[derive(Clone, Copy)]
enum GuitarVoice {
    Distortion,
    Overdrive,
    Fuzz,
    SuperThin,
}

/// A separate state per channel keeps guitar voicing and clipping stereo-safe.
/// Coefficient preparation stays on the control worker, like the main EQ.
struct GuitarFilter {
    coefficients: BiquadCoefficients,
    z: [[f64; 2]; 2],
}

impl GuitarFilter {
    fn new() -> Self {
        Self {
            coefficients: BiquadCoefficients::IDENTITY,
            z: [[0.0; 2]; 2],
        }
    }

    fn set(&mut self, filter: EqFilter, frequency: f32, gain: f32, q: f32, rate: u32) {
        self.coefficients = BiquadCoefficients::from_band(
            EqBand {
                enabled: true,
                filter,
                frequency_hz: frequency,
                gain_db: gain,
                q,
            },
            rate,
        );
    }

    fn process(&mut self, sample: f32, channel: usize) -> f32 {
        let coefficients = self.coefficients;
        let input = clean(sample) as f64;
        let z = &mut self.z[channel];
        let output = coefficients.b[0] * input + z[0];
        z[0] = coefficients.b[1] * input - coefficients.a[0] * output + z[1];
        z[1] = coefficients.b[2] * input - coefficients.a[1] * output;
        for value in z {
            if !value.is_finite() || value.abs() < 1e-24 {
                *value = 0.0;
            }
        }
        clean(output as f32)
    }

    fn reset(&mut self) {
        self.z = [[0.0; 2]; 2];
    }
}

const GUITAR_FIR_TAPS: usize = 65;
const GUITAR_UP_TAPS: usize = 17;
const GUITAR_OVERSAMPLE: usize = 4;
const GUITAR_LATENCY_FRAMES: usize = (GUITAR_FIR_TAPS - 1) / GUITAR_OVERSAMPLE;

/// 4x polyphase interpolation and FIR decimation surround the nonlinear stage.
/// The Blackman-windowed sinc has unity DC gain and a cutoff below the host
/// Nyquist frequency. Fixed rings, including all FIR history, are allocated
/// when the processor is created; the callback performs no allocation.
struct GuitarOversampler {
    coefficients: [f32; GUITAR_FIR_TAPS],
    up: [f32; GUITAR_UP_TAPS],
    down: [f32; GUITAR_FIR_TAPS],
    up_write: usize,
    down_write: usize,
}

impl GuitarOversampler {
    fn new() -> Self {
        let mut coefficients = std::array::from_fn(|index| {
            let position = index as f64 - (GUITAR_FIR_TAPS - 1) as f64 * 0.5;
            let cutoff = 0.1125_f64;
            let sinc = if position == 0.0 {
                2.0 * cutoff
            } else {
                (TAU * cutoff * position).sin() / (std::f64::consts::PI * position)
            };
            let phase = TAU * index as f64 / (GUITAR_FIR_TAPS - 1) as f64;
            let window = 0.42 - 0.5 * phase.cos() + 0.08 * (2.0 * phase).cos();
            (sinc * window) as f32
        });
        let sum: f32 = coefficients.iter().sum();
        for value in &mut coefficients {
            *value /= sum;
        }
        Self {
            coefficients,
            up: [0.0; GUITAR_UP_TAPS],
            down: [0.0; GUITAR_FIR_TAPS],
            up_write: 0,
            down_write: 0,
        }
    }

    fn process(&mut self, input: f32, mut shape: impl FnMut(f32) -> f32) -> f32 {
        self.up[self.up_write] = input;
        let mut output = 0.0;
        for phase in 0..GUITAR_OVERSAMPLE {
            let mut interpolated = 0.0;
            for tap in (phase..GUITAR_FIR_TAPS).step_by(GUITAR_OVERSAMPLE) {
                let history =
                    (self.up_write + GUITAR_UP_TAPS - tap / GUITAR_OVERSAMPLE) % GUITAR_UP_TAPS;
                interpolated += self.coefficients[tap] * self.up[history];
            }
            self.down[self.down_write] = shape(interpolated * GUITAR_OVERSAMPLE as f32);
            self.down_write = (self.down_write + 1) % GUITAR_FIR_TAPS;
            // Decimation at phase zero retains the two FIRs' exact 16-host-
            // frame group delay, so a fixed dry ring can align parallel mix.
            if phase == 0 {
                for tap in 0..GUITAR_FIR_TAPS {
                    let history = (self.down_write + GUITAR_FIR_TAPS - 1 - tap) % GUITAR_FIR_TAPS;
                    output += self.coefficients[tap] * self.down[history];
                }
            }
        }
        self.up_write = (self.up_write + 1) % GUITAR_UP_TAPS;
        clean(output)
    }

    fn reset(&mut self) {
        self.up.fill(0.0);
        self.down.fill(0.0);
        self.up_write = 0;
        self.down_write = 0;
    }
}

struct GuitarProcessor {
    voice: GuitarVoice,
    input_cut: [GuitarFilter; 2],
    character: GuitarFilter,
    tone: [GuitarFilter; 2],
    presence: GuitarFilter,
    dc_cut: GuitarFilter,
    oversampling: [GuitarOversampler; 2],
    dry_history: [[f32; 2]; GUITAR_LATENCY_FRAMES],
    dry_write: usize,
    drive: SmoothedValue,
    output: SmoothedValue,
    mix: SmoothedValue,
    bias: f32,
    sag: f32,
    edge: f32,
    gate_threshold: f32,
    gate_gain: f32,
    gate_attack: f32,
    gate_release: f32,
    envelope: f32,
    envelope_attack: f32,
    envelope_release: f32,
}

impl GuitarProcessor {
    fn new(voice: GuitarVoice, rate: u32) -> Self {
        Self {
            voice,
            input_cut: std::array::from_fn(|_| GuitarFilter::new()),
            character: GuitarFilter::new(),
            tone: std::array::from_fn(|_| GuitarFilter::new()),
            presence: GuitarFilter::new(),
            dc_cut: GuitarFilter::new(),
            oversampling: std::array::from_fn(|_| GuitarOversampler::new()),
            dry_history: [[0.0; 2]; GUITAR_LATENCY_FRAMES],
            dry_write: 0,
            drive: SmoothedValue::new(rate),
            output: SmoothedValue::new(rate),
            mix: SmoothedValue::new(rate),
            bias: 0.0,
            sag: 0.0,
            edge: 0.0,
            gate_threshold: 0.0,
            gate_gain: 0.0,
            gate_attack: 0.0,
            gate_release: 0.0,
            envelope: 0.0,
            envelope_attack: 0.0,
            envelope_release: 0.0,
        }
    }

    fn update(&mut self, settings: &EffectSettings, rate: u32) {
        let rate = rate.clamp(1, 384_000);
        let (drive, output, mix, low_cut, high_cut, focus, focus_gain, focus_q, presence) =
            match settings {
                EffectSettings::Distortion {
                    drive_db,
                    tightness,
                    tone_hz,
                    presence,
                    gate_db,
                    output_db,
                    mix,
                } => {
                    let tightness = clamp(*tightness, 0.0, 1.0, 0.55);
                    self.gate_threshold = db_gain(clamp(*gate_db, -80.0, 0.0, -55.0));
                    (
                        clamp(*drive_db, 0.0, 48.0, 24.0),
                        clamp(*output_db, -24.0, 12.0, -8.0),
                        clamp(*mix, 0.0, 1.0, 1.0),
                        35.0 + tightness * tightness * 205.0,
                        clamp(*tone_hz, 1200.0, 16000.0, 6800.0),
                        750.0,
                        -1.5 - tightness * 2.0,
                        0.8,
                        clamp(*presence, 0.0, 1.0, 0.35) * 6.0,
                    )
                }
                EffectSettings::Overdrive {
                    drive_db,
                    tone_hz,
                    bite,
                    output_db,
                    mix,
                } => {
                    let bite = clamp(*bite, 0.0, 1.0, 0.35);
                    (
                        clamp(*drive_db, 0.0, 36.0, 12.0),
                        clamp(*output_db, -24.0, 12.0, -6.0),
                        clamp(*mix, 0.0, 1.0, 1.0),
                        65.0 + bite * 115.0,
                        clamp(*tone_hz, 700.0, 14000.0, 5200.0),
                        720.0 + bite * 500.0,
                        2.0 + bite * 4.0,
                        0.7,
                        bite * 2.0,
                    )
                }
                EffectSettings::Fuzz {
                    drive_db,
                    tone_hz,
                    bias,
                    sag,
                    output_db,
                    mix,
                } => {
                    self.bias = clamp(*bias, -1.0, 1.0, 0.1);
                    self.sag = clamp(*sag, 0.0, 1.0, 0.35);
                    (
                        clamp(*drive_db, 0.0, 48.0, 24.0),
                        clamp(*output_db, -24.0, 12.0, -9.0),
                        clamp(*mix, 0.0, 1.0, 1.0),
                        28.0,
                        clamp(*tone_hz, 500.0, 14000.0, 3800.0),
                        480.0,
                        -2.5,
                        0.65,
                        0.0,
                    )
                }
                EffectSettings::SuperThin {
                    low_cut_hz,
                    high_cut_hz,
                    focus_hz,
                    resonance,
                    edge,
                    output_db,
                    mix,
                } => {
                    let low = clamp(*low_cut_hz, 100.0, 6000.0, 1200.0);
                    let high = clamp(*high_cut_hz, 1500.0, 18000.0, 8500.0).max(low + 100.0);
                    let resonance = clamp(*resonance, 0.2, 8.0, 2.0);
                    self.edge = clamp(*edge, 0.0, 1.0, 0.2);
                    (
                        0.0,
                        clamp(*output_db, -24.0, 12.0, -3.0),
                        clamp(*mix, 0.0, 1.0, 1.0),
                        low,
                        high,
                        clamp(*focus_hz, 300.0, 9000.0, 3200.0).clamp(low.min(8800.0), high),
                        3.0 + resonance * 1.25,
                        resonance,
                        self.edge * 3.0,
                    )
                }
                _ => return,
            };
        self.drive.set(db_gain(drive));
        self.output.set(db_gain(output));
        self.mix.set(mix);
        self.input_cut[0].set(EqFilter::HighPass, low_cut, 0.0, 0.707, rate);
        // Super Thin gets a 24 dB/octave bass cut. Other voices retain more
        // picking dynamics with a single 12 dB/octave input filter.
        self.input_cut[1].coefficients = if matches!(self.voice, GuitarVoice::SuperThin) {
            self.input_cut[0].coefficients
        } else {
            BiquadCoefficients::IDENTITY
        };
        self.character
            .set(EqFilter::Bell, focus, focus_gain, focus_q, rate);
        self.presence
            .set(EqFilter::HighShelf, 3400.0, presence, 0.707, rate);
        // Cascaded Butterworth sections suppress harsh clipping harmonics
        // above the chosen guitar tone cutoff without a resonant treble spike.
        self.tone[0].set(EqFilter::LowPass, high_cut, 0.0, 0.5411961, rate);
        self.tone[1].set(EqFilter::LowPass, high_cut, 0.0, 1.306563, rate);
        self.dc_cut.set(EqFilter::HighPass, 20.0, 0.0, 0.707, rate);
        self.gate_attack = time_coefficient(0.7, 0.1, 100.0, 0.7, rate);
        self.gate_release = time_coefficient(24.0, 10.0, 2000.0, 24.0, rate);
        self.envelope_attack = time_coefficient(1.5, 0.1, 100.0, 1.5, rate);
        self.envelope_release =
            time_coefficient(90.0 + self.sag * 240.0, 10.0, 2000.0, 150.0, rate);
    }

    fn shape(voice: GuitarVoice, sample: f32, drive: f32, bias: f32, edge: f32) -> f32 {
        let driven = (sample * drive).clamp(-10000.0, 10000.0);
        match voice {
            GuitarVoice::Distortion => {
                let first = (driven * 1.4).tanh();
                (first * 1.55).clamp(-0.94, 0.94) * (0.72 / 0.94)
            }
            GuitarVoice::Overdrive => {
                // Unequal diode knees introduce even harmonics and retain
                // more low-level dynamics than the modern distortion voice.
                let knee = if driven >= 0.0 { 1.2 } else { 0.8 };
                (driven * knee).tanh() * (0.8 / knee)
            }
            GuitarVoice::Fuzz => {
                // Subtracting the bias operating point keeps exact silence
                // silent; the DC filter removes signal-dependent asymmetry.
                let offset = bias * 2.4;
                ((driven * 4.2 + offset).tanh() - offset.tanh()) * 0.72
            }
            GuitarVoice::SuperThin => {
                let clipped = (sample * (1.0 + edge * 9.0)).tanh();
                sample * (1.0 - edge) + clipped * edge * 0.8
            }
        }
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        if !self.mix.audible() {
            return;
        }
        for frame in frames {
            let dry = frame.map(clean);
            let aligned_dry = self.dry_history[self.dry_write];
            self.dry_history[self.dry_write] = dry;
            self.dry_write = (self.dry_write + 1) % GUITAR_LATENCY_FRAMES;
            let level = dry[0].abs().max(dry[1].abs()).min(16.0);
            let coefficient = if level > self.envelope {
                self.envelope_attack
            } else {
                self.envelope_release
            };
            self.envelope = state(level + coefficient * (self.envelope - level));
            let gate = if matches!(self.voice, GuitarVoice::Distortion) {
                // A stereo-linked soft gate avoids chatter around its threshold.
                let open =
                    ((self.envelope / self.gate_threshold.max(1e-8) - 0.5) / 0.75).clamp(0.0, 1.0);
                let target = open * open * (3.0 - 2.0 * open);
                let coefficient = if target > self.gate_gain {
                    self.gate_attack
                } else {
                    self.gate_release
                };
                self.gate_gain = state(target + coefficient * (self.gate_gain - target));
                self.gate_gain
            } else {
                1.0
            };
            let sag = if matches!(self.voice, GuitarVoice::Fuzz) {
                self.envelope * self.sag
            } else {
                0.0
            };
            let drive = self.drive.next() / (1.0 + sag * 5.0);
            let output = self.output.next() * gate / (1.0 + sag * 1.5);
            let mix = self.mix.next();
            for channel in 0..2 {
                let mut wet = dry[channel].clamp(-16.0, 16.0);
                for filter in &mut self.input_cut {
                    wet = filter.process(wet, channel);
                }
                wet = self.character.process(wet, channel);
                let voice = self.voice;
                let bias = self.bias;
                let edge = self.edge;
                wet = self.oversampling[channel]
                    .process(wet, |sample| Self::shape(voice, sample, drive, bias, edge));
                wet = self.presence.process(wet, channel);
                for filter in &mut self.tone {
                    wet = filter.process(wet, channel);
                }
                wet = self.dc_cut.process(wet, channel) * output;
                // Avoid touching dry bits when a mix ramp reaches zero.
                if mix > 0.0 {
                    // Near a zero-mix bypass, fade the dry delay away while
                    // the wet path is inaudible. This keeps bypass exact and
                    // avoids switching 16 frames of dry latency in one sample.
                    let alignment = if self.mix.target == 0.0 {
                        (mix / 0.005).min(1.0)
                    } else {
                        1.0
                    };
                    let dry_mix =
                        dry[channel] * (1.0 - alignment) + aligned_dry[channel] * alignment;
                    frame[channel] = clean(dry_mix * (1.0 - mix) + wet * mix);
                }
            }
        }
    }

    fn reset(&mut self) {
        for filter in self.input_cut.iter_mut().chain(&mut self.tone) {
            filter.reset();
        }
        self.character.reset();
        self.presence.reset();
        self.dc_cut.reset();
        for oversampling in &mut self.oversampling {
            oversampling.reset();
        }
        self.dry_history.fill([0.0; 2]);
        self.dry_write = 0;
        self.drive.reset();
        self.output.reset();
        self.mix.reset();
        self.envelope = 0.0;
        self.gate_gain = 0.0;
    }

    fn tail_seconds(&self, rate: u32) -> f64 {
        if !self.mix.audible() {
            return 0.0;
        }
        let filter_tail = self
            .input_cut
            .iter()
            .chain(&self.tone)
            .chain([&self.character, &self.presence, &self.dc_cut])
            .map(|filter| filter.coefficients.tail_seconds(rate))
            .fold(0.0_f64, f64::max);
        filter_tail + (GUITAR_FIR_TAPS - 1) as f64 * 2.0 / (4.0 * rate.max(1) as f64)
    }
}

const AMP_CAB_IR_TAPS: usize = 32;

struct GuitarAmpCab {
    oversampling: [GuitarOversampler; 2],
    input_hpf: GuitarFilter,
    dc_cut: GuitarFilter,
    tone_bass: GuitarFilter,
    tone_mid: GuitarFilter,
    tone_treble: GuitarFilter,
    tone_presence: GuitarFilter,
    cab_res: GuitarFilter,
    cab_lpf: [GuitarFilter; 2],
    cab_ir: [f32; AMP_CAB_IR_TAPS],
    cab_delay: [[f32; AMP_CAB_IR_TAPS]; 2],
    cab_write: usize,
    dry_history: [[f32; 2]; GUITAR_LATENCY_FRAMES],
    dry_write: usize,
    pre_gain: SmoothedValue,
    output: SmoothedValue,
    mix: SmoothedValue,
}

impl GuitarAmpCab {
    fn new(rate: u32) -> Self {
        Self {
            oversampling: std::array::from_fn(|_| GuitarOversampler::new()),
            input_hpf: GuitarFilter::new(),
            dc_cut: GuitarFilter::new(),
            tone_bass: GuitarFilter::new(),
            tone_mid: GuitarFilter::new(),
            tone_treble: GuitarFilter::new(),
            tone_presence: GuitarFilter::new(),
            cab_res: GuitarFilter::new(),
            cab_lpf: [GuitarFilter::new(), GuitarFilter::new()],
            cab_ir: [0.0; AMP_CAB_IR_TAPS],
            cab_delay: [[0.0; AMP_CAB_IR_TAPS]; 2],
            cab_write: 0,
            dry_history: [[0.0; 2]; GUITAR_LATENCY_FRAMES],
            dry_write: 0,
            pre_gain: SmoothedValue::new(rate),
            output: SmoothedValue::new(rate),
            mix: SmoothedValue::new(rate),
        }
    }

    fn update(&mut self, settings: &EffectSettings, rate: u32) {
        let EffectSettings::GuitarAmpCab {
            cabinet,
            gain_db,
            bass_db,
            mid_db,
            treble_db,
            presence_db,
            cab_darken,
            output_db,
            mix,
        } = settings
        else {
            return;
        };
        let gain = clamp(*gain_db, 0.0, 42.0, 11.0);
        let bass = clamp(*bass_db, -12.0, 12.0, 0.5);
        let mid = clamp(*mid_db, -12.0, 12.0, 1.5);
        let treble = clamp(*treble_db, -12.0, 12.0, 1.0);
        let presence = clamp(*presence_db, -6.0, 12.0, 1.5);
        let dark = clamp(*cab_darken, 0.0, 1.0, 0.35);
        let out = clamp(*output_db, -24.0, 12.0, -2.0);
        let mx = clamp(*mix, 0.0, 1.0, 1.0);

        self.pre_gain.set(db_gain(gain));
        self.output.set(db_gain(out));
        self.mix.set(mx);

        let (hpf_hz, res_hz, res_db, refl_idx, refl_gain, refl2_idx, refl2_gain, decay) =
            match cabinet {
                CabType::Combo1x12 => (95.0, 145.0, 2.2, 5, 0.16, 11, -0.09, 0.80_f32),
                CabType::Stack4x12 => (75.0, 112.0, 3.2, 7, 0.22, 15, 0.11, 0.84_f32),
                CabType::Open2x12 => (88.0, 170.0, 1.8, 4, -0.18, 9, 0.12, 0.78_f32),
                CabType::Vintage1x15 => (60.0, 92.0, 3.0, 8, 0.20, 17, -0.10, 0.86_f32),
            };
        self.input_hpf.set(EqFilter::HighPass, hpf_hz, 0.0, 0.707, rate);
        self.dc_cut.set(EqFilter::HighPass, 20.0, 0.0, 0.707, rate);
        self.tone_bass.set(EqFilter::LowShelf, 125.0, bass, 0.707, rate);
        self.tone_mid.set(EqFilter::Bell, 700.0, mid, 0.85, rate);
        self.tone_treble.set(EqFilter::HighShelf, 2600.0, treble, 0.707, rate);
        self.tone_presence
            .set(EqFilter::HighShelf, 4600.0, presence, 0.80, rate);
        self.cab_res.set(EqFilter::Bell, res_hz, res_db, 1.35, rate);
        let lpf_hz = (5400.0 - dark * 2800.0).clamp(1800.0, 6200.0);
        self.cab_lpf[0].set(EqFilter::LowPass, lpf_hz, 0.0, 0.5411961, rate);
        self.cab_lpf[1].set(EqFilter::LowPass, lpf_hz, 0.0, 1.306563, rate);

        let mut ir = [0.0_f32; AMP_CAB_IR_TAPS];
        ir[0] = 1.0;
        ir[1] = 0.24 - dark * 0.12;
        ir[refl_idx] += refl_gain;
        ir[refl2_idx] += refl2_gain;
        let mut amp_tail = 0.14 * (1.0 - dark * 0.45);
        for (tap_i, slot) in ir.iter_mut().enumerate().skip(2) {
            let phase = if tap_i % 3 == 0 { -0.5 } else { 0.65 };
            *slot += amp_tail * phase;
            amp_tail *= decay;
        }
        let l1 = ir.iter().map(|v| v.abs()).sum::<f32>().max(1e-4);
        let scale = 1.0 / l1;
        for (dst, src) in self.cab_ir.iter_mut().zip(ir) {
            *dst = src * scale;
        }
    }

    #[inline]
    fn shape_triode(sample: f32, pre_gain: f32) -> f32 {
        let driven = (sample * pre_gain).clamp(-10000.0, 10000.0);
        // Asymmetric soft class-AB triode clipping + subtle 2nd-harmonic warmth.
        let stage1 = (driven + 0.12 * driven.abs() * driven.clamp(-2.0, 2.0) * 0.15).tanh();
        let stage2 = if stage1 >= 0.0 {
            (stage1 * 1.25).tanh()
        } else {
            (stage1 * 1.05).tanh()
        };
        stage2 * 0.78
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        if !self.mix.audible() {
            return;
        }
        for frame in frames {
            let dry = frame.map(clean);
            let aligned_dry = self.dry_history[self.dry_write];
            self.dry_history[self.dry_write] = dry;
            self.dry_write = (self.dry_write + 1) % GUITAR_LATENCY_FRAMES;

            let pre = self.pre_gain.next();
            let out = self.output.next();
            let mix = self.mix.next();
            let write_idx = self.cab_write;
            self.cab_write = (self.cab_write + 1) % AMP_CAB_IR_TAPS;

            for channel in 0..2 {
                let mut wet = self.input_hpf.process(dry[channel].clamp(-16.0, 16.0), channel);
                wet = self.oversampling[channel]
                    .process(wet, |sample| Self::shape_triode(sample, pre));
                wet = self.dc_cut.process(wet, channel);
                wet = self.tone_bass.process(wet, channel);
                wet = self.tone_mid.process(wet, channel);
                wet = self.tone_treble.process(wet, channel);
                wet = self.tone_presence.process(wet, channel);
                wet = self.cab_res.process(wet, channel);

                // Fixed-size cabinet early-reflection FIR convolution
                self.cab_delay[channel][write_idx] = wet;
                let mut conv = 0.0_f32;
                for (k, &coef) in self.cab_ir.iter().enumerate() {
                    let read_idx = (write_idx + AMP_CAB_IR_TAPS - k) % AMP_CAB_IR_TAPS;
                    conv += self.cab_delay[channel][read_idx] * coef;
                }
                wet = self.cab_lpf[0].process(conv, channel);
                wet = self.cab_lpf[1].process(wet, channel) * out;

                if mix > 0.0 {
                    let alignment = if self.mix.target == 0.0 {
                        (mix / 0.005).min(1.0)
                    } else {
                        1.0
                    };
                    let dry_mix =
                        dry[channel] * (1.0 - alignment) + aligned_dry[channel] * alignment;
                    frame[channel] = clean(dry_mix * (1.0 - mix) + wet * mix);
                }
            }
        }
    }

    fn reset(&mut self) {
        self.input_hpf.reset();
        self.dc_cut.reset();
        self.tone_bass.reset();
        self.tone_mid.reset();
        self.tone_treble.reset();
        self.tone_presence.reset();
        self.cab_res.reset();
        self.cab_lpf[0].reset();
        self.cab_lpf[1].reset();
        self.cab_delay = [[0.0; AMP_CAB_IR_TAPS]; 2];
        self.cab_write = 0;
        for os in &mut self.oversampling {
            os.reset();
        }
        self.dry_history.fill([0.0; 2]);
        self.dry_write = 0;
        self.pre_gain.reset();
        self.output.reset();
        self.mix.reset();
    }

    fn tail_seconds(&self, rate: u32) -> f64 {
        if !self.mix.audible() {
            return 0.0;
        }
        let filter_tail = [
            &self.input_hpf,
            &self.dc_cut,
            &self.tone_bass,
            &self.tone_mid,
            &self.tone_treble,
            &self.tone_presence,
            &self.cab_res,
            &self.cab_lpf[0],
            &self.cab_lpf[1],
        ]
        .iter()
        .map(|f| f.coefficients.tail_seconds(rate))
        .fold(0.0_f64, f64::max);
        let ir_tail = AMP_CAB_IR_TAPS as f64 / rate.max(1) as f64;
        filter_tail + ir_tail + (GUITAR_FIR_TAPS - 1) as f64 * 2.0 / (4.0 * rate.max(1) as f64)
    }
}

struct Saturation {
    drive: f32,
    normalization: f32,
    mix: SmoothedValue,
}
impl Saturation {
    fn new(rate: u32) -> Self {
        Self {
            drive: 1.0,
            normalization: 1.0,
            mix: SmoothedValue::new(rate),
        }
    }
    fn process(&mut self, frames: &mut [[f32; 2]]) {
        if !self.mix.audible() {
            return;
        }
        for frame in frames {
            let mix = self.mix.next();
            for sample in frame {
                let dry = clean(*sample);
                let wet = (dry * self.drive).tanh() * self.normalization;
                *sample = clean(dry * (1.0 - mix) + wet * mix);
            }
        }
    }
}

// The twelve-tap reconstruction of a frame finishes eleven frames later.
const LIMITER_TRUE_PEAK_LATENCY_FRAMES: usize = 11;

struct Limiter {
    ceiling: f32,
    release: f32,
    gain: f32,
    true_peak: bool,
    estimator: crate::mix_assistant::TruePeakEstimator,
    delay: [[f32; 2]; LIMITER_TRUE_PEAK_LATENCY_FRAMES],
    delay_pos: usize,
    tp_hold: [f32; LIMITER_TRUE_PEAK_LATENCY_FRAMES + 1],
    tp_pos: usize,
}
impl Limiter {
    fn new() -> Self {
        Self {
            ceiling: 1.0,
            release: 0.0,
            gain: 1.0,
            true_peak: false,
            estimator: crate::mix_assistant::TruePeakEstimator::default(),
            delay: [[0.0; 2]; LIMITER_TRUE_PEAK_LATENCY_FRAMES],
            delay_pos: 0,
            tp_hold: [0.0; LIMITER_TRUE_PEAK_LATENCY_FRAMES + 1],
            tp_pos: 0,
        }
    }
    fn set_true_peak(&mut self, enabled: bool) {
        if self.true_peak != enabled {
            self.true_peak = enabled;
            self.estimator.reset();
            self.delay.fill([0.0; 2]);
            self.delay_pos = 0;
            self.tp_hold.fill(0.0);
            self.tp_pos = 0;
        }
    }
    fn reset(&mut self) {
        self.gain = 1.0;
        self.estimator.reset();
        self.delay.fill([0.0; 2]);
        self.delay_pos = 0;
        self.tp_hold.fill(0.0);
        self.tp_pos = 0;
    }
    fn process(&mut self, frames: &mut [[f32; 2]]) {
        if !self.true_peak {
            for frame in frames {
                let input = frame.map(clean);
                let peak = input[0].abs().max(input[1].abs());
                let target = if peak > self.ceiling {
                    self.ceiling / peak
                } else {
                    1.0
                };
                self.gain = if target < self.gain {
                    target
                } else {
                    (1.0 + self.release * (self.gain - 1.0)).min(target)
                };
                *frame =
                    input.map(|sample| (sample * self.gain).clamp(-self.ceiling, self.ceiling));
            }
            return;
        }

        for frame in frames {
            let input = frame.map(clean);
            let fir_peak = self.estimator.limiter_step_bound(input);
            self.tp_hold[self.tp_pos] = fir_peak;
            self.tp_pos = (self.tp_pos + 1) % self.tp_hold.len();

            let delayed = self.delay[self.delay_pos];
            self.delay[self.delay_pos] = input;
            self.delay_pos = (self.delay_pos + 1) % LIMITER_TRUE_PEAK_LATENCY_FRAMES;

            let sample_peak = delayed[0].abs().max(delayed[1].abs());
            let peak = self.tp_hold.iter().copied().fold(sample_peak, f32::max);
            let target = if peak > self.ceiling {
                self.ceiling / peak
            } else {
                1.0
            };
            self.gain = if target < self.gain {
                target
            } else {
                (1.0 + self.release * (self.gain - 1.0)).min(target)
            };
            *frame =
                delayed.map(|sample| clean((sample * self.gain).clamp(-self.ceiling, self.ceiling)));
        }
    }
}

struct Gain {
    level: SmoothedValue,
}
impl Gain {
    fn new(rate: u32) -> Self {
        Self {
            level: SmoothedValue::new(rate),
        }
    }
    fn process(&mut self, frames: &mut [[f32; 2]]) {
        if self.level.current == 1.0 && self.level.target == 1.0 {
            return;
        }
        for frame in frames {
            let gain = self.level.next();
            for sample in frame {
                *sample = clean(clean(*sample) * gain);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stereo_width_preserves_unity_bits_and_mono_sum_with_smooth_updates() {
        let mut chain = EffectChain::new(48_000);
        let mut width = AudioEffect::new(crate::effects::EffectKind::StereoWidth);
        chain.update(&[width.clone()]);
        let original = [[0.23, -0.17], [0.8, 0.8], [-0.1, 0.7]];
        let mut unchanged = original;
        chain.process(&mut unchanged);
        assert_eq!(unchanged, original);
        width.settings = EffectSettings::StereoWidth { width: 0.0 };
        chain.update(&[width]);
        let mut settle = [[0.0; 2]; 8192];
        chain.process(&mut settle);
        let mut mono = original;
        chain.process(&mut mono);
        for (before, after) in original.iter().zip(mono) {
            assert!((after[0] - after[1]).abs() < 1e-6);
            assert!((before[0] + before[1] - after[0] - after[1]).abs() < 1e-6);
        }
        assert_eq!(chain.latency_frames(), 0);
        assert_eq!(chain.tail_seconds(), 0.0);
    }
    use crate::effects::EffectKind;
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::cell::Cell;

    thread_local! {
        static COUNT_ALLOCATIONS: Cell<bool> = const { Cell::new(false) };
        static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
    }

    struct TestAllocator;
    #[global_allocator]
    static ALLOCATOR: TestAllocator = TestAllocator;

    fn count_allocation() {
        COUNT_ALLOCATIONS.with(|enabled| {
            if enabled.get() {
                ALLOCATIONS.with(|count| count.set(count.get() + 1));
            }
        });
    }

    unsafe impl GlobalAlloc for TestAllocator {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            count_allocation();
            unsafe { System.alloc(layout) }
        }
        unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
            count_allocation();
            unsafe { System.alloc_zeroed(layout) }
        }
        unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
            count_allocation();
            unsafe { System.realloc(pointer, layout, size) }
        }
        unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
            unsafe { System.dealloc(pointer, layout) }
        }
    }

    struct AllocationGuard;
    impl AllocationGuard {
        fn start() -> Self {
            ALLOCATIONS.with(|count| count.set(0));
            COUNT_ALLOCATIONS.with(|enabled| enabled.set(true));
            Self
        }
        fn finish(self) -> usize {
            COUNT_ALLOCATIONS.with(|enabled| enabled.set(false));
            ALLOCATIONS.with(Cell::get)
        }
    }
    impl Drop for AllocationGuard {
        fn drop(&mut self) {
            COUNT_ALLOCATIONS.with(|enabled| enabled.set(false));
        }
    }

    fn effect(settings: EffectSettings) -> AudioEffect {
        AudioEffect {
            id: Uuid::new_v4(),
            enabled: true,
            settings,
        }
    }

    fn chain(effects: &[AudioEffect], rate: u32) -> EffectChain {
        let mut chain = EffectChain::new(rate);
        chain.update(effects);
        chain
    }

    fn eq_bands(filter: EqFilter, frequency: f32, gain: f32, q: f32) -> [EqBand; 8] {
        let mut bands = [EqBand {
            enabled: false,
            filter: EqFilter::Bell,
            frequency_hz: 1000.0,
            gain_db: 0.0,
            q: 1.0,
        }; 8];
        bands[0] = EqBand {
            enabled: true,
            filter,
            frequency_hz: frequency,
            gain_db: gain,
            q,
        };
        bands
    }

    fn guitar_settings(mix: f32) -> [EffectSettings; 4] {
        [
            EffectSettings::Distortion {
                drive_db: 24.0,
                tightness: 0.75,
                tone_hz: 6500.0,
                presence: 0.4,
                gate_db: -60.0,
                output_db: -6.0,
                mix,
            },
            EffectSettings::Overdrive {
                drive_db: 18.0,
                tone_hz: 6500.0,
                bite: 0.4,
                output_db: -6.0,
                mix,
            },
            EffectSettings::Fuzz {
                drive_db: 24.0,
                tone_hz: 6500.0,
                bias: 0.45,
                sag: 0.5,
                output_db: -6.0,
                mix,
            },
            EffectSettings::SuperThin {
                low_cut_hz: 1200.0,
                high_cut_hz: 8500.0,
                focus_hz: 3200.0,
                resonance: 2.0,
                edge: 0.25,
                output_db: -3.0,
                mix,
            },
        ]
    }

    fn harmonic_amplitude(frames: &[[f32; 2]], frequency: f64, rate: u32) -> f64 {
        let (real, imaginary) =
            frames
                .iter()
                .enumerate()
                .fold((0.0, 0.0), |sum, (index, frame)| {
                    let phase = TAU * frequency * index as f64 / rate as f64;
                    (
                        sum.0 + frame[0] as f64 * phase.cos(),
                        sum.1 + frame[0] as f64 * phase.sin(),
                    )
                });
        2.0 * real.hypot(imaginary) / frames.len() as f64
    }

    #[test]
    fn guitar_zero_mix_preserves_every_input_bit_and_has_no_tail() {
        let original = [
            [f32::from_bits(1), f32::from_bits(0x80000001)],
            [f32::from_bits(0x7fc12345), f32::NEG_INFINITY],
            [-0.0, 0.0],
            [0.1234567, -2.5],
        ];
        for settings in guitar_settings(0.0) {
            let mut chain = chain(&[effect(settings)], 48_000);
            let mut frames = original;
            chain.process(&mut frames);
            assert_eq!(
                frames.map(|frame| frame.map(f32::to_bits)),
                original.map(|frame| frame.map(f32::to_bits))
            );
            assert_eq!(chain.tail_seconds(), 0.0);
        }
    }

    #[test]
    fn guitar_parameter_updates_keep_fir_history_and_ramp_to_exact_dry_mix() {
        for settings in guitar_settings(1.0) {
            let mut effect = effect(settings);
            let mut chain = chain(std::slice::from_ref(&effect), 48_000);
            let mut prefix = [[0.2, -0.15]; 2048];
            chain.process(&mut prefix);
            fn processor(instance: &EffectInstance) -> &GuitarProcessor {
                match &instance.processor {
                    Processor::Distortion(processor)
                    | Processor::Overdrive(processor)
                    | Processor::Fuzz(processor)
                    | Processor::SuperThin(processor) => processor.as_ref(),
                    _ => unreachable!(),
                }
            }
            let before = processor(&chain.processors[0]);
            let history = before.oversampling[0].up;
            let up_write = before.oversampling[0].up_write;
            let old_drive = before.drive.current;
            let old_output = before.output.current;
            match &mut effect.settings {
                EffectSettings::Distortion {
                    drive_db,
                    output_db,
                    mix,
                    ..
                }
                | EffectSettings::Overdrive {
                    drive_db,
                    output_db,
                    mix,
                    ..
                }
                | EffectSettings::Fuzz {
                    drive_db,
                    output_db,
                    mix,
                    ..
                } => {
                    *drive_db = 0.0;
                    *output_db = 6.0;
                    *mix = 0.0;
                }
                EffectSettings::SuperThin { output_db, mix, .. } => {
                    *output_db = 6.0;
                    *mix = 0.0;
                }
                _ => unreachable!(),
            }
            chain.update(&[effect]);
            let after = processor(&chain.processors[0]);
            assert_eq!(after.oversampling[0].up, history);
            assert_eq!(after.oversampling[0].up_write, up_write);
            assert_eq!(after.drive.current, old_drive);
            assert_eq!(after.output.current, old_output);
            assert_eq!(after.mix.current, 1.0);
            let mut first = [[0.2, -0.15]];
            chain.process(&mut first);
            let after_first = processor(&chain.processors[0]);
            assert!(after_first.mix.current > 0.99 && after_first.mix.current < 1.0);
            assert!(
                after_first.output.current > old_output
                    && after_first.output.current < db_gain(6.0)
            );
            let mut settle = [[0.2, -0.15]; 12000];
            chain.process(&mut settle);
            assert_eq!(processor(&chain.processors[0]).mix.current, 0.0);
            let dry = [
                [-0.0, f32::from_bits(1)],
                [f32::from_bits(0x7fc12345), f32::NEG_INFINITY],
            ];
            let mut actual = dry;
            chain.process(&mut actual);
            assert_eq!(
                actual.map(|frame| frame.map(f32::to_bits)),
                dry.map(|frame| frame.map(f32::to_bits))
            );
            assert_eq!(chain.tail_seconds(), 0.0);
        }
    }

    #[test]
    fn guitar_voices_have_distinct_harmonics_and_no_cross_channel_bleed() {
        let source: Vec<_> = (0..48_000)
            .map(|index| {
                [
                    (TAU * 220.0 * index as f64 / 48_000.0).sin() as f32 * 0.2,
                    0.0,
                ]
            })
            .collect();
        let mut results = Vec::new();
        for settings in guitar_settings(1.0).into_iter().take(3) {
            let mut chain = chain(&[effect(settings)], 48_000);
            let mut output = source.clone();
            chain.process(&mut output);
            assert!(output.iter().all(|frame| frame[1] == 0.0));
            assert!(output.iter().all(|frame| frame[0].is_finite()));
            let steady = &output[24_000..];
            let fundamental = harmonic_amplitude(steady, 220.0, 48_000);
            let second = harmonic_amplitude(steady, 440.0, 48_000);
            let third = harmonic_amplitude(steady, 660.0, 48_000);
            assert!(fundamental > 0.03 && third > fundamental * 0.015);
            results.push((second / fundamental, output));
        }
        assert!(
            results[0].0 < 0.002,
            "distortion should be symmetric: {}",
            results[0].0
        );
        assert!(
            results[1].0 > 0.015,
            "overdrive diode even harmonics: {}",
            results[1].0
        );
        assert!(
            results[2].0 > 0.08,
            "biased fuzz even harmonics: {}",
            results[2].0
        );
        for left in 0..results.len() {
            for right in left + 1..results.len() {
                let (dot, energy_a, energy_b) = results[left].1[24_000..]
                    .iter()
                    .zip(&results[right].1[24_000..])
                    .fold((0.0_f64, 0.0_f64, 0.0_f64), |sum, (a, b)| {
                        (
                            sum.0 + (a[0] * b[0]) as f64,
                            sum.1 + (a[0] * a[0]) as f64,
                            sum.2 + (b[0] * b[0]) as f64,
                        )
                    });
                let correlation = dot / (energy_a * energy_b).sqrt();
                assert!(
                    correlation < 0.995,
                    "voices {left}/{right} are too alike: {correlation}"
                );
            }
        }
    }

    #[test]
    fn super_thin_removes_bass_and_keeps_the_guitar_midrange_audible() {
        let settings = EffectSettings::SuperThin {
            low_cut_hz: 1200.0,
            high_cut_hz: 8500.0,
            focus_hz: 3200.0,
            resonance: 2.0,
            edge: 0.0,
            output_db: 0.0,
            mix: 1.0,
        };
        let measured_gain = |frequency: f64| {
            let source: Vec<_> = (0..48_000)
                .map(|index| [(TAU * frequency * index as f64 / 48_000.0).sin() as f32 * 0.1; 2])
                .collect();
            let mut output = source.clone();
            let mut chain = chain(&[effect(settings.clone())], 48_000);
            chain.process(&mut output);
            let energy = |frames: &[[f32; 2]]| {
                frames[24_000..]
                    .iter()
                    .map(|frame| (frame[0] as f64).powi(2))
                    .sum::<f64>()
            };
            (energy(&output) / energy(&source)).sqrt()
        };
        let bass = measured_gain(80.0);
        let midrange = measured_gain(2800.0);
        assert!(bass < 0.001, "bass gain={bass}");
        assert!(midrange > 0.7, "midrange gain={midrange}");
        assert!(midrange / bass > 1000.0);
    }

    #[test]
    fn oversampled_guitar_clipping_reduces_folded_high_frequency_harmonics() {
        let mut oversampling = GuitarOversampler::new();
        let source: Vec<_> = (0..48_000)
            .map(|index| (TAU * 9000.0 * index as f64 / 48_000.0).sin() as f32 * 0.8)
            .collect();
        let shape =
            |sample| GuitarProcessor::shape(GuitarVoice::Distortion, sample, 16.0, 0.0, 0.0);
        let naive: Vec<_> = source.iter().map(|sample| [shape(*sample); 2]).collect();
        let filtered: Vec<_> = source
            .iter()
            .map(|sample| [oversampling.process(*sample, shape); 2])
            .collect();
        // The third harmonic at 27 kHz folds to 21 kHz at the host rate.
        let naive_alias = harmonic_amplitude(&naive[24_000..], 21_000.0, 48_000);
        let filtered_alias = harmonic_amplitude(&filtered[24_000..], 21_000.0, 48_000);
        assert!(naive_alias > 0.08);
        assert!(
            filtered_alias < naive_alias * 0.35,
            "naive={naive_alias}, oversampled={filtered_alias}"
        );
        assert!(harmonic_amplitude(&filtered[24_000..], 9000.0, 48_000) > 0.5);
    }

    #[test]
    fn guitar_oversampling_has_integral_latency_and_aligned_partial_mix() {
        let mut oversampling = GuitarOversampler::new();
        let mut impulse = [[0.0; 2]; 64];
        for (index, frame) in impulse.iter_mut().enumerate() {
            frame[0] = oversampling.process(if index == 0 { 1.0 } else { 0.0 }, |x| x);
        }
        let peak = impulse
            .iter()
            .enumerate()
            .max_by(|a, b| a.1[0].abs().total_cmp(&b.1[0].abs()))
            .unwrap()
            .0;
        assert_eq!(peak, GUITAR_LATENCY_FRAMES);
        for index in 0..GUITAR_LATENCY_FRAMES {
            assert!(
                (impulse[index][0] - impulse[2 * GUITAR_LATENCY_FRAMES - index][0]).abs() < 1e-6
            );
        }
        assert!((impulse.iter().map(|frame| frame[0]).sum::<f32>() - 1.0).abs() < 1e-4);

        // Isolate the linear oversampling path at several parallel dry mixes.
        // The former phase-three/current-dry mix cancelled around 1.574 kHz.
        for frequency in [80.0_f64, 1000.0, 1574.0, 3000.0, 7000.0, 12000.0] {
            for mix in [0.0025, 0.1, 0.5, 1.0] {
                let mut processor = GuitarProcessor::new(GuitarVoice::SuperThin, 48_000);
                processor.drive.set(1.0);
                processor.output.set(1.0);
                processor.mix.set(mix);
                let source: Vec<_> = (0..24_000)
                    .map(|index| {
                        [
                            (TAU * frequency * index as f64 / 48_000.0).sin() as f32 * 0.1,
                            0.0,
                        ]
                    })
                    .collect();
                let mut output = source.clone();
                processor.process(&mut output);
                let output_energy: f64 = output[12_000..]
                    .iter()
                    .map(|frame| (frame[0] as f64).powi(2))
                    .sum();
                let dry_energy: f64 = source
                    [12_000 - GUITAR_LATENCY_FRAMES..source.len() - GUITAR_LATENCY_FRAMES]
                    .iter()
                    .map(|frame| (frame[0] as f64).powi(2))
                    .sum();
                let gain = (output_energy / dry_energy).sqrt();
                assert!(
                    gain > 0.95 && gain < 1.05,
                    "frequency={frequency}, mix={mix}, gain={gain}"
                );
                assert!(output.iter().all(|frame| frame[1] == 0.0));
            }
        }
    }

    #[test]
    fn chain_latency_counts_only_enabled_audible_guitar_stages() {
        let mut effects: Vec<_> = guitar_settings(1.0).into_iter().map(effect).collect();
        let mut chain = chain(&effects, 48_000);
        assert_eq!(chain.latency_frames(), 4 * GUITAR_LATENCY_FRAMES);
        effects[0].enabled = false;
        chain.update(&effects);
        assert_eq!(chain.latency_frames(), 3 * GUITAR_LATENCY_FRAMES);
        let EffectSettings::Overdrive { mix, .. } = &mut effects[1].settings else {
            unreachable!()
        };
        *mix = 0.0;
        chain.update(&effects);
        assert_eq!(chain.latency_frames(), 3 * GUITAR_LATENCY_FRAMES);
        let mut frames = [[0.0; 2]; 12000];
        chain.process(&mut frames);
        assert_eq!(chain.latency_frames(), 2 * GUITAR_LATENCY_FRAMES);
        let mut bypassed = super::EffectChain::new(48_000);
        bypassed.update(
            &guitar_settings(0.0)
                .into_iter()
                .map(effect)
                .collect::<Vec<_>>(),
        );
        assert_eq!(bypassed.latency_frames(), 0);
    }

    #[test]
    fn guitar_processors_are_finite_at_extreme_settings_and_supported_rates() {
        let settings = [
            EffectSettings::Distortion {
                drive_db: 48.0,
                tightness: 1.0,
                tone_hz: 16000.0,
                presence: 1.0,
                gate_db: -80.0,
                output_db: 12.0,
                mix: 1.0,
            },
            EffectSettings::Overdrive {
                drive_db: 36.0,
                tone_hz: 14000.0,
                bite: 1.0,
                output_db: 12.0,
                mix: 1.0,
            },
            EffectSettings::Fuzz {
                drive_db: 48.0,
                tone_hz: 14000.0,
                bias: 1.0,
                sag: 1.0,
                output_db: 12.0,
                mix: 1.0,
            },
            EffectSettings::SuperThin {
                low_cut_hz: 6000.0,
                high_cut_hz: 1500.0,
                focus_hz: 9000.0,
                resonance: 8.0,
                edge: 1.0,
                output_db: 12.0,
                mix: 1.0,
            },
            EffectSettings::Distortion {
                drive_db: f32::NAN,
                tightness: f32::INFINITY,
                tone_hz: f32::NEG_INFINITY,
                presence: f32::NAN,
                gate_db: f32::NAN,
                output_db: f32::INFINITY,
                mix: f32::NAN,
            },
            EffectSettings::Overdrive {
                drive_db: f32::NAN,
                tone_hz: f32::NAN,
                bite: f32::NAN,
                output_db: f32::NAN,
                mix: f32::NAN,
            },
            EffectSettings::Fuzz {
                drive_db: f32::NAN,
                tone_hz: f32::NAN,
                bias: f32::NAN,
                sag: f32::NAN,
                output_db: f32::NAN,
                mix: f32::NAN,
            },
            EffectSettings::SuperThin {
                low_cut_hz: f32::NAN,
                high_cut_hz: f32::NAN,
                focus_hz: f32::NAN,
                resonance: f32::NAN,
                edge: f32::NAN,
                output_db: f32::NAN,
                mix: f32::NAN,
            },
        ];
        for rate in [0, 8000, 22050, 44100, 48000, 96000, 192000, 384000] {
            for settings in &settings {
                let mut chain = chain(&[effect(settings.clone())], rate);
                let mut frames: Vec<_> = (0..4096)
                    .map(|index| {
                        [
                            (index as f32 * 0.071).sin() * 0.8,
                            (index as f32 * 0.019).cos() * 0.4,
                        ]
                    })
                    .collect();
                frames[0] = [f32::NAN, f32::INFINITY];
                frames[250] = [f32::MAX, -f32::MAX];
                chain.process(&mut frames);
                assert!(
                    frames.iter().all(|frame| frame
                        .iter()
                        .all(|sample| sample.is_finite() && sample.abs() < 4096.0)),
                    "rate={rate}, settings={settings:?}"
                );
                assert!(chain.tail_seconds().is_finite());
            }
        }
    }

    #[test]
    fn empty_disabled_and_neutral_chains_preserve_every_input_bit() {
        let original = [
            [f32::from_bits(1), f32::from_bits(0x80000001)],
            [f32::from_bits(0x7fc12345), f32::NEG_INFINITY],
            [-0.0, 0.0],
            [0.1234567, -2.5],
        ];
        let mut disabled: Vec<_> = EffectKind::ALL.into_iter().map(AudioEffect::new).collect();
        for effect in &mut disabled {
            effect.enabled = false;
        }
        let neutral = [
            AudioEffect::new(EffectKind::Eq),
            AudioEffect::new(EffectKind::Gain),
        ];
        for effects in [&[][..], &disabled, &neutral] {
            let mut chain = chain(effects, 48_000);
            let mut frames = original;
            chain.process(&mut frames);
            assert_eq!(
                frames.map(|frame| frame.map(f32::to_bits)),
                original.map(|frame| frame.map(f32::to_bits))
            );
            assert_eq!(chain.tail_seconds(), 0.0);
        }
    }

    #[test]
    fn gain_is_audible_and_parameter_changes_ramp_without_resetting_history() {
        let mut gain = effect(EffectSettings::Gain { gain_db: 6.0 });
        let mut chain = chain(std::slice::from_ref(&gain), 48_000);
        let mut initial = [[0.2, -0.1]];
        chain.process(&mut initial);
        assert!((initial[0][0] - 0.2 * db_gain(6.0)).abs() < 1e-7);
        gain.settings = EffectSettings::Gain { gain_db: -6.0 };
        chain.update(&[gain]);
        let mut ramp = [[0.2, -0.1]; 6000];
        chain.process(&mut ramp);
        assert!(ramp[0][0] > 0.39 && ramp[0][0] < initial[0][0]);
        assert!((ramp.last().unwrap()[0] - 0.2 * db_gain(-6.0)).abs() < 2e-6);
        for frame in ramp {
            assert_eq!(frame[0], frame[1] * -2.0);
        }
    }

    #[test]
    fn delay_has_exact_time_feedback_and_no_stereo_bleed() {
        let delay = effect(EffectSettings::Delay {
            time_ms: 10.0,
            feedback: 0.5,
            mix: 1.0,
            repeats_low_pass_hz: None,
        });
        let mut chain = chain(&[delay], 48_000);
        let mut frames = vec![[0.0; 2]; 2000];
        frames[0] = [1.0, 0.0];
        chain.process(&mut frames);
        assert!(frames[..480].iter().all(|frame| *frame == [0.0; 2]));
        assert!((frames[480][0] - 1.0).abs() < 1e-4);
        assert!((frames[960][0] - 0.5).abs() < 1e-4);
        assert!((frames[1440][0] - 0.25).abs() < 1e-4);
        assert!(frames.iter().all(|frame| frame[1] == 0.0));
        assert!(chain.tail_seconds() >= 0.13 && chain.tail_seconds() < 0.16);
    }

    #[test]
    fn delay_filter_darkens_repeats_without_changing_the_direct_signal() {
        let effect = effect(EffectSettings::Delay {
            time_ms: 100.0,
            feedback: 0.55,
            mix: 0.5,
            repeats_low_pass_hz: Some(2200.0),
        });
        let chain_response = |hz: f64| {
            let mut chain = chain(std::slice::from_ref(&effect), 48_000);
            let source: Vec<_> = (0..2400)
                .map(|i| (TAU * hz * f64::from(i) / 48_000.0).cos() as f32)
                .collect();
            let mut frames = vec![[0.0; 2]; 17_000];
            for (frame, &sample) in frames.iter_mut().zip(&source) {
                frame[0] = sample;
            }
            chain.process(&mut frames);
            assert!(frames.iter().all(|frame| frame[1] == 0.0));
            assert!(source.iter().enumerate().all(|(i, &sample)| {
                (frames[i][0] - 0.5 * sample).abs() < 1e-6
            }));
            [4800, 9600, 14_400].map(|start| {
                frames[(start + 480)..(start + 1920)]
                    .iter()
                    .map(|frame| f64::from(frame[0]).powi(2))
                    .sum::<f64>()
            })
        };
        let bass = chain_response(400.0);
        let treble = chain_response(8000.0);
        assert!(bass[0] > 100.0 && treble[0] < bass[0] * 0.15);
        assert!(treble[2] / bass[2] < treble[0] / bass[0] * 0.06);
    }

    #[test]
    fn fractional_delay_interpolates_between_adjacent_frames() {
        let delay = effect(EffectSettings::Delay {
            time_ms: 3.5,
            feedback: 0.0,
            mix: 1.0,
            repeats_low_pass_hz: None,
        });
        let mut chain = chain(&[delay], 1000);
        let mut frames = [[0.0; 2]; 16];
        frames[0] = [1.0, -0.5];
        chain.process(&mut frames);
        assert!((frames[3][0] - 0.5).abs() < 1e-6);
        assert!((frames[4][0] - 0.5).abs() < 1e-6);
        assert!((frames[3][1] + 0.25).abs() < 1e-6);
        assert!((frames.iter().map(|frame| frame[0]).sum::<f32>() - 1.0).abs() < 1e-6);
    }

    #[test]
    fn chorus_produces_modulated_stereo_audio_inside_its_delay_range() {
        let chorus = effect(EffectSettings::Chorus {
            rate_hz: 2.0,
            depth_ms: 6.0,
            mix: 1.0,
        });
        let mut chain = chain(&[chorus], 48_000);
        let source: Vec<_> = (0..48_000)
            .map(|index| {
                let sample = (TAU * 440.0 * index as f64 / 48_000.0).sin() as f32 * 0.2;
                [sample; 2]
            })
            .collect();
        let mut output = source.clone();
        chain.process(&mut output);
        assert!(output[..480].iter().all(|frame| *frame == [0.0; 2]));
        let stereo_difference = output
            .iter()
            .map(|frame| (frame[0] - frame[1]).powi(2))
            .sum::<f32>();
        let dry_difference = output
            .iter()
            .zip(source)
            .map(|(wet, dry)| (wet[0] - dry[0]).powi(2))
            .sum::<f32>();
        assert!(stereo_difference > 100.0 && dry_difference > 100.0);
        assert!(output.iter().all(|frame| {
            frame
                .iter()
                .all(|sample| sample.is_finite() && sample.abs() <= 0.200001)
        }));
        assert!((chain.tail_seconds() - 0.022).abs() < 1e-6);
    }

    #[test]
    fn reverb_has_predelay_decorrelated_stereo_and_a_decaying_tail() {
        let reverb = effect(EffectSettings::Reverb {
            mix: 1.0,
            size: 0.3,
            damping: 0.2,
            predelay_ms: 20.0,
            decay_seconds: None,
        });
        let mut chain = chain(&[reverb], 48_000);
        let mut frames = vec![[0.0; 2]; 48_000 * 4];
        frames[0] = [1.0, 0.0];
        chain.process(&mut frames);
        assert!(frames[..960].iter().all(|frame| *frame == [0.0; 2]));
        let energy = |range: std::ops::Range<usize>| {
            frames[range]
                .iter()
                .flat_map(|frame| frame.iter())
                .map(|sample| (*sample as f64).powi(2))
                .sum::<f64>()
        };
        let early = energy(960..48_000);
        let late = energy(48_000 * 3..48_000 * 4);
        assert!(
            early > 1e-5 && late > 0.0 && late < early * 0.05,
            "early={early}, late={late}"
        );
        assert!(
            frames
                .iter()
                .any(|frame| (frame[0] - frame[1]).abs() > 1e-4)
        );
        assert!(
            frames
                .iter()
                .all(|frame| frame.iter().all(|sample| sample.is_finite()))
        );
        assert!(chain.tail_seconds() > 2.0 && chain.tail_seconds() < 5.0);
    }

    #[test]
    fn reverb_independent_decay_extends_the_tail_at_the_same_room_size() {
        let response = |decay_seconds| {
            let reverb = effect(EffectSettings::Reverb {
                mix: 1.0,
                size: 0.82,
                damping: 0.55,
                predelay_ms: 62.0,
                decay_seconds,
            });
            let mut chain = chain(&[reverb], 48_000);
            let mut frames = vec![[0.0; 2]; 48_000 * 9];
            frames[0] = [1.0; 2];
            for block in frames.chunks_mut(1024) {
                chain.process(block);
            }
            let first_wet = frames.iter().position(|frame| *frame != [0.0; 2]);
            let late_energy = frames[48_000 * 6..48_000 * 7]
                .iter()
                .map(|frame| f64::from(frame[0]).powi(2))
                .sum::<f64>();
            (first_wet, late_energy, chain.tail_seconds())
        };
        let (first, room_tail, room_duration) = response(None);
        let (first_long, long_tail, long_duration) = response(Some(9.0));
        assert_eq!(first, first_long);
        assert!(first.unwrap() >= 2976);
        assert!(long_tail > room_tail * 100.0, "{long_tail} vs {room_tail}");
        assert!(long_duration > 12.0 && room_duration < 7.5);
    }

    #[test]
    fn actual_eq_sine_gain_matches_the_response_graph_for_every_filter_type() {
        for (filter, cutoff, gain, frequency) in [
            (EqFilter::Bell, 1000.0, 6.0, 1000.0),
            (EqFilter::HighPass, 200.0, 0.0, 50.0),
            (EqFilter::LowPass, 4000.0, 0.0, 8000.0),
            (EqFilter::LowShelf, 200.0, 9.0, 50.0),
            (EqFilter::HighShelf, 4000.0, -6.0, 12000.0),
        ] {
            let bands = eq_bands(filter, cutoff, gain, 0.707);
            let mut chain = chain(&[effect(EffectSettings::Eq { bands })], 48_000);
            let source: Vec<_> = (0..96_000)
                .map(|index| {
                    let sine =
                        (TAU * frequency as f64 * index as f64 / 48_000.0).sin() as f32 * 0.1;
                    [sine, sine * 0.25]
                })
                .collect();
            let mut output = source.clone();
            chain.process(&mut output);
            let energy = |frames: &[[f32; 2]]| {
                frames[48_000..]
                    .iter()
                    .map(|frame| (frame[0] as f64).powi(2))
                    .sum::<f64>()
            };
            let measured_db = 10.0 * (energy(&output) / energy(&source)).log10();
            let response = eq_response_db(&bands, frequency, 48_000) as f64;
            assert!(
                (measured_db - response).abs() < 0.03,
                "{filter:?}: measured={measured_db}, response={response}"
            );
            assert!(
                output
                    .iter()
                    .zip(&source)
                    .any(|(out, input)| (out[0] - input[0]).abs() > 1e-3)
            );
            assert!(
                output
                    .iter()
                    .all(|frame| (frame[1] * 4.0 - frame[0]).abs() < 1e-6)
            );
        }
    }

    #[test]
    fn eq_boost_followed_by_identical_cut_cancels_and_default_eq_is_neutral() {
        let mut bands = eq_bands(EqFilter::Bell, 1250.0, 12.0, 2.5);
        bands[1] = EqBand {
            gain_db: -12.0,
            ..bands[0]
        };
        for frequency in [40.0, 200.0, 1250.0, 6000.0, 18000.0] {
            assert!(eq_response_db(&bands, frequency, 48_000).abs() < 1e-5);
        }
        let mut chain = chain(&[effect(EffectSettings::Eq { bands })], 48_000);
        let source: Vec<_> = (0..8192)
            .map(|index| {
                [
                    (index as f32 * 0.17).sin() * 0.2,
                    (index as f32 * 0.73).cos() * 0.1,
                ]
            })
            .collect();
        let mut output = source.clone();
        chain.process(&mut output);
        assert!(output.iter().zip(source).all(
            |(out, input)| (out[0] - input[0]).abs() < 1e-6 && (out[1] - input[1]).abs() < 1e-6
        ));
    }

    #[test]
    fn compressor_reduces_above_threshold_and_keeps_stereo_image_linked() {
        let compressor = effect(EffectSettings::Compressor {
            threshold_db: -18.0,
            ratio: 4.0,
            attack_ms: 0.1,
            release_ms: 100.0,
            knee_db: 6.0,
            makeup_db: 0.0,
        });
        let mut chain = chain(&[compressor], 48_000);
        let mut loud = [[1.0, 0.5]; 4096];
        chain.process(&mut loud);
        let expected = db_gain(-18.0 + 18.0 / 4.0);
        assert!((loud.last().unwrap()[0] - expected).abs() < 1e-4);
        assert!(loud[0][0] > loud.last().unwrap()[0]);
        for frame in loud {
            assert_eq!(frame[0], frame[1] * 2.0);
        }
        let mut quiet = vec![[0.01, 0.005]; 48_000];
        chain.process(&mut quiet);
        assert!(quiet[0][0] < 0.004 && quiet.last().unwrap()[0] > 0.0099);
    }

    #[test]
    fn limiter_bounds_each_sample_immediately_and_releases_linked_gain() {
        let limiter = effect(EffectSettings::Limiter {
            ceiling_db: -6.0,
            release_ms: 100.0,
            true_peak: false,
        });
        let mut chain = chain(&[limiter], 48_000);
        assert_eq!(chain.latency_frames(), 0);
        let ceiling = db_gain(-6.0);
        let mut loud = [[4.0, 2.0], [-20.0, 10.0], [f32::MAX, f32::MAX * 0.5]];
        chain.process(&mut loud);
        for frame in loud {
            assert!(
                frame
                    .iter()
                    .all(|sample| sample.is_finite() && sample.abs() <= ceiling)
            );
            assert!((frame[0].abs() - frame[1].abs() * 2.0).abs() < 1e-5);
        }
        let mut quiet = vec![[0.1, -0.05]; 48_000];
        chain.process(&mut quiet);
        assert!(quiet[0][0] < 0.001 && quiet.last().unwrap()[0] > 0.099);
    }

    #[test]
    fn limiter_true_peak_4x_catches_intersample_peaks_with_bounded_latency() {
        let tp_limiter = effect(EffectSettings::Limiter {
            ceiling_db: -3.0,
            release_ms: 120.0,
            true_peak: true,
        });
        let mut tp_chain = chain(&[tp_limiter], 48_000);
        assert_eq!(tp_chain.latency_frames(), LIMITER_TRUE_PEAK_LATENCY_FRAMES);

        // Fs/4 sine wave at +PI/4 phase has sample magnitude 0.636 (< -3.9 dBFS)
        // yet intersample true peak reaches ~0.90 (-0.91 dBTP), well above -3 dBTP.
        let input: Vec<[f32; 2]> = (0..4096)
            .map(|i| {
                let s = (std::f32::consts::FRAC_PI_2 * i as f32 + std::f32::consts::FRAC_PI_4).sin()
                    * 0.9;
                [s, -s]
            })
            .collect();

        let mut tp_out = input.clone();
        tp_chain.process(&mut tp_out);
        let mut estimator = crate::mix_assistant::TruePeakEstimator::default();
        for &frame in &tp_out {
            estimator.push(frame);
        }
        let tp_db = estimator.finish().unwrap();
        assert!(
            tp_db <= -2.95,
            "4x true-peak limiter should hold steady intersample output under -3 dBTP, got {tp_db}"
        );
    }

    #[test]
    fn true_peak_limiter_holds_ceiling_across_burst_edges_and_block_boundaries() {
        for phase in [0.0, 0.5, 1.0, 2.0, 3.0] {
            let mut limiter = chain(&[effect(EffectSettings::Limiter {
                ceiling_db: -3.0, release_ms: 120.0, true_peak: true,
            })], 48_000);
            let mut burst: Vec<_> = (0..180).map(|i| {
                let s = if i < 121 { (std::f32::consts::TAU * i as f32 / 3.0 + phase).sin() * 1.25 } else { 0.0 };
                [s, -s]
            }).collect();
            let mut estimator = crate::mix_assistant::TruePeakEstimator::default();
            for chunk in burst.chunks_mut(13) {
                limiter.process(chunk);
                for &frame in chunk.iter() { estimator.push(frame); }
            }
            let db = estimator.finish().unwrap();
            assert!((-6.0..=-2.9999).contains(&db), "phase {phase}, measured {db} dBTP");
        }
    }

    #[test]
    fn saturation_changes_timbre_and_chain_order_changes_the_result() {
        let saturation = effect(EffectSettings::Saturation {
            drive_db: 24.0,
            mix: 1.0,
        });
        let mut saturator = chain(&[saturation], 48_000);
        let mut frame = [[0.25, -0.25]];
        saturator.process(&mut frame);
        assert!(frame[0][0] > 0.99 && frame[0][0] <= 1.0);
        assert_eq!(frame[0][0], -frame[0][1]);
        let gain = effect(EffectSettings::Gain { gain_db: 12.0 });
        let limiter = effect(EffectSettings::Limiter {
            ceiling_db: -6.0,
            release_ms: 80.0,
            true_peak: false,
        });
        let mut before = chain(&[gain.clone(), limiter.clone()], 48_000);
        let mut after = chain(&[limiter, gain], 48_000);
        let mut limited = [[0.4, 0.2]];
        let mut amplified = limited;
        before.process(&mut limited);
        after.process(&mut amplified);
        assert!(limited[0][0] <= db_gain(-6.0) && amplified[0][0] > 1.5);
    }

    #[test]
    fn update_reorder_and_parameter_edits_preserve_delay_buffer_and_tail() {
        let mut delay = effect(EffectSettings::Delay {
            time_ms: 10.0,
            feedback: 0.5,
            mix: 1.0,
            repeats_low_pass_hz: None,
        });
        let gain = AudioEffect::new(EffectKind::Gain);
        let mut chain = chain(&[delay.clone(), gain.clone()], 48_000);
        let mut reference = super::EffectChain::new(48_000);
        reference.update(&[gain.clone(), delay.clone()]);
        let mut prefix = [[0.0; 2]; 128];
        prefix[0] = [0.75, -0.25];
        let mut prefix_reference = prefix;
        chain.process(&mut prefix);
        reference.process(&mut prefix_reference);
        let delay_pointer = match &chain.processors[0].processor {
            Processor::Delay(delay) => delay.line.samples.as_ptr(),
            _ => unreachable!(),
        };
        chain.update(&[gain.clone(), delay.clone()]);
        let mut actual = [[0.0; 2]; 900];
        let mut expected = actual;
        chain.process(&mut actual);
        reference.process(&mut expected);
        assert_eq!(actual, expected);
        assert!(actual.iter().any(|frame| frame[0] > 0.5));
        delay.settings = EffectSettings::Delay {
            time_ms: 10.0,
            feedback: 0.7,
            mix: 0.5,
            repeats_low_pass_hz: None,
        };
        chain.update(&[gain, delay]);
        let Processor::Delay(processor) = &chain.processors[1].processor else {
            unreachable!()
        };
        assert_eq!(processor.line.samples.as_ptr(), delay_pointer);
        let mut tail = [[0.0; 2]; 1000];
        chain.process(&mut tail);
        assert!(tail.iter().any(|frame| frame[0].abs() > 0.01));
    }

    #[test]
    fn reset_discards_tails_and_restores_modulation_and_dynamics_state() {
        let effects: Vec<_> = EffectKind::ALL.into_iter().map(AudioEffect::new).collect();
        let mut chain = chain(&effects, 48_000);
        let mut input = vec![[0.2, -0.1]; 8192];
        chain.process(&mut input);
        chain.reset();
        let mut silence = vec![[0.0; 2]; 24_000];
        chain.process(&mut silence);
        assert!(silence.iter().all(|frame| *frame == [0.0; 2]));
        let mut fresh = super::EffectChain::new(48_000);
        fresh.update(&effects);
        chain.reset();
        let mut expected = vec![[0.05, -0.075]; 4096];
        let mut actual = expected.clone();
        fresh.process(&mut expected);
        chain.process(&mut actual);
        assert_eq!(actual, expected);
    }

    #[test]
    fn every_processor_is_independent_of_callback_chunk_size() {
        let effects = vec![
            effect(EffectSettings::Eq {
                bands: eq_bands(EqFilter::Bell, 700.0, 5.0, 1.2),
            }),
            effect(EffectSettings::Reverb {
                mix: 0.2,
                size: 0.2,
                damping: 0.4,
                predelay_ms: 3.0,
                decay_seconds: None,
            }),
            effect(EffectSettings::Delay {
                time_ms: 8.5,
                feedback: 0.7,
                mix: 0.2,
                repeats_low_pass_hz: None,
            }),
            effect(EffectSettings::Chorus {
                rate_hz: 2.0,
                depth_ms: 4.0,
                mix: 0.3,
            }),
            AudioEffect::new(EffectKind::Compressor),
            AudioEffect::new(EffectKind::Saturation),
            AudioEffect::new(EffectKind::Distortion),
            AudioEffect::new(EffectKind::Overdrive),
            AudioEffect::new(EffectKind::Fuzz),
            AudioEffect::new(EffectKind::SuperThin),
            AudioEffect::new(EffectKind::Limiter),
            effect(EffectSettings::Gain { gain_db: -3.0 }),
        ];
        let mut whole = chain(&effects, 48_000);
        let mut chunked = chain(&effects, 48_000);
        let mut expected: Vec<_> = (0..8192)
            .map(|index| {
                [
                    (index as f32 * 0.037).sin() * 0.7,
                    (index as f32 * 0.19).cos() * 0.3,
                ]
            })
            .collect();
        let mut actual = expected.clone();
        whole.process(&mut expected);
        let sizes = [1, 7, 128, 255, 480, 19, 1024];
        let mut offset = 0;
        let mut packet = 0;
        while offset < actual.len() {
            let end = (offset + sizes[packet % sizes.len()]).min(actual.len());
            chunked.process(&mut actual[offset..end]);
            offset = end;
            packet += 1;
        }
        assert_eq!(actual, expected);
        assert!(
            actual
                .iter()
                .all(|frame| frame.iter().all(|value| value.is_finite()))
        );
    }

    #[test]
    fn prepared_process_and_identical_updates_allocate_nothing() {
        let effects: Vec<_> = EffectKind::ALL.into_iter().map(AudioEffect::new).collect();
        let mut chain = chain(&effects, 48_000);
        let mut block = [[0.01, -0.02]; 480];
        chain.process(&mut block);
        let guard = AllocationGuard::start();
        for _ in 0..40 {
            chain.process(&mut block);
            chain.update(&effects);
        }
        let allocations = guard.finish();
        assert_eq!(allocations, 0);
    }

    #[test]
    fn invalid_parameters_and_nonfinite_audio_do_not_poison_active_processors() {
        let effects = [
            effect(EffectSettings::Eq {
                bands: eq_bands(EqFilter::HighPass, f32::NAN, f32::INFINITY, -2.0),
            }),
            effect(EffectSettings::Reverb {
                mix: f32::NAN,
                size: f32::INFINITY,
                damping: -99.0,
                predelay_ms: f32::NEG_INFINITY,
                decay_seconds: Some(f32::NAN),
            }),
            effect(EffectSettings::Delay {
                time_ms: f32::NAN,
                feedback: 2.0,
                mix: f32::INFINITY,
                repeats_low_pass_hz: Some(f32::NEG_INFINITY),
            }),
            effect(EffectSettings::Chorus {
                rate_hz: -10.0,
                depth_ms: f32::NAN,
                mix: f32::NAN,
            }),
            effect(EffectSettings::Compressor {
                threshold_db: f32::NAN,
                ratio: 0.0,
                attack_ms: f32::NAN,
                release_ms: -1.0,
                knee_db: 50.0,
                makeup_db: f32::NAN,
            }),
            effect(EffectSettings::Saturation {
                drive_db: f32::NAN,
                mix: 2.0,
            }),
            effect(EffectSettings::Limiter {
                ceiling_db: f32::NAN,
                release_ms: 0.0,
                true_peak: false,
            }),
            effect(EffectSettings::Gain {
                gain_db: f32::INFINITY,
            }),
        ];
        for rate in [0, 48_000] {
            let mut chain = chain(&effects, rate);
            let mut frames = [[0.1, -0.2]; 4096];
            frames[0] = [f32::NAN, f32::INFINITY];
            frames[500] = [f32::NEG_INFINITY, f32::NAN];
            chain.process(&mut frames);
            assert!(
                frames
                    .iter()
                    .all(|frame| frame.iter().all(|sample| sample.is_finite()))
            );
            assert!(chain.tail_seconds().is_finite());
            assert!(
                eq_response_db(
                    &eq_bands(EqFilter::Bell, f32::NAN, f32::INFINITY, f32::NAN),
                    f32::NAN,
                    rate
                )
                .is_finite()
            );
        }
    }

    #[test]
    fn serial_tail_estimate_includes_all_active_time_effects() {
        let mut effects = [
            effect(EffectSettings::Delay {
                time_ms: 10.0,
                feedback: 0.0,
                mix: 1.0,
                repeats_low_pass_hz: None,
            }),
            effect(EffectSettings::Delay {
                time_ms: 20.0,
                feedback: 0.0,
                mix: 1.0,
                repeats_low_pass_hz: None,
            }),
        ];
        let mut chain = chain(&effects, 48_000);
        assert!((chain.tail_seconds() - 0.03).abs() < 1e-6);
        effects[0].enabled = false;
        chain.update(&effects);
        assert!((chain.tail_seconds() - 0.02).abs() < 1e-6);
    }

    #[test]
    fn guitar_amp_cab_shapes_tone_stack_distinguishes_cabinets_and_is_zero_mix_exact() {
        let mut dry_effect = effect(EffectSettings::GuitarAmpCab {
            cabinet: CabType::Combo1x12,
            gain_db: 18.0,
            bass_db: 0.0,
            mid_db: 0.0,
            treble_db: 0.0,
            presence_db: 0.0,
            cab_darken: 0.35,
            output_db: -2.0,
            mix: 0.0,
        });
        let mut chain_dry = chain(&[dry_effect.clone()], 48_000);
        let input: Vec<[f32; 2]> = (0..1024)
            .map(|i| {
                let s = (TAU as f32 * 220.0 * i as f32 / 48_000.0).sin() * 0.25
                    + (TAU as f32 * 1800.0 * i as f32 / 48_000.0).sin() * 0.1;
                [s, s]
            })
            .collect();
        let mut out_dry = input.clone();
        chain_dry.process(&mut out_dry);
        assert_eq!(out_dry, input);
        assert_eq!(chain_dry.latency_frames(), 0);

        // Cabinet 1x12 vs 4x12 produce finite, distinct filtered responses with latency reported.
        if let EffectSettings::GuitarAmpCab { mix, .. } = &mut dry_effect.settings {
            *mix = 1.0;
        }
        let mut stack_effect = dry_effect.clone();
        if let EffectSettings::GuitarAmpCab { cabinet, .. } = &mut stack_effect.settings {
            *cabinet = CabType::Stack4x12;
        }
        let mut chain_combo = chain(&[dry_effect], 48_000);
        let mut chain_stack = chain(&[stack_effect], 48_000);
        assert_eq!(chain_combo.latency_frames(), GUITAR_LATENCY_FRAMES);
        let mut out_combo = input.clone();
        let mut out_stack = input.clone();
        chain_combo.process(&mut out_combo);
        chain_stack.process(&mut out_stack);
        assert!(out_combo.iter().flatten().all(|s| s.is_finite()));
        assert!(out_stack.iter().flatten().all(|s| s.is_finite()));
        let diff: f32 = out_combo
            .iter()
            .zip(&out_stack)
            .map(|(a, b)| (a[0] - b[0]).abs())
            .sum();
        assert!(diff > 1.0, "1x12 and 4x12 cabinets must differ measurably");

        // Zero allocations in steady-state processing
        chain_combo.reset();
        let guard = AllocationGuard::start();
        chain_combo.process(&mut out_combo);
        assert_eq!(guard.finish(), 0);
    }
}
