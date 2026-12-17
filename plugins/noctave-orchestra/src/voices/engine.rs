use crate::bank::{Bank, Mapping, RATE, Sample};
use crate::effects::Space;
use std::{io, sync::Arc};

use super::patch::{BEND_CENTER, Group, Mode, P, Patch, SOURCE_COUNT, Vowel};

const VOICES: usize = 36;
const HELD_KEYS: usize = 64;

#[derive(Clone, Copy)]
struct Settings {
    group: Group,
    a: Vowel,
    b: Vowel,
    mode: Mode,
    morph: f32,
    attack: f32,
    hold: u32,
    release: f32,
    transition: f32,
    vibrato: f32,
    tone: f32,
    low_pass: f32,
    output: f32,
    width: f32,
    room: f32,
    echo: f32,
    delay: f32,
    bend: f64,
    pedal: bool,
}

impl Settings {
    fn new(patch: Patch, rate: f32) -> Self {
        let frames = |id| (patch.plain(id) * 0.001 * rate).max(1.);
        let percent = |id| patch.plain(id) * 0.01;
        let morph = percent(P::Morph);
        let tone = percent(P::Tone);
        let cutoff = (4700. * 8.0_f32.powf(tone.min(0.))).min(rate * 0.42);
        let bend = patch.unit(P::Bend) - BEND_CENTER;
        let span = if bend < 0. {
            BEND_CENTER
        } else {
            1. - BEND_CENTER
        };
        Self {
            group: Group::from_index(patch.plain(P::Group) as usize),
            a: Vowel::from_index(patch.plain(P::A) as usize),
            b: Vowel::from_index(patch.plain(P::B) as usize),
            mode: Mode::from_index(patch.plain(P::Mode) as usize),
            morph: morph + (1. - morph) * patch.unit(P::Wheel),
            attack: frames(P::Attack),
            hold: (patch.plain(P::Hold) * 0.001 * rate).round() as u32,
            release: 0.001_f32.powf(frames(P::Release).recip()),
            transition: frames(P::Transition),
            vibrato: patch.plain(P::Vibrato) * 0.000_577_623,
            tone,
            low_pass: 1. - (-std::f32::consts::TAU * cutoff / rate).exp(),
            output: 10_f32.powf(patch.plain(P::Output) * 0.05),
            width: percent(P::Width),
            room: percent(P::Room),
            echo: percent(P::Echo),
            delay: patch.plain(P::Delay),
            bend: 2_f64.powf(f64::from(bend / span * patch.plain(P::BendRange)) / 12.),
            pedal: patch.unit(P::Pedal) >= 0.5,
        }
    }
}

#[derive(Clone, Copy)]
struct Key {
    pitch: i16,
    channel: i16,
    id: i32,
    stamp: u64,
    velocity: f32,
    tuning: f32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Gate {
    Held,
    Pedal,
    Hold(u32),
    Release,
    Handoff,
}

impl Gate {
    fn lift(settings: Settings) -> Self {
        if settings.pedal {
            Self::Pedal
        } else if settings.hold > 0 {
            Self::Hold(settings.hold)
        } else {
            Self::Release
        }
    }
}

#[derive(Clone, Copy)]
struct Head {
    sample: Sample,
    position: f64,
    speed: f64,
    interval: bool,
}

impl Head {
    fn new(sample: Sample, note: Key, rate: f32, mode: Mode, linked: bool, interval: bool) -> Self {
        let semitones = if sample.fixed {
            0.
        } else {
            (f32::from(note.pitch - i16::from(sample.root)) + note.tuning).clamp(-24., 24.)
        };
        let speed = sample.tune * RATE / f64::from(rate) * 2_f64.powf(f64::from(semitones) / 12.);
        let (position, speed) = if mode == Mode::Reverse {
            (
                ((RATE * 1.64) as usize).min(sample.frames - 2) as f64,
                -speed,
            )
        } else if linked && !interval {
            // Keep a connected vowel out of the transient of the following take.
            ((sample.loop_start as f64 * 0.5).min(RATE * 0.12), speed)
        } else {
            (0., speed)
        };
        Self {
            sample,
            position,
            speed,
            interval,
        }
    }

    fn next(&mut self, bank: &Bank, bend: f64, glide: f64) -> Option<[f32; 2]> {
        let delta = if self.sample.fixed {
            self.speed
        } else if self.interval {
            self.speed * bend
        } else {
            self.speed * bend * glide
        };
        bank.play(self.sample, &mut self.position, delta)
    }
}

#[derive(Clone, Copy)]
struct Voice {
    key: Key,
    heads: [Option<Head>; 2],
    paired: bool,
    mode: Mode,
    gate: Gate,
    attack: f32,
    transition: f32,
    from_pitch: f32,
    level: f32,
    release: f32,
    age: u32,
    last: [f32; 2],
}

#[derive(Clone, Copy)]
struct Performance {
    morph: [f32; 2],
    bend: f64,
    vibrato: f32,
    rate: f32,
}

impl Voice {
    fn next(
        &mut self,
        bank: &Bank,
        settings: Settings,
        performance: Performance,
    ) -> Option<[f32; 2]> {
        match self.gate {
            Gate::Held => {}
            Gate::Pedal if !settings.pedal => self.gate = Gate::lift(settings),
            Gate::Pedal => {}
            Gate::Hold(1) => self.gate = Gate::Release,
            Gate::Hold(ticks) => self.gate = Gate::Hold(ticks - 1),
            Gate::Release => self.release *= settings.release,
            Gate::Handoff => self.release = (self.release - self.transition).max(0.),
        }
        if self.release < 0.0001 {
            return None;
        }
        self.age = self.age.saturating_add(1);
        let age = self.age as f32 / performance.rate;
        let glide = if self.from_pitch == 0. {
            1.
        } else {
            let phase = (1. - self.age as f32 * self.transition).max(0.);
            if phase == 0. {
                self.from_pitch = 0.;
            }
            2_f64.powf(f64::from(self.from_pitch * phase * phase) / 12.)
        };
        let vibrato = performance.vibrato * ((age - 0.10) * 3.1).clamp(0., 1.);
        let bend = performance.bend * f64::from(1. + vibrato);
        let weights = if self.paired {
            performance.morph
        } else {
            [1., 0.]
        };
        let mut output = [0.; 2];
        for (head, weight) in self.heads.iter_mut().zip(weights) {
            if let Some(sample) = head.as_mut().and_then(|head| head.next(bank, bend, glide)) {
                output[0] += sample[0] * weight;
                output[1] += sample[1] * weight;
            } else {
                *head = None;
            }
        }
        if self.heads.iter().all(Option::is_none) {
            return None;
        }
        let ramp = (self.age as f32 * self.attack).min(1.);
        let pulse = if self.mode == Mode::Short {
            (1. - (age - 0.085).max(0.) / 0.285).max(0.).powi(2)
        } else {
            1.
        };
        if pulse == 0. {
            return None;
        }
        let gain = self.release * self.level * ramp * ramp * (3. - 2. * ramp) * pulse;
        self.last = output.map(|sample| sample * gain);
        Some(self.last)
    }

    fn priority(self) -> (bool, u32, u64) {
        let loudness = ((self.last[0].abs() + self.last[1].abs()) * 65536.) as u32;
        (self.gate == Gate::Held, loudness, self.key.stamp)
    }
}

pub struct Voices {
    pub patch: Patch,
    bank: Arc<Bank>,
    rate: f32,
    settings: Settings,
    voices: [Option<Voice>; VOICES],
    held: [Option<Key>; HELD_KEYS],
    sequences: [[u16; 128]; SOURCE_COUNT],
    stamp: u64,
    space: Space,
    morph: f32,
    output: f32,
    bend: f64,
    low: [f32; 2],
    stolen: [f32; 2],
    phase: f32,
    smooth: f32,
}

impl Voices {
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
            voices: [None; VOICES],
            held: [None; HELD_KEYS],
            sequences: [[0; 128]; SOURCE_COUNT],
            stamp: 0,
            space,
            morph: settings.morph,
            output: settings.output,
            bend: settings.bend,
            low: [0.; 2],
            stolen: [0.; 2],
            phase: 0.,
            smooth: 1. - (-1. / (rate * 0.017)).exp(),
        }
    }

    pub fn prepare(&mut self, rate: f32) -> io::Result<()> {
        if !(8_000. ..=384_000.).contains(&rate) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Unsupported sample rate",
            ));
        }
        let saved = self.patch;
        *self = Self::new(Arc::clone(&self.bank), rate);
        self.load_patch(saved);
        Ok(())
    }

    pub fn reset(&mut self) {
        self.voices.fill(None);
        self.held.fill(None);
        self.sequences.fill([0; 128]);
        self.stamp = 0;
        self.space.reset();
        self.morph = self.settings.morph;
        self.output = self.settings.output;
        self.bend = self.settings.bend;
        self.low = [0.; 2];
        self.stolen = [0.; 2];
        self.phase = 0.;
    }

    pub fn load_patch(&mut self, patch: Patch) {
        self.patch = patch;
        self.refresh();
        self.reset();
    }

    pub fn parameter(&mut self, id: usize, value: f32) {
        if self.patch.apply(id, value) {
            self.refresh();
        }
    }

    fn refresh(&mut self) {
        self.settings = Settings::new(self.patch, self.rate);
        self.space.decay(self.patch.plain(P::Decay));
    }

    fn head(&mut self, note: Key, vowel: Vowel, link: Option<Key>) -> Option<Head> {
        let settings = self.settings;
        let key = note.pitch as u8;
        let velocity = (note.velocity * 127.).round().clamp(1., 127.) as u8;
        if let Some(previous) = link
            && let Some(source) = settings.group.transition(vowel, previous.pitch, note.pitch)
            && let Some(sample) = self.bank.select(source, key, velocity, 0, Mapping::Natural)
            && sample.root == key
        {
            return Some(Head::new(
                sample,
                note,
                self.rate,
                settings.mode,
                true,
                true,
            ));
        }
        let source = settings.group.source(vowel, settings.mode);
        let sequence = &mut self.sequences[source][usize::from(key)];
        let mode = if settings.mode == Mode::Reverse {
            Mapping::Extended
        } else {
            Mapping::Natural
        };
        let sample = self
            .bank
            .select(source, key, velocity, usize::from(*sequence), mode)?;
        *sequence = sequence.wrapping_add(1);
        Some(Head::new(
            sample,
            note,
            self.rate,
            settings.mode,
            link.is_some(),
            false,
        ))
    }

    fn start(&mut self, key: Key, from: Option<Key>) {
        let settings = self.settings;
        let first = self.head(key, settings.a, from);
        let second = (settings.group.source(settings.a, settings.mode)
            != settings.group.source(settings.b, settings.mode))
        .then(|| self.head(key, settings.b, from))
        .flatten();
        let paired = first.is_some() && second.is_some();
        let heads = if first.is_none() {
            [second, None]
        } else {
            [first, second]
        };
        if heads[0].is_none() {
            return;
        }
        let mut from_pitch = 0.;
        if let Some(previous) = from {
            if let Some(voice) = self
                .voices
                .iter_mut()
                .flatten()
                .find(|voice| voice.key.stamp == previous.stamp && voice.gate == Gate::Held)
            {
                voice.gate = Gate::Handoff;
            }
            let step = previous.pitch - key.pitch;
            if step.abs() <= 5 {
                from_pitch = f32::from(step) * 0.55;
            }
        }
        let slot = self
            .voices
            .iter_mut()
            .min_by_key(|voice| voice.map(Voice::priority))
            .unwrap();
        if let Some(stolen) = slot {
            for (tail, sample) in self.stolen.iter_mut().zip(stolen.last) {
                *tail += sample;
            }
        }
        let linked = from.is_some();
        *slot = Some(Voice {
            key,
            heads,
            paired,
            mode: settings.mode,
            gate: Gate::Held,
            attack: if linked {
                settings.transition.recip()
            } else {
                settings.attack.recip()
            },
            transition: settings.transition.recip(),
            from_pitch,
            level: key.velocity.powf(if settings.mode == Mode::Short {
                1.17
            } else {
                0.71
            }),
            release: 1.,
            age: 0,
            last: [0.; 2],
        });
    }

    pub fn note_on(&mut self, pitch: i16, channel: i16, id: i32, velocity: f32, cents: f32) {
        if !(31..=96).contains(&pitch) || !velocity.is_finite() {
            return;
        }
        if velocity <= 0. {
            self.note_off(pitch, channel, id);
            return;
        }
        let from = if self.settings.mode == Mode::Legato {
            self.voices
                .iter()
                .flatten()
                .filter(|voice| {
                    voice.mode == Mode::Legato
                        && voice.gate == Gate::Held
                        && voice.key.channel == channel
                })
                .max_by_key(|voice| voice.key.stamp)
                .map(|voice| voice.key)
        } else {
            None
        };
        self.stamp = self.stamp.wrapping_add(1);
        let key = Key {
            pitch,
            channel,
            id,
            stamp: self.stamp,
            velocity: velocity.min(1.),
            tuning: if cents.is_finite() {
                cents.clamp(-1200., 1200.) * 0.01
            } else {
                0.
            },
        };
        let slot = self
            .held
            .iter_mut()
            .min_by_key(|note| note.map(|note| note.stamp))
            .unwrap();
        if let Some(previous) = slot {
            for voice in self
                .voices
                .iter_mut()
                .flatten()
                .filter(|voice| voice.key.stamp == previous.stamp)
            {
                voice.gate = Gate::Handoff;
            }
        }
        *slot = Some(key);
        self.start(key, from);
    }

    pub fn note_off(&mut self, pitch: i16, channel: i16, id: i32) {
        let Some(key) = self
            .held
            .iter_mut()
            .filter(|note| {
                note.is_some_and(|key| {
                    key.pitch == pitch && key.channel == channel && (id < 0 || key.id == id)
                })
            })
            .min_by_key(|note| note.unwrap().stamp)
            .and_then(Option::take)
        else {
            return;
        };
        let Some(voice) = self
            .voices
            .iter_mut()
            .flatten()
            .find(|voice| voice.key.stamp == key.stamp && voice.gate == Gate::Held)
        else {
            return;
        };
        if self.settings.mode == Mode::Legato
            && voice.mode == Mode::Legato
            && let Some(return_to) = self
                .held
                .iter()
                .flatten()
                .filter(|held| held.channel == channel)
                .max_by_key(|held| held.stamp)
                .copied()
        {
            self.start(return_to, Some(key));
        } else {
            voice.gate = Gate::lift(self.settings);
        }
    }

    #[inline]
    pub fn sample(&mut self) -> [f32; 2] {
        let settings = self.settings;
        self.morph += (settings.morph - self.morph) * self.smooth;
        self.output += (settings.output - self.output) * self.smooth;
        self.bend += (settings.bend - self.bend) * f64::from(self.smooth);
        let tau = std::f32::consts::TAU;
        self.phase = (self.phase + tau * 5.13 / self.rate) % tau;
        let performance = Performance {
            morph: [(1. - self.morph).max(0.).sqrt(), self.morph.max(0.).sqrt()],
            bend: self.bend,
            vibrato: self.phase.sin() * settings.vibrato,
            rate: self.rate,
        };
        let mut output = self.stolen;
        for tail in &mut self.stolen {
            *tail = if tail.abs() > 1e-7 {
                *tail * (1. - self.smooth)
            } else {
                0.
            };
        }
        for voice in &mut self.voices {
            if let Some(sample) = voice
                .as_mut()
                .and_then(|voice| voice.next(&self.bank, settings, performance))
            {
                output[0] += sample[0];
                output[1] += sample[1];
            } else {
                *voice = None;
            }
        }
        for (sample, low) in output.iter_mut().zip(&mut self.low) {
            *low += (*sample - *low) * settings.low_pass;
            if low.abs() < 1e-13 {
                *low = 0.;
            }
            *sample += (*sample - *low) * settings.tone;
        }
        let [left, right] =
            self.space
                .process(output, settings.room, settings.echo, settings.delay);
        let middle = (left + right) * 0.5;
        let side = (left - right) * (settings.width * 0.5);
        [(middle + side) * self.output, (middle - side) * self.output].map(soft_peak)
    }
}

fn soft_peak(value: f32) -> f32 {
    let excess = value.abs() - 0.82;
    if excess > 0. {
        (0.82 + excess / (1. + excess / 0.17)).copysign(value)
    } else {
        value
    }
}
