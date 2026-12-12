use std::{io, sync::Arc};

use crate::{
    bank::{Bank, Mapping, RATE, Sample},
    effects::Space,
    patch::{BEND_CENTER, P, Patch, Playback, SOUNDS},
};

const POLYPHONY: usize = 48;

#[derive(Clone, Copy)]
struct Settings {
    sources: [usize; 4],
    blend: [f32; 4],
    shift: [f32; 4],
    motion: f32,
    step: f32,
    grain: f64,
    playback: Playback,
    attack: f32,
    hold: u32,
    release: f32,
    bloom: f32,
    tone: f32,
    low_pass: f32,
    width: f32,
    gain: f32,
    room: f32,
    echo: f32,
    delay_ms: f32,
    bend: f64,
    pedal: bool,
}

impl Settings {
    fn new(patch: Patch, rate: f32) -> Self {
        let frames = |parameter| (patch.plain(parameter) * 0.001 * rate).max(1.);
        let unit = |parameter| patch.plain(parameter) * 0.01;
        let (x, y) = (unit(P::X), unit(P::Y));
        let tone = unit(P::Tone);
        let cutoff = (4500. * 7.0_f32.powf(tone.min(0.))).min(rate * 0.42);
        let normalized = patch.unit(P::Bend);
        let bend = if normalized < BEND_CENTER {
            (normalized - BEND_CENTER) / BEND_CENTER
        } else {
            (normalized - BEND_CENTER) / (1. - BEND_CENTER)
        };
        Self {
            sources: [P::A, P::B, P::C, P::D].map(|p| patch.plain(p) as usize),
            shift: [P::APitch, P::BPitch, P::CPitch, P::DPitch].map(|p| patch.plain(p)),
            blend: std::array::from_fn(|i| {
                [(1. - x) * (1. - y), x * (1. - y), (1. - x) * y, x * y][i].sqrt()
                    * unit([P::ALevel, P::BLevel, P::CLevel, P::DLevel][i])
            }),
            motion: unit(P::Motion) * 0.68,
            step: 1. / (rate * patch.plain(P::Speed)),
            grain: f64::from(frames(P::Grain)),
            playback: Playback::from_plain(patch.plain(P::Mode)),
            attack: frames(P::Attack).recip(),
            hold: (patch.plain(P::Hold) * rate * 0.001).round() as u32,
            release: 0.001_f32.powf(frames(P::Release).recip()),
            bloom: frames(P::Bloom).recip(),
            tone,
            low_pass: 1. - (-std::f32::consts::TAU * cutoff / rate).exp(),
            width: unit(P::Width),
            gain: 10_f32.powf(patch.plain(P::Output) * 0.05),
            room: (unit(P::Room) + patch.unit(P::Wheel) * 0.24).min(0.95),
            echo: unit(P::Echo),
            delay_ms: patch.plain(P::Time),
            bend: 2.0_f64.powf(f64::from(bend * patch.plain(P::BendRange)) / 12.),
            pedal: patch.unit(P::Pedal) >= 0.5,
        }
    }
}

#[derive(Clone, Copy)]
struct Head {
    sample: Sample,
    position: f64,
    speed: f64,
    origin: f64,
    other: f64,
    phase: f64,
    step: f64,
    scan: f64,
    stride: f64,
    limit: f64,
}
impl Head {
    fn new(
        sample: Sample,
        note: f32,
        rate: f32,
        mode: Playback,
        grain: f64,
        serial: usize,
    ) -> Self {
        let semitones = if sample.fixed {
            0.
        } else {
            (note - f32::from(sample.root)).clamp(-48., 48.)
        };
        let speed = sample.tune * RATE / f64::from(rate) * 2_f64.powf(f64::from(semitones) / 12.);
        let span = (sample.frames - 3) as f64;
        // Allow a full octave of bend and an octave of per-note tuning inside the buffer.
        let duration = grain.min(span / (4.1 * speed));
        let limit = (span - 4. * duration * speed).clamp(1., RATE * 2.);
        let granular = !sample.fixed && mode != Playback::Natural;
        let reverse = granular && mode == Playback::Reverse;
        let scan = if mode == Playback::Freeze {
            limit.min(RATE * 0.18)
        } else {
            0.
        };
        let position = if sample.fixed {
            (serial.wrapping_mul(13793) % sample.loop_end.max(1)) as f64
        } else if reverse {
            duration * speed * 4.
        } else {
            scan
        };
        Self {
            sample,
            position,
            origin: if reverse { position } else { 0. },
            other: position,
            phase: 0.,
            step: if granular { 2. / duration } else { 0. },
            scan,
            speed: if reverse { -speed } else { speed },
            limit,
            stride: if mode == Playback::Freeze {
                0.
            } else {
                duration * RATE / f64::from(rate) * 0.115
            },
        }
    }
    fn next(&mut self, bank: &Bank, bend: f64) -> Option<[f32; 2]> {
        let delta = if self.sample.fixed {
            self.speed
        } else {
            self.speed * bend
        };
        if self.step == 0. {
            return bank.play(self.sample, &mut self.position, delta);
        }
        // Two overlapping grains with complementary smoothstep windows.
        let mut raw = self.sample;
        raw.loop_end = 0;
        let a = bank.play(raw, &mut self.position, delta)?;
        let b = bank.play(raw, &mut self.other, delta)?;
        let p = self.phase as f32;
        let w = p * p * (3. - 2. * p);
        self.phase += self.step;
        if self.phase >= 1. {
            self.phase -= 1.;
            self.position = self.other;
            self.scan = (self.scan + self.stride) % self.limit;
            self.other = self.scan + self.origin;
        }
        Some(std::array::from_fn(|i| a[i] + (b[i] - a[i]) * w))
    }
}

#[derive(Clone, Copy)]
enum Gate {
    Held,
    Pedal,
    Hold(u32),
    Release,
}

impl Gate {
    fn after_key(pedal: bool, hold: u32) -> Self {
        if pedal {
            Self::Pedal
        } else if hold > 0 {
            Self::Hold(hold)
        } else {
            Self::Release
        }
    }
}

#[derive(Clone, Copy)]
struct Voice {
    key: i16,
    channel: i16,
    note_id: i32,
    stamp: usize,
    heads: [Option<Head>; 4],
    gate: Gate,
    attack: f32,
    release: f32,
    bloom: f32,
    velocity: f32,
    pan: f32,
    last: [f32; 2],
}

impl Voice {
    fn next(
        &mut self,
        bank: &Bank,
        settings: Settings,
        bend: f64,
        mix: [f32; 4],
    ) -> Option<[f32; 2]> {
        match self.gate {
            Gate::Held => {}
            Gate::Pedal if !settings.pedal => {
                self.gate = Gate::after_key(false, settings.hold);
            }
            Gate::Pedal => {}
            Gate::Hold(1) => self.gate = Gate::Release,
            Gate::Hold(remaining) => self.gate = Gate::Hold(remaining - 1),
            Gate::Release => self.release *= settings.release,
        }
        if self.release < 0.0002 {
            return None;
        }
        self.attack = (self.attack + settings.attack).min(1.);
        self.bloom = (self.bloom + settings.bloom).min(1.);
        let bloom = self.bloom * self.bloom * (3. - 2. * self.bloom);
        let mut output = [0.; 2];
        let weights = [mix[0], mix[1] * bloom, mix[2], mix[3]];
        for (head, weight) in self.heads.iter_mut().zip(weights) {
            if let Some(reading) = head.as_mut().and_then(|head| head.next(bank, bend)) {
                for (sum, sample) in output.iter_mut().zip(reading) {
                    *sum += weight * sample;
                }
            } else {
                *head = None;
            }
        }
        if self.heads.iter().all(Option::is_none) {
            return None;
        }
        let gain = self.velocity * self.attack * self.attack * self.release;
        self.last = [
            output[0] * gain * (1. - self.pan),
            output[1] * gain * (1. + self.pan),
        ];
        Some(self.last)
    }

    fn priority(self) -> (bool, u32, usize) {
        let held = matches!(self.gate, Gate::Held);
        let loudness = ((self.last[0].abs() + self.last[1].abs()) * 10_000.) as u32;
        (held, loudness, self.stamp)
    }
}

pub struct Atmos {
    pub patch: Patch,
    bank: Arc<Bank>,
    rate: f32,
    settings: Settings,
    voices: [Option<Voice>; POLYPHONY],
    round_robin: [[u16; 128]; SOUNDS.len()],
    phase: f32,
    serial: usize,
    space: Space,
    bend: f64,
    low: [f32; 2],
    stolen: [f32; 2],
    smoothing: f32,
    mix: [f32; 4],
    gain: f32,
}

impl Atmos {
    pub fn new(bank: Arc<Bank>, rate: f32) -> Self {
        let rate = rate.clamp(8_000., 384_000.);
        let patch = Patch::from_program(0);
        let settings = Settings::new(patch, rate);
        let mut space = Space::new(rate);
        space.decay(patch.plain(P::Decay));
        Self {
            patch,
            bank,
            rate,
            settings,
            voices: [None; POLYPHONY],
            round_robin: [[0; 128]; SOUNDS.len()],
            phase: 0.,
            serial: 0,
            space,
            bend: 1.,
            low: [0.; 2],
            stolen: [0.; 2],
            smoothing: 1. - (-1. / (rate * 0.005)).exp(),
            mix: settings.blend,
            gain: settings.gain,
        }
    }

    pub fn prepare(&mut self, rate: f32) -> io::Result<()> {
        if !(8_000. ..=384_000.).contains(&rate) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Unsupported sample rate",
            ));
        }
        let patch = self.patch;
        *self = Self::new(Arc::clone(&self.bank), rate);
        self.load_patch(patch);
        Ok(())
    }

    pub fn reset(&mut self) {
        self.voices.fill(None);
        self.round_robin.fill([0; 128]);
        self.phase = 0.;
        self.serial = 0;
        self.bend = self.settings.bend;
        self.low = [0.; 2];
        self.stolen = [0.; 2];
        self.gain = self.settings.gain;
        self.mix = self.settings.blend;
        self.space.reset();
    }

    pub fn load_patch(&mut self, patch: Patch) {
        self.patch = patch;
        self.update_settings();
        self.reset();
    }

    pub fn parameter(&mut self, id: usize, value: f32) {
        if self.patch.apply(id, value) {
            self.update_settings();
        }
    }

    fn update_settings(&mut self) {
        self.settings = Settings::new(self.patch, self.rate);
        self.space.decay(self.patch.plain(P::Decay));
    }

    fn head(&mut self, layer: usize, pitch: f32, velocity: u8) -> Option<Head> {
        let sound = self.settings.sources[layer];
        if sound == 0 {
            return None;
        }
        let key = pitch.round().clamp(0., 127.) as u8;
        let sequence = &mut self.round_robin[sound][usize::from(key)];
        let mapping = Mapping::Extended;
        let sample = self
            .bank
            .select(sound, key, velocity, usize::from(*sequence), mapping)?;
        *sequence = sequence.wrapping_add(1);
        Some(Head::new(
            sample,
            pitch,
            self.rate,
            if layer == 1 {
                self.settings.playback
            } else {
                Playback::Natural
            },
            self.settings.grain,
            self.serial,
        ))
    }

    pub fn note_on(&mut self, pitch: i16, channel: i16, id: i32, velocity: f32, cents: f32) {
        if !(0..128).contains(&pitch) || !velocity.is_finite() {
            return;
        }
        if velocity <= 0. {
            self.note_off(pitch, channel, id);
            return;
        }
        let velocity = velocity.min(1.);
        let midi = (velocity * 127.).round().clamp(1., 127.) as u8;
        let tune = if cents.is_finite() {
            cents.clamp(-1200., 1200.) * 0.01
        } else {
            0.
        };
        // Zone selection follows the key, with continuous VST tuning applied to playback.
        let mut heads =
            std::array::from_fn(|i| self.head(i, f32::from(pitch) + self.settings.shift[i], midi));
        for head in heads.iter_mut().flatten() {
            if !head.sample.fixed {
                head.speed *= 2_f64.powf(f64::from(tune) / 12.);
            }
        }
        if heads.iter().all(Option::is_none) {
            return;
        }
        let slot = self
            .voices
            .iter_mut()
            .min_by_key(|voice| voice.map(Voice::priority))
            .unwrap();
        if let Some(voice) = slot {
            for (tail, last) in self.stolen.iter_mut().zip(voice.last) {
                *tail += last;
            }
        }
        self.serial = self.serial.wrapping_add(1);
        *slot = Some(Voice {
            key: pitch,
            channel,
            note_id: id,
            stamp: self.serial,

            heads,
            gate: Gate::Held,
            attack: 0.,
            release: 1.,
            bloom: 0.,
            velocity: velocity.powf(1.21),
            pan: (f32::from(pitch % 12) - 5.5) * 0.018,
            last: [0.; 2],
        });
    }

    pub fn note_off(&mut self, pitch: i16, channel: i16, id: i32) {
        if let Some(voice) = self
            .voices
            .iter_mut()
            .flatten()
            .filter(|voice| {
                matches!(voice.gate, Gate::Held)
                    && voice.key == pitch
                    && voice.channel == channel
                    && (id < 0 || voice.note_id == id)
            })
            .min_by_key(|voice| voice.stamp)
        {
            voice.gate = Gate::after_key(self.settings.pedal, self.settings.hold);
        }
    }

    #[inline]
    pub fn sample(&mut self) -> [f32; 2] {
        let settings = self.settings;
        self.bend += (settings.bend - self.bend) * f64::from(self.smoothing);
        for (mix, target) in self.mix.iter_mut().zip(settings.blend) {
            *mix += (target - *mix) * self.smoothing;
        }
        self.gain += (settings.gain - self.gain) * self.smoothing;
        let mut output = self.stolen;
        self.stolen = self.stolen.map(|tail| {
            if tail.abs() > 1e-7 {
                tail * (1. - self.smoothing)
            } else {
                0.
            }
        });
        self.phase = (self.phase + settings.step).fract();
        let (a, b) = (self.phase * std::f32::consts::TAU).sin_cos();
        let mix = std::array::from_fn(|i| self.mix[i] * (1. + settings.motion * [a, b, -b, -a][i]));
        for slot in &mut self.voices {
            if let Some(voice) = slot {
                if let Some(reading) = voice.next(&self.bank, settings, self.bend, mix) {
                    output[0] += reading[0];
                    output[1] += reading[1];
                } else {
                    *slot = None;
                }
            }
        }
        for (sample, low) in output.iter_mut().zip(&mut self.low) {
            *low += (*sample - *low) * settings.low_pass;
            if low.abs() < 1e-13 {
                *low = 0.;
            }
            let high = *sample - *low;
            *sample += high * settings.tone;
        }
        let [left, right] =
            self.space
                .process(output, settings.room, settings.echo, settings.delay_ms);
        let mid = (left + right) * 0.5;
        let side = (left - right) * (settings.width * 0.5);
        [(mid + side) * self.gain, (mid - side) * self.gain].map(soft_peak)
    }
}

fn soft_peak(sample: f32) -> f32 {
    let over = (sample.abs() - 0.82).max(0.);
    if over > 0. {
        (0.82 + over / (1. + over / 0.17)).copysign(sample)
    } else {
        sample
    }
}
