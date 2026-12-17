use crate::bank::{Bank, Mapping, RATE, Sample};
use crate::effects::Space;
use std::{io, sync::Arc};

use super::patch::{Articulation, BEND_CENTER, Family, Mode, P, Patch, SOURCE_COUNT, Section};

const VOICES: usize = 40;
const FIRST_SWITCH: i16 = 12;
const MAX_HELD: usize = 64;

#[derive(Clone, Copy)]
struct Settings {
    section: Section,
    art: Articulation,
    mode: Mode,
    dynamics: f32,
    attack: f32,
    release: f32,
    hold: u32,
    transition: f32,
    vibrato: f32,
    tone: f32,
    low_pass: f32,
    width: f32,
    output: f32,
    room: f32,
    echo: f32,
    time: f32,
    bend: f64,
    pedal: bool,
}

impl Settings {
    fn new(patch: Patch, rate: f32) -> Self {
        let frames = |id| (patch.plain(id) * 0.001 * rate).max(1.);
        let percent = |id| patch.plain(id) * 0.01;
        let base = percent(P::Dynamics);
        let tone = percent(P::Tone);
        let cutoff = (5100. * 8.0_f32.powf(tone.min(0.))).min(rate * 0.42);
        let bend = patch.unit(P::Bend) - BEND_CENTER;
        let span = if bend < 0. {
            BEND_CENTER
        } else {
            1. - BEND_CENTER
        };
        Self {
            section: Section::from_index(patch.plain(P::Section) as usize),
            art: Articulation::from_index(patch.plain(P::Articulation) as usize),
            mode: Mode::from_index(patch.plain(P::Mode) as usize),
            dynamics: base + (1. - base) * patch.unit(P::Wheel),
            attack: frames(P::Attack),
            release: 0.001_f32.powf(frames(P::Release).recip()),
            hold: (patch.plain(P::Hold) * 0.001 * rate).round() as u32,
            transition: frames(P::Legato),
            vibrato: patch.plain(P::Vibrato) * 0.000_577_623,
            tone,
            low_pass: 1. - (-std::f32::consts::TAU * cutoff / rate).exp(),
            width: percent(P::Width),
            output: 10_f32.powf(patch.plain(P::Output) * 0.05),
            room: percent(P::Room),
            echo: percent(P::Echo),
            time: patch.plain(P::Time),
            bend: 2_f64.powf(f64::from(bend / span * patch.plain(P::BendRange)) / 12.),
            pedal: patch.unit(P::Pedal) >= 0.5,
        }
    }
}

#[derive(Clone, Copy)]
struct Note {
    pitch: i16,
    channel: i16,
    id: i32,
    velocity: f32,
    tune: f32,
    stamp: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Gate {
    Held,
    Pedal,
    Hold(u32),
    Release,
    LegatoFade,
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
}

impl Head {
    fn new(sample: Sample, note: Note, rate: f32, mode: Mode, linked: bool) -> Self {
        let interval = if sample.fixed {
            0.
        } else {
            (f32::from(note.pitch - i16::from(sample.root)) + note.tune).clamp(-30., 30.)
        };
        let ratio = sample.tune * RATE / f64::from(rate) * 2_f64.powf(f64::from(interval) / 12.);
        if mode == Mode::Reverse {
            let position = ((RATE * 1.8) as usize).min(sample.frames - 2) as f64;
            Self {
                sample,
                position,
                speed: -ratio,
            }
        } else {
            let position = if linked && sample.loop_start > 0 {
                // Skip the new bow onset for connected notes while preserving the sustain.
                (sample.loop_start as f64 * 0.50).min(RATE * 0.19)
            } else {
                0.
            };
            Self {
                sample,
                position,
                speed: ratio,
            }
        }
    }

    fn next(&mut self, bank: &Bank, rate_change: f64) -> Option<[f32; 2]> {
        let delta = self.speed * if self.sample.fixed { 1. } else { rate_change };
        bank.play(self.sample, &mut self.position, delta)
    }
}

#[derive(Clone, Copy)]
struct Part {
    soft: Option<Head>,
    strong: Option<Head>,
    accent: Option<Head>,
    pan: f32,
    weight: f32,
    tremolo: bool,
}

impl Part {
    fn next(&mut self, bank: &Bank, pitch: f64, dynamics: f32, tremolo: f32) -> Option<[f32; 2]> {
        let read = |head: &mut Option<Head>| {
            let result = head.as_mut().and_then(|head| head.next(bank, pitch));
            if result.is_none() {
                *head = None;
            }
            result
        };
        let (soft, strong, accent) = (
            read(&mut self.soft),
            read(&mut self.strong),
            read(&mut self.accent),
        );
        let mut signal = match (soft, strong) {
            (Some(a), Some(b)) => {
                let p = (1. - dynamics).sqrt();
                let f = dynamics.sqrt();
                std::array::from_fn(|i| p * a[i] + f * b[i])
            }
            (Some(a), None) | (None, Some(a)) => a,
            (None, None) if accent.is_some() => [0.; 2],
            (None, None) => return None,
        };
        if let Some(accent) = accent {
            for i in 0..2 {
                signal[i] = signal[i] * 0.87 + accent[i] * (0.28 + 0.23 * dynamics);
            }
        }
        let gain = self.weight
            * if self.tremolo {
                0.70 + tremolo * 0.28
            } else {
                1.
            };
        Some([
            signal[0] * gain * (1. - self.pan),
            signal[1] * gain * (1. + self.pan),
        ])
    }
}

#[derive(Clone, Copy)]
struct Voice {
    note: Note,
    gate: Gate,
    parts: [Option<Part>; 2],
    art: Articulation,
    monophonic: bool,
    age: u32,
    attack: f32,
    release: f32,
    crossfade: f32,
    glide: f32,
    initial_pitch: f32,
    level: f32,
    last: [f32; 2],
}

#[derive(Clone, Copy)]
struct Performance {
    rate: f32,
    dynamics: f32,
    bend: f64,
    vibrato: f32,
    tremolo: f32,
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
            Gate::Hold(left) => self.gate = Gate::Hold(left - 1),
            Gate::Release => self.release *= settings.release,
            Gate::LegatoFade => self.release = (self.release - self.crossfade).max(0.),
        }
        if self.release < 0.00015 {
            return None;
        }
        self.age = self.age.saturating_add(1);
        let seconds = self.age as f32 / performance.rate;
        let mut dynamics =
            (performance.dynamics + (self.note.velocity - 0.66) * 0.18).clamp(0., 1.);
        let swell = if self.art == Articulation::Swell {
            let rise = (seconds * 0.72).min(1.);
            let bloom = rise * rise * (3. - 2. * rise);
            dynamics += (1. - dynamics) * bloom * 0.42;
            0.58 + bloom * 0.42
        } else {
            1.
        };
        let expression = if self.art.sustaining() {
            0.67 + dynamics * 0.39
        } else {
            1.
        };
        let vibrato = if self.art.sustaining() {
            let ramp = ((seconds - 0.095) * 2.8).clamp(0., 1.);
            let depth = if self.art == Articulation::Vibrato {
                settings.vibrato.max(0.003_46)
            } else {
                settings.vibrato
            };
            ramp * performance.vibrato * depth
        } else {
            0.
        };
        let glide = if self.initial_pitch == 0. {
            1.
        } else {
            let remaining = (1. - self.age as f32 * self.glide).max(0.);
            if remaining == 0. {
                self.initial_pitch = 0.;
            }
            2_f64.powf(f64::from(self.initial_pitch * remaining * remaining) / 12.)
        };
        let pitch = performance.bend * glide * f64::from(1. + vibrato);
        let ramp = (self.age as f32 * self.attack).min(1.);
        let envelope = ramp * ramp * (3. - ramp * 2.);
        let mut output = [0.; 2];
        for part in &mut self.parts {
            if let Some(reading) = part
                .as_mut()
                .and_then(|part| part.next(bank, pitch, dynamics, performance.tremolo))
            {
                output[0] += reading[0];
                output[1] += reading[1];
            } else {
                *part = None;
            }
        }
        if self.parts.iter().all(Option::is_none) {
            return None;
        }
        self.last =
            output.map(|sample| sample * self.level * envelope * self.release * expression * swell);
        Some(self.last)
    }

    fn priority(self) -> (bool, u32, u64) {
        let loudness = ((self.last[0].abs() + self.last[1].abs()) * 100_000.) as u32;
        (self.gate == Gate::Held, loudness, self.note.stamp)
    }
}

pub struct Strings {
    pub patch: Patch,
    bank: Arc<Bank>,
    rate: f32,
    settings: Settings,
    active: [Option<Voice>; VOICES],
    held: [Option<Note>; MAX_HELD],
    sequence: [[u16; 128]; SOURCE_COUNT],
    stamp: u64,
    keyswitch: Option<Articulation>,
    space: Space,
    bend: f64,
    dynamics: f32,
    output: f32,
    vibrato_phase: f32,
    tremolo_phase: f32,
    smoothing: f32,
    low: [f32; 2],
    stolen: [f32; 2],
}

impl Strings {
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
            active: [None; VOICES],
            held: [None; MAX_HELD],
            sequence: [[0; 128]; SOURCE_COUNT],
            stamp: 0,
            keyswitch: None,
            space,
            bend: settings.bend,
            dynamics: settings.dynamics,
            output: settings.output,
            vibrato_phase: 0.,
            tremolo_phase: 0.,
            smoothing: 1. - (-1. / (rate * 0.015)).exp(),
            low: [0.; 2],
            stolen: [0.; 2],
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
        self.active.fill(None);
        self.held.fill(None);
        self.sequence.fill([0; 128]);
        self.stamp = 0;
        self.keyswitch = None;
        self.space.reset();
        self.bend = self.settings.bend;
        self.dynamics = self.settings.dynamics;
        self.output = self.settings.output;
        self.vibrato_phase = 0.;
        self.tremolo_phase = 0.;
        self.low = [0.; 2];
        self.stolen = [0.; 2];
    }

    pub fn load_patch(&mut self, patch: Patch) {
        self.patch = patch;
        self.refresh();
        self.reset();
    }

    pub fn parameter(&mut self, id: usize, value: f32) {
        if self.patch.apply(id, value) {
            if [P::Program, P::Section, P::Articulation]
                .iter()
                .any(|&parameter| parameter as usize == id)
            {
                self.keyswitch = None;
            }
            self.refresh();
        }
    }

    fn refresh(&mut self) {
        self.settings = Settings::new(self.patch, self.rate);
        self.space.decay(self.patch.plain(P::Decay));
    }

    fn next_take(&mut self, source: usize, key: u8) -> usize {
        let sequence = &mut self.sequence[source][usize::from(key)];
        let take = usize::from(*sequence);
        *sequence = sequence.wrapping_add(1);
        take
    }

    fn part(
        &mut self,
        note: Note,
        family: Family,
        weight: f32,
        articulation: Articulation,
        linked: bool,
    ) -> Option<Part> {
        if weight == 0. {
            return None;
        }
        let key = note.pitch as u8;
        let source = family.source(articulation);
        let take = self.next_take(source, key);
        let mode = self.settings.mode;
        let mapping = if mode == Mode::Reverse {
            Mapping::Extended
        } else {
            Mapping::Natural
        };
        let velocity = (note.velocity * 127.).round().clamp(1., 127.) as u8;
        let crossfade = articulation.sustaining() && family.swell_bow();
        let sample = self.bank.select(
            source,
            key,
            if crossfade { 1 } else { velocity },
            take,
            mapping,
        )?;
        let strong = if crossfade {
            self.bank
                .select(source, key, 127, take, mapping)
                .filter(|&sample_f| sample_f != sample)
        } else {
            None
        };
        let accent = if family.swell_bow() && articulation == Articulation::Marcato && !linked {
            let short = family.source(Articulation::Short);
            let take = self.next_take(short, key);
            self.bank.select(short, key, velocity, take, mapping)
        } else {
            None
        };
        let head = |sample| Head::new(sample, note, self.rate, mode, linked);
        Some(Part {
            soft: Some(head(sample)),
            strong: strong.map(head),
            accent: accent.map(head),
            pan: family.pan(),
            weight,
            tremolo: family == Family::SoloCello && articulation == Articulation::Tremolo,
        })
    }

    fn start_note(&mut self, note: Note, articulation: Articulation, previous: Option<Note>) {
        let settings = self.settings;
        let linked = previous.is_some();
        let parts = settings
            .section
            .parts(note.pitch as u8)
            .map(|(family, weight)| self.part(note, family, weight, articulation, linked));
        if parts.iter().all(Option::is_none) {
            return;
        }
        let mut interval = 0.;
        if let Some(previous) = previous {
            for voice in self
                .active
                .iter_mut()
                .flatten()
                .filter(|voice| voice.note.stamp == previous.stamp)
            {
                voice.gate = Gate::LegatoFade;
            }
            let semitones = previous.pitch - note.pitch;
            if semitones.abs() <= 5 {
                interval = f32::from(semitones) * 0.72;
            }
        }
        let slot = self
            .active
            .iter_mut()
            .min_by_key(|voice| voice.map(Voice::priority))
            .unwrap();
        if let Some(old) = slot {
            for (tail, sample) in self.stolen.iter_mut().zip(old.last) {
                *tail += sample;
            }
        }
        let attack = if linked {
            settings.transition
        } else if articulation == Articulation::Swell {
            settings.attack.max(self.rate * 0.24)
        } else {
            settings.attack
        };
        let voice = Voice {
            note,
            gate: Gate::Held,
            parts,
            art: articulation,
            monophonic: settings.mode == Mode::Legato && articulation.sustaining(),
            age: 0,
            attack: attack.recip(),
            release: 1.,
            crossfade: settings.transition.recip(),
            glide: settings.transition.recip(),
            initial_pitch: interval,
            level: note.velocity.powf(if articulation.sustaining() {
                0.59
            } else {
                1.10
            }),
            last: [0.; 2],
        };
        *slot = Some(voice);
    }

    pub fn note_on(&mut self, pitch: i16, channel: i16, id: i32, velocity: f32, cents: f32) {
        if !velocity.is_finite() {
            return;
        }
        if velocity <= 0. {
            self.note_off(pitch, channel, id);
            return;
        }
        if let Some(index) = pitch
            .checked_sub(FIRST_SWITCH)
            .filter(|&i| (0..Articulation::LABELS.len() as i16).contains(&i))
        {
            self.keyswitch = Some(Articulation::from_index(index as usize));
            return;
        }
        if !(24..=108).contains(&pitch) {
            return;
        }
        let art = self.keyswitch.unwrap_or(self.settings.art);
        let previous = if self.settings.mode == Mode::Legato && art.sustaining() {
            self.active
                .iter()
                .flatten()
                .filter(|voice| {
                    voice.gate == Gate::Held && voice.note.channel == channel && voice.monophonic
                })
                .max_by_key(|voice| voice.note.stamp)
                .map(|voice| voice.note)
        } else {
            None
        };
        self.stamp = self.stamp.wrapping_add(1);
        let note = Note {
            pitch,
            channel,
            id,
            velocity: velocity.min(1.),
            stamp: self.stamp,
            tune: if cents.is_finite() {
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
        if let Some(old) = slot {
            for voice in self
                .active
                .iter_mut()
                .flatten()
                .filter(|voice| voice.note.stamp == old.stamp)
            {
                voice.gate = Gate::LegatoFade;
            }
        }
        *slot = Some(note);
        self.start_note(note, art, previous);
    }

    pub fn note_off(&mut self, pitch: i16, channel: i16, id: i32) {
        let Some(note) = self
            .held
            .iter_mut()
            .filter(|entry| {
                entry.is_some_and(|note| {
                    note.pitch == pitch && note.channel == channel && (id < 0 || id == note.id)
                })
            })
            .min_by_key(|entry| entry.unwrap().stamp)
            .and_then(Option::take)
        else {
            return;
        };
        let Some(voice) = self
            .active
            .iter_mut()
            .flatten()
            .find(|voice| voice.note.stamp == note.stamp && voice.gate == Gate::Held)
        else {
            return;
        };
        if voice.monophonic && self.settings.mode == Mode::Legato {
            let previous = self
                .held
                .iter()
                .flatten()
                .filter(|other| other.channel == channel)
                .max_by_key(|other| other.stamp)
                .copied();
            if let Some(previous) = previous {
                self.start_note(
                    previous,
                    self.keyswitch.unwrap_or(self.settings.art),
                    Some(note),
                );
                return;
            }
        }
        voice.gate = Gate::lift(self.settings);
    }

    #[inline]
    pub fn sample(&mut self) -> [f32; 2] {
        let settings = self.settings;
        self.dynamics += (settings.dynamics - self.dynamics) * self.smoothing;
        self.output += (settings.output - self.output) * self.smoothing;
        self.bend += (settings.bend - self.bend) * f64::from(self.smoothing);
        let tau = std::f32::consts::TAU;
        self.vibrato_phase = (self.vibrato_phase + 5.17 * tau / self.rate) % tau;
        self.tremolo_phase = (self.tremolo_phase + 12.9 * tau / self.rate) % tau;
        let performance = Performance {
            rate: self.rate,
            dynamics: self.dynamics,
            bend: self.bend,
            vibrato: self.vibrato_phase.sin(),
            tremolo: self.tremolo_phase.sin(),
        };
        let mut output = self.stolen;
        for tail in &mut self.stolen {
            *tail = if tail.abs() < 1e-7 {
                0.
            } else {
                *tail * (1. - self.smoothing)
            };
        }
        for voice in &mut self.active {
            if let Some(reading) = voice
                .as_mut()
                .and_then(|voice| voice.next(&self.bank, settings, performance))
            {
                output[0] += reading[0];
                output[1] += reading[1];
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
        let [left, right] = self
            .space
            .process(output, settings.room, settings.echo, settings.time);
        let mid = (left + right) * 0.5;
        let side = (left - right) * (settings.width * 0.5);
        [(mid + side) * self.output, (mid - side) * self.output].map(soft_peak)
    }
}

fn soft_peak(value: f32) -> f32 {
    let margin = value.abs() - 0.82;
    if margin > 0. {
        (0.82 + margin / (1. + margin / 0.17)).copysign(value)
    } else {
        value
    }
}
