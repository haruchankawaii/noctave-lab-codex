use std::{io, sync::Arc};

use crate::{
    bank::{Bank, LOOP_FADE, RATE, Sample},
    effects::{Amp, AmpSettings},
    patch::{BEND_CENTER, OPEN, OPEN_TUNINGS, P, Patch},
};

const STRINGS: usize = OPEN.len();
const FRETS: i16 = 24;
const RELEASE_SAMPLE: usize = 6;

#[derive(Clone, Copy)]
struct Key {
    pitch: i16,
    channel: i16,
    id: i32,
    cents: f32,
}

impl Key {
    fn matches(self, pitch: i16, channel: i16, id: i32) -> bool {
        self.channel == channel
            && if id >= 0 {
                self.id == id
            } else {
                self.pitch == pitch
            }
    }
}

#[derive(Clone, Copy)]
struct Tap {
    sample: Sample,
    phase: f64,
    loop_level: f32,
}

impl Tap {
    fn new(sample: Sample) -> Self {
        Self {
            sample,
            phase: 0.0,
            loop_level: 1.0,
        }
    }

    fn next(&mut self, bank: &Bank, step: f64, repeat: bool) -> Option<f32> {
        let mut output = bank.read(self.sample, self.phase)?;
        let level = self.loop_level;
        let end = self.sample.loop_end as f64;
        if repeat && end > 0.0 {
            let span = end - self.sample.loop_start as f64;
            let fade = end - LOOP_FADE as f64;
            if self.phase > fade {
                let mix = ((self.phase - fade) / LOOP_FADE as f64) as f32;
                let start = bank.read(self.sample, self.phase - span).unwrap_or(0.0);
                output += (start * self.sample.loop_gain - output) * mix;
            }
            self.phase += step;
            if self.phase >= end {
                self.phase -= span;
                self.loop_level *= self.sample.loop_gain;
            }
        } else {
            self.phase += step;
        }
        Some(output * level)
    }
}

#[derive(Clone, Copy)]
struct Settings {
    amp: AmpSettings,
    output: f32,
    articulation: usize,
    open: [i16; STRINGS],
    slide: bool,
    attack: f32,
    decay: f32,
    sustain: f32,
    release: f32,
    hold: u32,
    pedal: bool,
    impact: f32,
}

impl Settings {
    fn new(patch: Patch, rate: f32) -> Self {
        let (attack, decay, release) = (
            patch.plain(P::Attack),
            patch.plain(P::Decay),
            patch.plain(P::Release),
        );
        Self {
            amp: AmpSettings::new(
                patch.plain(P::Amp) as u8,
                patch.unit(P::Drive),
                patch.unit(P::Blend),
                patch.plain(P::Tone) * 0.01,
                patch.plain(P::Body),
                rate,
            ),
            output: 10.0_f32.powf(patch.plain(P::Output) / 20.0),
            articulation: patch.plain(P::Articulation) as usize,
            open: OPEN_TUNINGS[patch.plain(P::Tuning) as usize],
            slide: patch.plain(P::Legato) == 1.0,
            attack: 1.0 / (rate * attack * 0.001).max(1.0),
            decay: 1.0 - fall(rate, decay, 0.05),
            sustain: patch.unit(P::Sustain),
            release: fall(rate, release, 0.001),
            hold: (patch.plain(P::Hold) * rate * 0.001).round() as u32,
            pedal: patch.unit(P::Pedal) >= 0.5,
            impact: patch.unit(P::Impact),
        }
    }
}

#[derive(Clone, Copy)]
struct Voice {
    key: Key,
    anchor: Option<Key>,
    style: usize,
    tap: Tap,
    position: i16,
    velocity: u8,
    gain: f32,
    step: f64,
    target_step: f64,
    level: f32,
    attack: f32,
    age: u32,
    hold: u32,
    held: bool,
    released: bool,
    damping: f32,
    impact: f32,
    impact_phase: f32,
}

impl Voice {
    fn slide(&mut self, key: Key, position: i16, rate: f32) {
        self.key = key;
        self.position = position;
        self.target_step = step(self.tap.sample, key, rate);
    }

    fn render(
        &mut self,
        bank: &Bank,
        speed: f64,
        settings: &Settings,
        timing: Timing,
    ) -> Option<f32> {
        if !self.held && !self.released {
            if self.hold == 0 && !settings.pedal {
                self.released = true;
            } else {
                self.hold = self.hold.saturating_sub(1);
            }
        }
        if self.released {
            self.level *= self.damping.min(settings.release);
            if self.level < 0.000_01 {
                return None;
            }
        } else if self.attack < 1.0 {
            self.attack = (self.attack + settings.attack).min(1.0);
            self.level = self.attack * self.attack * (3.0 - 2.0 * self.attack);
        } else {
            self.level += (settings.sustain - self.level) * settings.decay;
        }
        self.step += timing.glide * (self.target_step - self.step);
        let raw = self.tap.next(bank, self.step * speed, self.style < 4)?;
        self.age = self.age.saturating_add(1);
        let mut output = raw * self.level;
        if self.impact > 0.000_01 {
            let elapsed = self.age as f32 * timing.seconds;
            let drop = 1.0 + 0.37 * (-elapsed * 32.0).exp();
            let frequency = hz(self.key.pitch, self.key.cents);
            self.impact_phase =
                (self.impact_phase + frequency * (speed as f32) * drop * timing.seconds).fract();
            let angle = std::f32::consts::TAU * self.impact_phase;
            let hit = (angle.sin() + (angle * 2.0).sin() * (-elapsed * 21.0).exp() * 0.35)
                * (elapsed * 190.0).min(1.0);
            output += hit * self.impact * self.level;
            self.impact *= timing.hit_decay;
        }
        Some(output * self.gain)
    }
}

#[derive(Clone, Copy)]
struct Timing {
    seconds: f32,
    glide: f64,
    hit_decay: f32,
}

#[derive(Clone, Copy)]
struct ReleaseSound {
    tap: Tap,
    step: f64,
    gain: f32,
}

pub struct Bass {
    pub patch: Patch,
    bank: Arc<Bank>,
    rate: f32,
    settings: Settings,
    amp: Amp,
    voices: [Option<Voice>; STRINGS],
    tails: [Option<Voice>; STRINGS * 2],
    noises: [Option<ReleaseSound>; STRINGS],
    sequences: [usize; 6],
    switched: Option<usize>,
    timing: Timing,
    bend: f32,
    wheel: f32,
    lfo: f32,
    smoother: f32,
}

impl Bass {
    pub fn new(bank: Arc<Bank>, rate: f32) -> Self {
        let patch = Patch::from_program(0);
        Self {
            patch,
            bank,
            rate,
            settings: Settings::new(patch, rate),
            amp: Amp::new(rate),
            voices: [None; STRINGS],
            tails: [None; STRINGS * 2],
            noises: [None; STRINGS],
            sequences: [0; 6],
            switched: None,
            timing: Timing {
                seconds: rate.recip(),
                glide: f64::from(1.0 - fall(rate, 67.0, 0.03)),
                hit_decay: fall(rate, 540.0, 0.012),
            },
            bend: 0.0,
            wheel: 0.0,
            lfo: 0.0,
            smoother: 1.0 - fall(rate, 18.0, 0.03),
        }
    }

    pub fn prepare(&mut self, rate: f32) -> io::Result<()> {
        let patch = self.patch;
        *self = Self::new(Arc::clone(&self.bank), rate);
        self.load_patch(patch);
        Ok(())
    }

    pub fn reset(&mut self) {
        self.voices.fill(None);
        self.tails.fill(None);
        self.noises.fill(None);
        self.sequences.fill(0);
        self.switched = None;
        self.bend = 0.0;
        self.wheel = 0.0;
        self.lfo = 0.0;
        self.amp = Amp::new(self.rate);
    }

    pub fn load_patch(&mut self, patch: Patch) {
        self.patch = patch;
        self.settings = Settings::new(patch, self.rate);
        self.switched = None;
    }

    pub fn parameter(&mut self, id: usize, value: f32) {
        if self.patch.apply(id, value) {
            if id != P::Bend as usize && id != P::Wheel as usize {
                self.settings = Settings::new(self.patch, self.rate);
            }
            if id == P::Program as usize || id == P::Articulation as usize {
                self.switched = None;
            }
        }
    }

    fn place(&self, pitch: i16) -> Option<(usize, i16)> {
        let active = self.voices.iter().flatten().find(|voice| voice.held);
        let hand = active.map_or(3, |voice| voice.position.max(1));
        self.settings
            .open
            .iter()
            .enumerate()
            .filter_map(|(string, &open)| {
                let fret = pitch - open;
                if !(0..=FRETS).contains(&fret) {
                    return None;
                }
                let occupied = self.voices[string].is_some_and(|v| v.held && v.key.pitch != pitch);
                let reach = if fret == 0 { 0 } else { (fret - hand).abs() };
                Some((i16::from(occupied) * 64 + fret * 2 + reach, string, fret))
            })
            .min()
            .map(|(_, string, fret)| (string, fret))
    }

    fn legato_string(&self, key: Key, style: usize) -> Option<usize> {
        if !self.settings.slide || style > 1 {
            return None;
        }
        let mut held = self
            .voices
            .iter()
            .enumerate()
            .filter_map(|(string, voice)| {
                voice
                    .filter(|voice| voice.held)
                    .map(|voice| (string, voice))
            });
        let (string, previous) = held.next()?;
        let destination = key.pitch - self.settings.open[string];
        (held.next().is_none()
            && previous.style == style
            && previous.key.channel == key.channel
            && previous.age > (0.018 * self.rate) as u32
            && (1..=5).contains(&key.pitch.abs_diff(previous.key.pitch))
            && (0..=FRETS).contains(&destination))
        .then_some(string)
    }

    pub fn note_on(&mut self, pitch: i16, channel: i16, id: i32, velocity: f32, cents: f32) {
        if !velocity.is_finite() || !(0..=127).contains(&pitch) {
            return;
        }
        if velocity <= 0.0 {
            self.note_off(pitch, channel, id);
            return;
        }
        // MIDI 5–10 leave every bass pitch from E0 onwards available.
        if (5..=10).contains(&pitch) {
            self.switched = Some((pitch - 5) as usize);
            return;
        }
        let strength = velocity.min(1.0);
        let velocity = (strength * 127.0).round().max(1.0) as u8;
        let key = Key {
            pitch,
            channel,
            id,
            cents: if cents.is_finite() {
                cents.clamp(-100.0, 100.0)
            } else {
                0.0
            },
        };
        let style = match self.switched.unwrap_or(self.settings.articulation) {
            6 if pitch >= 39 && velocity >= 91 => 3,
            6 => 2,
            style => style,
        };
        if let Some(string) = self.legato_string(key, style) {
            let voice = self.voices[string].as_mut().unwrap();
            voice.anchor = voice.anchor.or(Some(voice.key));
            voice.slide(key, pitch - self.settings.open[string], self.rate);
            return;
        }
        let Some((string, position)) = self.place(pitch) else {
            return;
        };
        if let Some(mut ringing) = self.voices[string].take() {
            ringing.held = false;
            ringing.released = true;
            ringing.damping = fall(self.rate, 36.0, 0.001);
            let slot = self
                .tails
                .iter()
                .position(Option::is_none)
                .unwrap_or(string);
            self.tails[slot] = Some(ringing);
        }
        // When droptuned, use a recording near the fret's native pitch. This
        // keeps the open low string's attack on very low notes.
        let reference = (OPEN[string] + position).clamp(0, 127) as u8;
        let sequence = self.sequences[style];
        self.sequences[style] = sequence.wrapping_add(1);
        let sample = self.bank.select(style, reference, velocity, sequence);
        let step = step(sample, key, self.rate);
        let low_weight = ((55.0 - hz(pitch, 0.0)) / 30.0).clamp(0.0, 1.0);
        self.voices[string] = Some(Voice {
            key,
            anchor: None,
            style,
            tap: Tap::new(sample),
            position,
            velocity,
            gain: strength.powf(1.31),
            step,
            target_step: step,
            level: 0.0,
            attack: 0.0,
            age: 0,
            hold: 0,
            held: true,
            released: false,
            damping: 1.0,
            impact: self.settings.impact * low_weight * 0.26,
            impact_phase: 0.0,
        });
    }

    pub fn note_off(&mut self, pitch: i16, channel: i16, id: i32) {
        for voice in self.voices.iter_mut().flatten() {
            if voice
                .anchor
                .is_some_and(|key| key.matches(pitch, channel, id))
            {
                voice.anchor = None;
            }
        }
        let Some(string) = self
            .voices
            .iter()
            .position(|voice| voice.is_some_and(|v| v.held && v.key.matches(pitch, channel, id)))
        else {
            return;
        };
        let voice = self.voices[string].as_mut().unwrap();
        if let Some(key) = voice.anchor.take().filter(|_| self.settings.slide) {
            let position = key.pitch - self.settings.open[string];
            if (0..=FRETS).contains(&position) {
                voice.slide(key, position, self.rate);
                return;
            }
        }
        voice.held = false;
        if voice.style < 4 {
            voice.hold = self.settings.hold;
        }
        if voice.style >= 4 || voice.hold == 0 && !self.settings.pedal {
            voice.released = true;
            if voice.style == 0 && voice.age > (0.040 * self.rate) as u32 {
                let sample = self.bank.select(
                    RELEASE_SAMPLE,
                    voice.tap.sample.root,
                    voice.velocity,
                    self.sequences[0],
                );
                self.noises[string] = Some(ReleaseSound {
                    tap: Tap::new(sample),
                    step: step(sample, voice.key, self.rate),
                    gain: voice.gain * 0.096,
                });
            }
        }
    }

    pub fn sample(&mut self) -> [f32; 2] {
        let bend = self.patch.unit(P::Bend) - BEND_CENTER;
        let span = if bend >= 0.0 {
            1.0 - BEND_CENTER
        } else {
            BEND_CENTER
        };
        let target = bend / span * self.patch.plain(P::BendRange);
        self.bend += (target - self.bend) * self.smoother;
        self.wheel += (self.patch.unit(P::Wheel) - self.wheel) * self.smoother;
        self.lfo = (self.lfo + 4.25 * self.timing.seconds).fract();
        let vibrato = (self.lfo * std::f32::consts::TAU).sin() * self.wheel * 0.44;
        let speed = (f64::from(self.bend + vibrato) / 12.0).exp2();
        let mut signal = 0.0;
        for slot in self.voices.iter_mut().chain(&mut self.tails) {
            if let Some(voice) = slot {
                if let Some(output) = voice.render(&self.bank, speed, &self.settings, self.timing) {
                    signal += output;
                } else {
                    *slot = None;
                }
            }
        }
        for slot in &mut self.noises {
            if let Some(noise) = slot {
                if let Some(sample) = noise.tap.next(&self.bank, noise.step, false) {
                    signal += sample * noise.gain;
                } else {
                    *slot = None;
                }
            }
        }
        let output = self.amp.process(signal, self.settings.amp) * self.settings.output;
        let magnitude = output.abs();
        let excess = (magnitude - 0.81).max(0.0);
        let output = (magnitude.min(0.81) + excess / (1.0 + excess / 0.17)).copysign(output);
        // Keep all bass presets mono-compatible in the low end and leave
        // stereo effects to the DAW or the host's effects chain.
        [output; 2]
    }
}

fn fall(rate: f32, milliseconds: f32, end_gain: f32) -> f32 {
    (end_gain.ln() / (rate * milliseconds * 0.001).max(1.0)).exp()
}

fn hz(pitch: i16, cents: f32) -> f32 {
    440.0 * ((f32::from(pitch - 69) + cents * 0.01) / 12.0).exp2()
}

fn step(sample: Sample, key: Key, rate: f32) -> f64 {
    let shift = f64::from(key.pitch - i16::from(sample.root)) + f64::from(key.cents) * 0.01;
    f64::from(RATE / rate) * (shift / 12.0).exp2() * sample.tune
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::patch::{PARAMS, PRESETS};
    use std::{collections::HashSet, path::PathBuf};

    fn bass(rate: f32) -> Bass {
        let path = std::env::var_os("NOCTAVE_BASS_TEST_BANK").map_or_else(
            || {
                PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("../../target/bass-bank/Electric Bass.pcm")
            },
            PathBuf::from,
        );
        Bass::new(
            Bank::shared(&path).expect("prepare the documented electric bass bank"),
            rate,
        )
    }

    fn set(bass: &mut Bass, parameter: P, plain: f32) {
        bass.parameter(
            parameter as usize,
            PARAMS[parameter as usize].normalized(plain),
        );
    }

    fn measure(bass: &mut Bass, count: usize) -> f32 {
        let energy = (0..count)
            .map(|_| {
                let [left, right] = bass.sample();
                assert!(left.is_finite() && left == right && left.abs() < 0.99);
                left * left
            })
            .sum::<f32>();
        (energy / count as f32).sqrt()
    }

    #[test]
    fn all_factory_presets_have_different_audible_signatures() {
        let mut bass = bass(RATE);
        let mut signatures = HashSet::new();
        for (program, preset) in PRESETS.iter().enumerate() {
            bass.load_patch(Patch::from_program(program));
            bass.reset();
            let key = bass.settings.open[0] + 2;
            let mut signature = [0_i32; 8];
            for (take, window) in signature.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                bass.note_on(
                    key + 19 * take as i16,
                    0,
                    take as i32,
                    0.57 + take as f32 * 0.34,
                    0.0,
                );
                for level in &mut window[..3] {
                    *level = (measure(&mut bass, 2400) * 100_000.0) as i32;
                }
                bass.note_off(key + 19 * take as i16, 0, take as i32);
                window[3] = (measure(&mut bass, 2400) * 100_000.0) as i32;
            }
            assert!(
                signature.iter().any(|&level| level > 150),
                "{}",
                preset.name
            );
            assert!(signatures.insert(signature), "{}", preset.name);
        }
    }

    #[test]
    fn pick_finger_slap_pop_and_round_robin_change_the_recording() {
        let mut bass = bass(RATE);
        let mut signatures = HashSet::new();
        for style in 0..6 {
            bass.reset();
            set(&mut bass, P::Articulation, style as f32);
            bass.note_on(43, 0, 1, 0.92, 0.0);
            let signature = (0..4)
                .map(|_| (measure(&mut bass, 500) * 100_000.0) as u32)
                .collect::<Vec<_>>();
            assert!(signature.iter().any(|&level| level > 150), "style {style}");
            assert!(signatures.insert(signature));
        }
        let a = bass.bank.select(1, 23, 113, 0);
        let b = bass.bank.select(1, 23, 113, 1);
        assert_eq!((a.root, b.root), (23, 23));
        assert!(
            (260..3000)
                .any(|frame| bass.bank.read(a, frame as f64) != bass.bank.read(b, frame as f64))
        );
    }

    #[test]
    fn drop_tunings_produce_the_requested_fundamental() {
        for (rate, program, key) in [(44_100.0, 16, 21), (RATE, 18, 18), (96_000.0, 19, 16)] {
            let mut bass = bass(rate);
            bass.load_patch(Patch::from_program(program));
            bass.note_on(key, 0, 1, 0.9, 0.0);
            measure(&mut bass, (rate * 0.30) as usize);
            let frequency = hz(key, 0.0);
            let count = rate as usize;
            let mut power = [[0.0_f32; 2]; 3];
            for i in 0..count {
                let x = bass.sample()[0];
                let t = std::f32::consts::TAU * i as f32 / rate;
                let window = (1.0 - (t).cos()) * 0.5;
                for (f, result) in [frequency * 0.89, frequency, frequency * 1.11]
                    .into_iter()
                    .zip(&mut power)
                {
                    result[0] += x * window * (t * f).sin();
                    result[1] += x * window * (t * f).cos();
                }
            }
            let [lower, wanted, upper] = power.map(|[a, b]| a.hypot(b) / rate);
            assert!(
                wanted > 0.0025 && wanted > lower.max(upper) * 2.1,
                "{rate}, {key}: {power:?}"
            );
        }
    }

    #[test]
    fn envelope_and_pedal_extend_a_voice_without_stacking_retriggers() {
        let mut bass = bass(RATE);
        set(&mut bass, P::Attack, 0.4);
        bass.note_on(28, 0, 1, 0.88, 0.0);
        let fast = measure(&mut bass, 1200);
        bass.reset();
        set(&mut bass, P::Attack, 125.0);
        bass.note_on(28, 0, 2, 0.88, 0.0);
        let slow = measure(&mut bass, 1200);
        assert!(fast > slow * 4.0, "{fast} and {slow}");
        measure(&mut bass, 10_800);
        set(&mut bass, P::Hold, 2350.0);
        set(&mut bass, P::Release, 1150.0);
        bass.note_off(28, 0, 2);
        measure(&mut bass, 100_000);
        assert!(measure(&mut bass, 3400) > 0.001);
        set(&mut bass, P::Pedal, 100.0);
        measure(&mut bass, 18_000);
        assert!(bass.voices.iter().flatten().any(|voice| !voice.released));
        set(&mut bass, P::Pedal, 0.0);
        measure(&mut bass, 4800);
        assert!(bass.voices.iter().flatten().all(|voice| voice.released));
        bass.note_on(28, 0, 3, 0.92, 0.0);
        assert_eq!(
            bass.voices
                .iter()
                .flatten()
                .filter(|voice| voice.held)
                .count(),
            1
        );
    }

    #[test]
    fn saved_preset_keeps_the_envelope_dynamics_and_impact_settings() {
        let mut patch = Patch::from_program(23);
        for (id, plain) in [
            (P::Attack, 1.4),
            (P::Hold, 4400.0),
            (P::Release, 3850.0),
            (P::Impact, 82.0),
        ] {
            patch.apply(id as usize, PARAMS[id as usize].normalized(plain));
        }
        let decoded = crate::vst::decode(&crate::vst::encode(patch)).unwrap();
        assert_eq!(decoded, patch);
    }
}
