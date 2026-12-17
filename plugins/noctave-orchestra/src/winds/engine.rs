use crate::bank::{Bank, Mapping, RATE, Sample};
use crate::effects::Space;
use std::{io, sync::Arc};

use super::patch::{Articulation, BEND_CENTER, Instrument, Mode, P, Patch, Range, SOURCE_COUNT};

const VOICES: usize = 40;
const MAX_HELD: usize = 96;

#[derive(Clone, Copy)]
struct Settings {
    instruments: [Instrument; 2],
    art: Articulation,
    mode: Mode,
    range: Range,
    layer_pitch: i16,
    blend: f32,
    breath: f32,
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
    expression: f32,
    pedal: bool,
}

impl Settings {
    fn new(patch: Patch, rate: f32) -> Self {
        let frames = |id| (patch.plain(id) * 0.001 * rate).max(1.);
        let percent = |id| patch.plain(id) * 0.01;
        let base = percent(P::Breath);
        let tone = percent(P::Tone);
        let cutoff = (4800. * 5.0_f32.powf(tone.min(0.))).min(rate * 0.42);
        let bend = patch.unit(P::Bend) - BEND_CENTER;
        let span = if bend < 0. {
            BEND_CENTER
        } else {
            1. - BEND_CENTER
        };
        Self {
            instruments: [P::InstrumentA, P::InstrumentB]
                .map(|id| Instrument::from_index(patch.plain(id) as usize)),
            art: Articulation::from_index(patch.plain(P::Articulation) as usize),
            mode: Mode::from_index(patch.plain(P::Mode) as usize),
            range: Range::from_index(patch.plain(P::Range) as usize),
            layer_pitch: patch.plain(P::Interval).round() as i16,
            blend: percent(P::Blend),
            breath: base + (1. - base) * patch.unit(P::Wheel),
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
            expression: patch.unit(P::Expression),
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
    art: Articulation,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Gate {
    Held,
    Pedal,
    Hold(u32),
    Release,
    Crossfade,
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
    fn new(sample: Sample, key: i16, tune: f32, rate: f32, mode: Mode, linked: bool) -> Self {
        let interval = f64::from(f32::from(key - i16::from(sample.root)) + tune);
        let speed = sample.tune * RATE / f64::from(rate) * 2_f64.powf(interval / 12.);
        let position = if mode == Mode::Reverse {
            sample.frames.saturating_sub(2) as f64
        } else if linked {
            (sample.loop_start as f64 * 0.42).min(RATE * 0.16)
        } else {
            0.
        };
        Self {
            sample,
            position,
            speed: if mode == Mode::Reverse { -speed } else { speed },
        }
    }

    fn read(head: &mut Option<Self>, bank: &Bank, pitch: f64) -> Option<[f32; 2]> {
        let result = head
            .as_mut()
            .and_then(|head| bank.play(head.sample, &mut head.position, head.speed * pitch));
        if result.is_none() {
            *head = None;
        }
        result
    }
}

#[derive(Clone, Copy)]
struct Part {
    main: Option<Head>,
    loud: Option<Head>,
    accent: Option<Head>,
    gate_seconds: Option<f32>,
    modeled_fall: bool,
    modeled_vibrato: bool,
}

impl Part {
    fn next(
        &mut self,
        bank: &Bank,
        pitch: f64,
        breath: f32,
        seconds: f32,
        vibrato: f32,
        depth: f32,
    ) -> Option<[f32; 2]> {
        let gate = self
            .gate_seconds
            .map_or(1., |end| ((end - seconds) * 18.).clamp(0., 1.));
        if gate == 0. {
            return None;
        }
        let slide = if self.modeled_fall {
            let drop = ((seconds - 0.055) * 2.65).clamp(0., 1.);
            2_f64.powf(f64::from(-0.62 * drop * drop))
        } else {
            1.
        };
        let ramp = ((seconds - 0.075) * 3.25).clamp(0., 1.);
        let depth = if self.modeled_vibrato {
            depth.max(0.004_05)
        } else {
            depth
        };
        let pitch = pitch * slide * f64::from(1. + ramp * vibrato * depth);
        let main = Head::read(&mut self.main, bank, pitch);
        let loud = Head::read(&mut self.loud, bank, pitch);
        let accent = Head::read(&mut self.accent, bank, pitch);
        let signal = match (main, loud) {
            (Some(soft), Some(strong)) => {
                let a = (1. - breath).sqrt();
                let b = breath.sqrt();
                [soft[0] * a + strong[0] * b, soft[1] * a + strong[1] * b]
            }
            (Some(signal), None) | (None, Some(signal)) => signal,
            (None, None) if accent.is_some() => [0.; 2],
            (None, None) => return None,
        };
        let growth = (0.57 + breath * 0.54) * gate;
        let accent = accent.unwrap_or([0.; 2]);
        Some(std::array::from_fn(|channel| {
            signal[channel] * growth + accent[channel] * (0.2 + breath * 0.21) * gate
        }))
    }
}

#[derive(Clone, Copy)]
struct Performance {
    rate: f32,
    breath: f32,
    bend: f64,
    blend: f32,
    vibrato: f32,
}

#[derive(Clone, Copy)]
struct Voice {
    note: Note,
    gate: Gate,
    parts: [Option<Part>; 2],
    dual_layer: bool,
    legato: bool,
    age: u32,
    attack: f32,
    release: f32,
    crossfade: f32,
    glide: f32,
    initial_pitch: f32,
    velocity_gain: f32,
    last: [f32; 2],
}

impl Voice {
    fn next(&mut self, bank: &Bank, settings: Settings, live: Performance) -> Option<[f32; 2]> {
        match self.gate {
            Gate::Held => {}
            Gate::Pedal if !settings.pedal => self.gate = Gate::lift(settings),
            Gate::Pedal => {}
            Gate::Hold(1) => self.gate = Gate::Release,
            Gate::Hold(left) => self.gate = Gate::Hold(left - 1),
            Gate::Release => self.release *= settings.release,
            Gate::Crossfade => self.release = (self.release - self.crossfade).max(0.),
        }
        if self.release < 0.00015 {
            return None;
        }
        self.age = self.age.saturating_add(1);
        let seconds = self.age as f32 / live.rate;
        let mut breath = (live.breath + (self.note.velocity - 0.61) * 0.32).clamp(0., 1.);
        let gesture = match self.note.art {
            Articulation::Swell => {
                let t = (seconds * 1.16).min(1.);
                let rise = t * t * (3. - 2. * t);
                breath = breath * (0.62 + rise * 0.38) + (1. - breath) * rise * 0.42;
                0.39 + rise * 0.61
            }
            Articulation::Marcato => {
                let accent = (1. - seconds * 5.2).max(0.);
                breath += (1. - breath) * accent * 0.38;
                1. + accent * 0.16
            }
            _ => 1.,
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
        let pitch = live.bend * glide;
        let depth = if self.note.art.sustains() {
            settings.vibrato
        } else {
            0.
        };
        let [a, b] = self.parts.each_mut().map(|part| {
            let result = part
                .as_mut()
                .and_then(|part| part.next(bank, pitch, breath, seconds, live.vibrato, depth));
            if result.is_none() {
                *part = None;
            }
            result
        });
        let signal = match (a, b) {
            (Some(a), Some(b)) => {
                let wa = 1. - live.blend;
                let wb = live.blend;
                let spread = 0.24 * (wa * wb * 4.);
                [
                    a[0] * wa * (1. + spread) + b[0] * wb * (1. - spread),
                    a[1] * wa * (1. - spread) + b[1] * wb * (1. + spread),
                ]
            }
            (Some(a), None) if self.dual_layer => a.map(|sample| sample * (1. - live.blend)),
            (Some(a), None) => a,
            (None, Some(b)) => b.map(|sample| sample * live.blend),
            (None, None) => return None,
        };
        let ramp = (self.age as f32 * self.attack).min(1.);
        let envelope = ramp * ramp * (3. - ramp * 2.);
        self.last =
            signal.map(|sample| sample * envelope * self.release * gesture * self.velocity_gain);
        Some(self.last)
    }

    fn priority(self) -> (bool, u32, u64) {
        let level = ((self.last[0].abs() + self.last[1].abs()) * 100_000.) as u32;
        (self.gate == Gate::Held, level, self.note.stamp)
    }
}

pub struct Winds {
    pub patch: Patch,
    bank: Arc<Bank>,
    rate: f32,
    settings: Settings,
    voices: [Option<Voice>; VOICES],
    held: [Option<Note>; MAX_HELD],
    sequence: [[u16; 128]; SOURCE_COUNT],
    stamp: u64,
    keyswitch: [Option<Articulation>; 16],
    space: Space,
    bend: f64,
    breath: f32,
    blend: f32,
    amplitude: f32,
    vibrato_phase: f32,
    vibrato_step: f32,
    smoothing: f32,
    low: [f32; 2],
    stolen: [f32; 2],
}

impl Winds {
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
            held: [None; MAX_HELD],
            sequence: [[0; 128]; SOURCE_COUNT],
            stamp: 0,
            keyswitch: [None; 16],
            space,
            bend: settings.bend,
            breath: settings.breath,
            blend: settings.blend,
            amplitude: settings.output * settings.expression,
            vibrato_phase: 0.,
            vibrato_step: std::f32::consts::TAU * 5.17 / rate,
            smoothing: 1. - (-1. / (rate * 0.013)).exp(),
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
        self.voices.fill(None);
        self.held.fill(None);
        self.sequence.fill([0; 128]);
        self.stamp = 0;
        self.keyswitch.fill(None);
        self.space.reset();
        self.bend = self.settings.bend;
        self.breath = self.settings.breath;
        self.blend = self.settings.blend;
        self.amplitude = self.settings.output * self.settings.expression;
        self.vibrato_phase = 0.;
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
            if id == P::Program as usize || id == P::Articulation as usize {
                self.keyswitch.fill(None);
            }
            self.refresh();
        }
    }

    fn refresh(&mut self) {
        self.settings = Settings::new(self.patch, self.rate);
        self.space.decay(self.patch.plain(P::Decay));
    }

    fn select(&self, source: usize, key: u8, velocity: u8, take: usize) -> Option<Sample> {
        let (mapping, limit) = match self.settings.range {
            Range::Recorded => (Mapping::Natural, 3),
            Range::Extended => (Mapping::Extended, 18),
        };
        self.bank
            .select(source, key, velocity, take, mapping)
            .filter(|sample| sample.root.abs_diff(key) <= limit)
    }

    fn take(&mut self, source: usize, key: u8) -> usize {
        let value = &mut self.sequence[source][usize::from(key)];
        let take = usize::from(*value);
        *value = value.wrapping_add(1);
        take
    }

    fn part(
        &mut self,
        note: Note,
        instrument: Instrument,
        pitch: i16,
        linked: bool,
    ) -> Option<Part> {
        let key = u8::try_from(pitch).ok().filter(|&key| key < 128)?;
        let recordings = instrument.recordings();
        let recorded = match note.art {
            Articulation::Vibrato => recordings.vibrato,
            Articulation::Staccato => recordings.short,
            Articulation::Staccatissimo => recordings.very_short.or(recordings.short),
            Articulation::Fall => recordings.fall,
            _ => None,
        };
        let source = recorded.unwrap_or(recordings.sustain);
        let take = self.take(source, key);
        let velocity = (127. * note.velocity).round().clamp(1., 127.) as u8;
        let sustaining = note.art.sustains() && self.settings.mode != Mode::Reverse;
        let main = self.select(source, key, if sustaining { 1 } else { velocity }, take)?;
        let loud = if sustaining {
            self.select(source, key, 127, take)
                .filter(|&sample| sample != main)
        } else {
            None
        };
        let accent = if note.art == Articulation::Marcato && !linked && sustaining {
            recordings.short.and_then(|source| {
                let take = self.take(source, key);
                self.select(source, key, velocity, take)
            })
        } else {
            None
        };
        let gate_seconds = match note.art {
            Articulation::Staccato if recorded.is_none() => Some(0.22),
            Articulation::Staccato if instrument == Instrument::Harmonica => Some(0.37),
            Articulation::Staccatissimo if recordings.very_short.is_none() => Some(0.134),
            Articulation::Fall if recorded.is_none() => Some(0.44),
            _ => None,
        };
        let head = |sample| {
            Head::new(
                sample,
                pitch,
                note.tune,
                self.rate,
                self.settings.mode,
                linked,
            )
        };
        Some(Part {
            main: Some(head(main)),
            loud: loud.map(head),
            accent: accent.map(head),
            gate_seconds,
            modeled_fall: note.art == Articulation::Fall && recorded.is_none(),
            modeled_vibrato: note.art == Articulation::Vibrato && recorded.is_none(),
        })
    }

    fn start(&mut self, note: Note, previous: Option<Note>) -> bool {
        let settings = self.settings;
        let [a, b] = settings.instruments;
        let linked = previous.is_some();
        let same = a == b && settings.layer_pitch == 0;
        let first = self.part(note, a, note.pitch, linked);
        let second = if same {
            None
        } else {
            self.part(note, b, note.pitch + settings.layer_pitch, linked)
        };
        if first.is_none() && (second.is_none() || settings.blend == 0.) {
            return false;
        }
        let legato = settings.mode == Mode::Legato && note.art.sustains();
        if legato {
            for voice in self
                .voices
                .iter_mut()
                .flatten()
                .filter(|voice| voice.legato && voice.note.channel == note.channel)
            {
                voice.gate = Gate::Crossfade;
            }
        }
        let glide = previous
            .map(|previous| f32::from(previous.pitch - note.pitch))
            .filter(|interval| interval.abs() <= 6.)
            .unwrap_or(0.);
        let slot = self
            .voices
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
        } else {
            settings.attack
        };
        *slot = Some(Voice {
            note,
            gate: Gate::Held,
            parts: [first, second],
            dual_layer: !same,
            legato,
            age: 0,
            attack: attack.recip(),
            release: 1.,
            crossfade: settings.transition.recip(),
            glide: settings.transition.recip(),
            initial_pitch: glide * 0.74,
            velocity_gain: 0.09 + 0.91 * note.velocity.powf(1.25),
            last: [0.; 2],
        });
        true
    }

    pub fn note_on(&mut self, pitch: i16, channel: i16, id: i32, velocity: f32, tuning: f32) {
        if !(0..128).contains(&pitch)
            || !(0..16).contains(&channel)
            || !velocity.is_finite()
            || !tuning.is_finite()
        {
            return;
        }
        if velocity <= 0. {
            self.note_off(pitch, channel, id);
            return;
        }
        if let Some(art) = Articulation::keyswitch(pitch) {
            self.keyswitch[channel as usize] = Some(art);
            return;
        }
        self.stamp = self.stamp.wrapping_add(1);
        let note = Note {
            pitch,
            channel,
            id,
            velocity: velocity.min(1.),
            tune: (tuning * 0.01).clamp(-2., 2.),
            stamp: self.stamp,
            art: self.keyswitch[channel as usize].unwrap_or(self.settings.art),
        };
        let previous = if self.settings.mode == Mode::Legato && note.art.sustains() {
            self.voices
                .iter()
                .flatten()
                .filter(|voice| {
                    voice.legato && voice.note.channel == channel && voice.gate == Gate::Held
                })
                .max_by_key(|voice| voice.note.stamp)
                .map(|voice| voice.note)
        } else {
            None
        };
        if self.start(note, previous) {
            let index = self
                .held
                .iter()
                .enumerate()
                .min_by_key(|(_, held)| held.map(|note| note.stamp))
                .unwrap()
                .0;
            if let Some(old) = self.held[index].replace(note) {
                for voice in self
                    .voices
                    .iter_mut()
                    .flatten()
                    .filter(|voice| voice.note.stamp == old.stamp && voice.gate == Gate::Held)
                {
                    voice.gate = Gate::lift(self.settings);
                }
            }
        }
    }

    pub fn note_off(&mut self, pitch: i16, channel: i16, id: i32) {
        let Some((index, note)) = self
            .held
            .iter()
            .copied()
            .enumerate()
            .filter_map(|(index, note)| {
                note.filter(|note| {
                    note.pitch == pitch && note.channel == channel && (id < 0 || id == note.id)
                })
                .map(|note| (index, note))
            })
            .min_by_key(|(_, note)| note.stamp)
        else {
            return;
        };
        self.held[index] = None;
        let mut was_legato = false;
        for voice in self
            .voices
            .iter_mut()
            .flatten()
            .filter(|voice| voice.note.stamp == note.stamp)
        {
            if voice.gate == Gate::Held {
                was_legato |= voice.legato;
                voice.gate = Gate::lift(self.settings);
            }
        }
        if was_legato
            && self.settings.mode == Mode::Legato
            && let Some(prior) = self
                .held
                .iter()
                .flatten()
                .filter(|prior| prior.channel == channel && prior.art.sustains())
                .max_by_key(|prior| prior.stamp)
                .copied()
        {
            self.start(prior, Some(note));
        }
    }

    pub fn sample(&mut self) -> [f32; 2] {
        let settings = self.settings;
        self.bend += (settings.bend - self.bend) * f64::from(self.smoothing);
        self.breath += (settings.breath - self.breath) * self.smoothing;
        self.blend += (settings.blend - self.blend) * self.smoothing;
        self.amplitude += (settings.output * settings.expression - self.amplitude) * self.smoothing;
        self.vibrato_phase += self.vibrato_step;
        if self.vibrato_phase >= std::f32::consts::TAU {
            self.vibrato_phase -= std::f32::consts::TAU;
        }
        let live = Performance {
            rate: self.rate,
            breath: self.breath,
            bend: self.bend,
            blend: self.blend,
            vibrato: self.vibrato_phase.sin(),
        };
        let mut output = self.stolen;
        for tail in &mut self.stolen {
            *tail = if tail.abs() < 1e-7 {
                0.
            } else {
                *tail * (1. - self.smoothing)
            };
        }
        for voice in &mut self.voices {
            if let Some(signal) = voice
                .as_mut()
                .and_then(|voice| voice.next(&self.bank, settings, live))
            {
                output[0] += signal[0];
                output[1] += signal[1];
            } else {
                *voice = None;
            }
        }
        let tone = (settings.tone + (live.breath - 0.4) * 0.24).clamp(-1., 1.);
        for (sample, low) in output.iter_mut().zip(&mut self.low) {
            *low += (*sample - *low) * settings.low_pass;
            if low.abs() < 1e-13 {
                *low = 0.;
            }
            *sample += (*sample - *low) * tone;
        }
        let [left, right] = self
            .space
            .process(output, settings.room, settings.echo, settings.time);
        let mid = (left + right) * 0.5;
        let side = (left - right) * (settings.width * 0.5);
        [(mid + side) * self.amplitude, (mid - side) * self.amplitude].map(soft_peak)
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
