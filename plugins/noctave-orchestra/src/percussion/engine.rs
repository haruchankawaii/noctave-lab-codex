use crate::bank::{Bank, Mapping, RATE, Sample};
use crate::effects::Space;
use std::{io, sync::Arc};

use super::patch::{Articulation, BEND_CENTER, Layout, P, Patch, SOURCE_COUNT, Sound, Tail};

const VOICES: usize = 36;
const STRIKES: usize = 7;

#[derive(Clone, Copy)]
struct Settings {
    layout: Layout,
    primary: Sound,
    layer: Sound,
    art: Articulation,
    tail: Tail,
    blend: f32,
    interval: f32,
    velocity: f32,
    tune: f64,
    attack: f32,
    release: f32,
    damping: f32,
    rise: f32,
    repeat: f32,
    tone: f32,
    low_pass: f32,
    width: f32,
    room: f32,
    echo: f32,
    time: f32,
    gain: f32,
    wheel: f32,
    pedal: bool,
}

impl Settings {
    fn new(patch: Patch, rate: f32) -> Self {
        let percent = |parameter| patch.plain(parameter) * 0.01;
        let frames = |parameter| (patch.plain(parameter) * rate * 0.001).max(1.);
        let tone = percent(P::Tone);
        let cutoff = (4300. * 7_f32.powf(tone.min(0.))).min(rate * 0.42);
        let bend = patch.unit(P::Bend) - BEND_CENTER;
        let span = if bend < 0. {
            BEND_CENTER
        } else {
            1. - BEND_CENTER
        };
        let tune = patch.plain(P::Tune) + (bend / span) * patch.plain(P::BendRange);
        Self {
            layout: Layout::from_index(patch.plain(P::Layout) as usize),
            primary: Sound::from_index(patch.plain(P::SoundA) as usize),
            layer: Sound::from_index(patch.plain(P::SoundB) as usize),
            art: Articulation::from_index(patch.plain(P::Articulation) as usize),
            tail: Tail::from_index(patch.plain(P::Tail) as usize),
            blend: percent(P::Blend),
            interval: patch.plain(P::Interval),
            velocity: percent(P::Velocity),
            tune: ratio(tune),
            attack: frames(P::Attack).recip(),
            release: 0.001_f32.powf(frames(P::Release).recip()),
            damping: percent(P::Damping),
            rise: patch.plain(P::Rise) * 0.001,
            repeat: patch.plain(P::Rate),
            tone,
            low_pass: 1. - (-std::f32::consts::TAU * cutoff / rate).exp(),
            width: percent(P::Width),
            room: percent(P::Room),
            echo: percent(P::Echo),
            time: patch.plain(P::Time),
            gain: 10_f32.powf(patch.plain(P::Output) * 0.05) * patch.unit(P::Expression),
            wheel: patch.unit(P::Wheel),
            pedal: patch.unit(P::Pedal) >= 0.5,
        }
    }
}

fn ratio(semitones: f32) -> f64 {
    2_f64.powf(f64::from(semitones) / 12.)
}

#[derive(Clone, Copy)]
struct Note {
    pitch: u8,
    channel: i16,
    id: i32,
    velocity: f32,
    tuning: f32,
    serial: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Playback {
    Hit,
    Reverse,
    RecordedRoll,
    Repeat,
}

#[derive(Clone, Copy)]
struct Gesture {
    source: usize,
    playback: Playback,
    swell: bool,
    damped: bool,
}

impl Gesture {
    fn new(sound: Sound, art: Articulation, rise: f32) -> Self {
        let rec = sound.recordings();
        let mut result = Self {
            source: rec.hit,
            playback: Playback::Hit,
            swell: false,
            damped: false,
        };
        match art {
            Articulation::Auto | Articulation::Hit => {}
            Articulation::Alternate if rec.alternate != 0 => result.source = rec.alternate,
            Articulation::Alternate => {}
            Articulation::Damped => {
                result.damped = true;
                if rec.muted != 0 {
                    result.source = rec.muted;
                }
            }
            Articulation::Reverse => result.playback = Playback::Reverse,
            Articulation::Swell if rec.swell[0] != 0 => {
                let index = usize::from(rise >= 2.75) + usize::from(rise >= 5.45);
                result.source = rec.swell[index];
            }
            Articulation::Roll | Articulation::Swell => {
                result.swell = art == Articulation::Swell;
                if rec.roll == 0 {
                    result.playback = Playback::Repeat;
                } else {
                    result.source = rec.roll;
                    result.playback = Playback::RecordedRoll;
                }
            }
        }
        result
    }

    fn sustained(self) -> bool {
        matches!(self.playback, Playback::Repeat | Playback::RecordedRoll)
    }
}

#[derive(Clone, Copy)]
struct Head {
    sample: Sample,
    position: f64,
    speed: f64,
    age: u32,
    gain: f32,
}

impl Head {
    fn new(sample: Sample, note: Note, offset: f32, rate: f32, mode: Playback, gain: f32) -> Self {
        let interval = if sample.fixed {
            0.
        } else {
            f32::from(i16::from(note.pitch) - i16::from(sample.root))
        };
        let speed = sample.tune * RATE / f64::from(rate) * ratio(interval + note.tuning + offset);
        let (position, speed) = if mode == Playback::Reverse {
            let position = ((RATE * 3.1) as usize).min(sample.frames - 2) as f64;
            (position, -speed)
        } else {
            (0., speed)
        };
        Self {
            sample,
            position,
            speed,
            age: 0,
            gain,
        }
    }

    fn play(&mut self, bank: &Bank, pitch: f64, rate: f32, repeat: bool) -> Option<[f32; 2]> {
        self.age = self.age.saturating_add(1);
        let window = if repeat {
            let seconds = self.age as f32 / rate;
            let tail = ((0.208 - seconds) * 22.).clamp(0., 1.);
            if tail == 0. {
                return None;
            }
            tail * tail
        } else {
            1.
        };
        bank.play(self.sample, &mut self.position, self.speed * pitch)
            .map(|samples| samples.map(|sample| sample * self.gain * window))
    }
}

#[derive(Clone, Copy)]
struct Performance {
    rate: f32,
    pitch: f64,
    wheel: f32,
    blend: f32,
}

#[derive(Clone, Copy)]
struct PartFrame {
    seconds: f32,
    active: bool,
    settings: Settings,
    live: Performance,
}

#[derive(Clone, Copy)]
struct Part {
    gesture: Gesture,
    offset: f32,
    heads: [Option<Head>; STRIKES],
    cursor: usize,
    next: f32,
    hand: u32,
    seed: u32,
}

fn bank_take(bank: &Bank, source: usize, pitch: u8, velocity: f32, take: usize) -> Option<Sample> {
    let mode = if source <= 2 {
        if (36..=60).contains(&pitch) {
            Mapping::Natural
        } else {
            Mapping::Extended
        }
    } else {
        Mapping::Chromatic
    };
    let level = (velocity * 127.).round().clamp(1., 127.) as u8;
    bank.select(source, pitch, level, take, mode)
        .filter(|sample| sample.fixed || sample.root.abs_diff(pitch) <= 12)
}

impl Part {
    fn new(
        bank: &Bank,
        gesture: Gesture,
        note: Note,
        offset: f32,
        performance: Performance,
        take: usize,
    ) -> Option<Self> {
        let velocity = if gesture.swell {
            note.velocity.min(0.43)
        } else {
            note.velocity
        };
        let sample = bank_take(bank, gesture.source, note.pitch, velocity, take)?;
        let mut heads = [None; STRIKES];
        let gain = if gesture.playback == Playback::Repeat {
            0.54
        } else {
            1.
        };
        heads[0] = Some(Head::new(
            sample,
            note,
            offset,
            performance.rate,
            gesture.playback,
            gain,
        ));
        Some(Self {
            gesture,
            offset,
            heads,
            cursor: 1,
            next: 0.,
            hand: 1,
            seed: 0x13ba_372f ^ (note.serial as u32).rotate_left(7) ^ (gesture.source as u32),
        })
    }

    fn next(
        &mut self,
        bank: &Bank,
        note: Note,
        frame: PartFrame,
        sequence: &mut [u32; SOURCE_COUNT],
    ) -> Option<[f32; 2]> {
        let PartFrame {
            seconds,
            active,
            settings,
            live,
        } = frame;
        let rise = if self.gesture.swell {
            let t = (seconds / settings.rise).clamp(0., 1.);
            t * t * (3. - 2. * t)
        } else {
            1.
        };
        let intensity = (0.54 + 0.42 * live.wheel + note.velocity * 0.23).min(1.);
        let repeat = self.gesture.playback == Playback::Repeat;
        if repeat && active {
            let tick = live.rate / settings.repeat;
            if self.next == 0. {
                self.next = tick;
            }
            self.next -= 1.;
            if self.next <= 0. {
                self.seed = self
                    .seed
                    .wrapping_mul(1_664_525)
                    .wrapping_add(1_013_904_223);
                let jitter = (self.seed >> 16) as f32 * (1. / 65_535.) - 0.5;
                let hand = if self.hand & 1 == 0 { 1. } else { 0.92 };
                let velocity = (note.velocity * (0.46 + 0.56 * rise) * hand
                    + live.wheel * 0.18
                    + jitter * 0.055)
                    .clamp(0.08, 1.);
                let take = next_take(sequence, self.gesture.source);
                if let Some(sample) =
                    bank_take(bank, self.gesture.source, note.pitch, velocity, take)
                {
                    self.heads[self.cursor] = Some(Head::new(
                        sample,
                        note,
                        self.offset,
                        live.rate,
                        Playback::Repeat,
                        (0.43 + velocity * 0.18) * hand,
                    ));
                    self.cursor = (self.cursor + 1) % STRIKES;
                }
                self.hand = self.hand.wrapping_add(1);
                self.next += tick * (1. + jitter * 0.12);
            }
        }
        let mut finished = true;
        let mut sum = [0.; 2];
        for head in &mut self.heads {
            if let Some(signal) = head
                .as_mut()
                .and_then(|head| head.play(bank, live.pitch, live.rate, repeat))
            {
                finished = false;
                sum[0] += signal[0];
                sum[1] += signal[1];
            } else {
                *head = None;
            }
        }
        if finished && !(repeat && active) {
            return None;
        }
        let damping = if self.gesture.damped {
            0.003_f32.powf(seconds * 4.8)
        } else if settings.damping > 0. && !self.gesture.sustained() {
            0.006_f32.powf(seconds * settings.damping * settings.damping * 4.3)
        } else {
            1.
        };
        let performance = if self.gesture.sustained() {
            intensity * (0.21 + rise * 0.79)
        } else {
            1.
        };
        Some(sum.map(|sample| sample * performance * damping))
    }
}

fn next_take(sequence: &mut [u32; SOURCE_COUNT], source: usize) -> usize {
    let take = sequence[source];
    sequence[source] = take.wrapping_add(1);
    take as usize
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Gate {
    Ring,
    Held,
    Pedal,
    Release,
    Choke,
}

#[derive(Clone, Copy)]
struct Voice {
    note: Note,
    parts: [Option<Part>; 2],
    layered: bool,
    cymbal: bool,
    gate: Gate,
    age: u32,
    level: f32,
    release: f32,
    last: [f32; 2],
}

impl Voice {
    fn next(
        &mut self,
        bank: &Bank,
        settings: Settings,
        live: Performance,
        sequence: &mut [u32; SOURCE_COUNT],
    ) -> Option<[f32; 2]> {
        if self.gate == Gate::Pedal && !settings.pedal {
            self.gate = Gate::Release;
        }
        if self.gate == Gate::Release {
            self.release *= settings.release;
        } else if self.gate == Gate::Choke {
            self.release *= 1. - (208. / live.rate);
        }
        if self.release < 0.0001 {
            return None;
        }
        self.age = self.age.saturating_add(1);
        let frame = PartFrame {
            seconds: self.age as f32 / live.rate,
            active: matches!(self.gate, Gate::Held | Gate::Pedal),
            settings,
            live,
        };
        let [a, b] = self.parts.each_mut().map(|part| {
            let signal = part
                .as_mut()
                .and_then(|p| p.next(bank, self.note, frame, sequence));
            if signal.is_none() {
                *part = None;
            }
            signal
        });
        let signal = match (a, b) {
            (Some(a), Some(b)) => {
                let blend = live.blend;
                let left = 1. - blend;
                let spread = left * blend * 0.92;
                [
                    a[0] * left * (1. + spread) + b[0] * blend * (1. - spread),
                    a[1] * left * (1. - spread) + b[1] * blend * (1. + spread),
                ]
            }
            (Some(a), None) if self.layered => a.map(|sample| sample * (1. - live.blend)),
            (Some(a), None) => a,
            (None, Some(b)) => b.map(|sample| sample * live.blend),
            (None, None) => return None,
        };
        let attack = (settings.attack * self.age as f32).min(1.);
        self.last = signal.map(|sample| sample * self.level * attack * self.release);
        Some(self.last)
    }

    fn priority(self) -> (bool, u32, u64) {
        let loudness = ((self.last[0].abs() + self.last[1].abs()) * 120_000.) as u32;
        (
            matches!(self.gate, Gate::Held | Gate::Pedal),
            loudness,
            self.note.serial,
        )
    }
}

pub struct Percussion {
    pub patch: Patch,
    bank: Arc<Bank>,
    rate: f32,
    settings: Settings,
    active: [Option<Voice>; VOICES],
    keyswitches: [Option<Articulation>; 16],
    sequence: [u32; SOURCE_COUNT],
    serial: u64,
    space: Space,
    low: [f32; 2],
    stolen: [f32; 2],
    pitch: f64,
    gain: f32,
    wheel: f32,
    blend: f32,
    smoothing: f32,
}

impl Percussion {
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
            space,
            active: [None; VOICES],
            keyswitches: [None; 16],
            sequence: [0; SOURCE_COUNT],
            serial: 0,
            low: [0.; 2],
            stolen: [0.; 2],
            pitch: settings.tune,
            gain: settings.gain,
            wheel: settings.wheel,
            blend: settings.blend,
            smoothing: 1. - (-1. / (rate * 0.012)).exp(),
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
        self.keyswitches.fill(None);
        self.sequence.fill(0);
        self.serial = 0;
        self.space.reset();
        self.low = [0.; 2];
        self.stolen = [0.; 2];
        self.pitch = self.settings.tune;
        self.gain = self.settings.gain;
        self.wheel = self.settings.wheel;
        self.blend = self.settings.blend;
    }

    pub fn load_patch(&mut self, patch: Patch) {
        self.patch = patch;
        self.refresh();
        self.reset();
    }

    pub fn parameter(&mut self, id: usize, value: f32) {
        if self.patch.apply(id, value) {
            if [P::Program, P::Articulation, P::Layout]
                .map(|p| p as usize)
                .contains(&id)
            {
                self.keyswitches.fill(None);
            }
            self.refresh();
        }
    }

    fn refresh(&mut self) {
        self.settings = Settings::new(self.patch, self.rate);
        self.space.decay(self.patch.plain(P::Decay));
    }

    fn live(&self) -> Performance {
        Performance {
            rate: self.rate,
            pitch: self.pitch,
            wheel: self.wheel,
            blend: self.blend,
        }
    }

    fn part(&mut self, note: Note, sound: Sound, art: Articulation, offset: f32) -> Option<Part> {
        let gesture = Gesture::new(sound, art, self.settings.rise);
        let take = next_take(&mut self.sequence, gesture.source);
        Part::new(&self.bank, gesture, note, offset, self.live(), take)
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
            self.keyswitches[channel as usize] = Some(art);
            return;
        }
        let settings = self.settings;
        let Some(pad) = settings.layout.pad(pitch as u8, settings.primary) else {
            return;
        };
        let override_art = self.keyswitches[channel as usize].unwrap_or(settings.art);
        let art = if override_art == Articulation::Auto {
            pad.1
        } else {
            override_art
        };
        self.serial = self.serial.wrapping_add(1);
        let note = Note {
            pitch: pitch as u8,
            channel,
            id,
            velocity: (0.65 + settings.velocity * (velocity.min(1.) - 0.65)).clamp(0.02, 1.),
            tuning: (tuning * 0.01).clamp(-2., 2.),
            serial: self.serial,
        };
        let a = self.part(note, pad.0, art, 0.);
        let b = if settings.blend > 0. && (pad.0 != settings.layer || settings.interval != 0.) {
            self.part(note, settings.layer, art, settings.interval)
        } else {
            None
        };
        if a.is_none() && b.is_none() {
            return;
        }
        let cymbal = pad.0.cymbal() || (b.is_some() && settings.layer.cymbal());
        if cymbal && art == Articulation::Damped {
            for voice in self
                .active
                .iter_mut()
                .flatten()
                .filter(|voice| voice.cymbal && voice.note.channel == channel)
            {
                voice.gate = Gate::Choke;
            }
        }
        let gate = if settings.tail == Tail::Gate
            || [a, b]
                .into_iter()
                .flatten()
                .any(|part| part.gesture.sustained())
        {
            Gate::Held
        } else {
            Gate::Ring
        };
        let slot = self
            .active
            .iter_mut()
            .min_by_key(|voice| voice.map(Voice::priority))
            .unwrap();
        if let Some(old) = slot {
            for (tail, last) in self.stolen.iter_mut().zip(old.last) {
                *tail += last;
            }
        }
        *slot = Some(Voice {
            note,
            parts: [a, b],
            layered: b.is_some(),
            cymbal,
            gate,
            age: 0,
            level: 0.09 + 0.91 * note.velocity.powf(1.15),
            release: 1.,
            last: [0.; 2],
        });
    }

    pub fn note_off(&mut self, pitch: i16, channel: i16, id: i32) {
        let released = self
            .active
            .iter_mut()
            .flatten()
            .filter(|voice| {
                voice.gate == Gate::Held
                    && voice.note.channel == channel
                    && i16::from(voice.note.pitch) == pitch
                    && (id < 0 || voice.note.id == id)
            })
            .min_by_key(|voice| voice.note.serial);
        if let Some(voice) = released {
            voice.gate = if self.settings.pedal {
                Gate::Pedal
            } else {
                Gate::Release
            };
        }
    }

    pub fn sample(&mut self) -> [f32; 2] {
        let settings = self.settings;
        self.pitch += (settings.tune - self.pitch) * f64::from(self.smoothing);
        self.gain += (settings.gain - self.gain) * self.smoothing;
        self.wheel += (settings.wheel - self.wheel) * self.smoothing;
        self.blend += (settings.blend - self.blend) * self.smoothing;
        let live = self.live();
        let mut result = self.stolen;
        for tail in &mut self.stolen {
            *tail = if tail.abs() < 1e-7 {
                0.
            } else {
                *tail * (1. - self.smoothing)
            };
        }
        for voice in &mut self.active {
            if let Some(signal) = voice
                .as_mut()
                .and_then(|v| v.next(&self.bank, settings, live, &mut self.sequence))
            {
                result[0] += signal[0];
                result[1] += signal[1];
            } else {
                *voice = None;
            }
        }
        for (value, low) in result.iter_mut().zip(&mut self.low) {
            *low += (*value - *low) * settings.low_pass;
            if low.abs() < 1e-13 {
                *low = 0.;
            }
            *value += (*value - *low) * settings.tone;
        }
        let [left, right] = self
            .space
            .process(result, settings.room, settings.echo, settings.time);
        let center = (left + right) * 0.5;
        let side = (left - right) * settings.width * 0.5;
        [(center + side) * self.gain, (center - side) * self.gain].map(soft_peak)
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
