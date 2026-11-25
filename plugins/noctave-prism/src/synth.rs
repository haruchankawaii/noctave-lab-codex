use std::{
    f32::consts::{PI, TAU},
    sync::OnceLock,
};

use crate::{
    params::{P, Patch, ROUTES},
    presets::factory,
};

const POLYPHONY: usize = 20;
const MAX_UNISON: usize = 7;
const WAVE_SIZE: usize = 1024;
const MORPH_FRAMES: usize = 9;
const MAX_MIP: usize = 7;
const MIPS: usize = MAX_MIP + 1;
const WAVE_COUNT: usize = 8;
const CONTROL_INTERVAL: usize = 12;
const NOTE_SEED: u32 = 0x106b_fb91;

struct Bank {
    tables: Vec<f32>,
}

fn bank() -> &'static Bank {
    static BANK: OnceLock<Bank> = OnceLock::new();
    BANK.get_or_init(Bank::build)
}

impl Bank {
    fn offset(wave: usize, frame: usize, mip: usize) -> usize {
        ((wave * MORPH_FRAMES + frame) * MIPS + mip) * WAVE_SIZE
    }

    fn build() -> Self {
        let mut tables = vec![0.0; WAVE_COUNT * MORPH_FRAMES * MIPS * WAVE_SIZE];
        let sine =
            std::array::from_fn::<_, WAVE_SIZE, _>(|i| (TAU * i as f32 / WAVE_SIZE as f32).sin());
        let cosine =
            std::array::from_fn::<_, WAVE_SIZE, _>(|i| sine[(i + WAVE_SIZE / 4) & (WAVE_SIZE - 1)]);
        for wave in 0..WAVE_COUNT {
            for frame in 0..MORPH_FRAMES {
                let position = frame as f32 / (MORPH_FRAMES - 1) as f32;
                let mut sum = [0.0; WAVE_SIZE];
                for harmonic in 1..=1_usize << MAX_MIP {
                    let (amplitude, phase) = partial(wave, harmonic, position);
                    let (sin, cos) = phase.sin_cos();
                    let (even, odd) = (amplitude * cos, amplitude * sin);
                    for (index, sample) in sum.iter_mut().enumerate() {
                        let bin = (index * harmonic) & (WAVE_SIZE - 1);
                        *sample += even * sine[bin] + odd * cosine[bin];
                    }
                    if harmonic.is_power_of_two() {
                        let start = Self::offset(wave, frame, harmonic.ilog2() as usize);
                        tables[start..start + WAVE_SIZE].copy_from_slice(&sum);
                    }
                }
                let peak = sum
                    .iter()
                    .map(|sample| sample.abs())
                    .fold(0.0, f32::max)
                    .max(0.35);
                for sample in &mut tables[Self::offset(wave, frame, 0)..][..MIPS * WAVE_SIZE] {
                    *sample /= peak;
                }
            }
        }
        Self { tables }
    }

    #[inline]
    fn sample(&self, wave: usize, morph: Morph, mip: Mip, phase: f32) -> f32 {
        let position = phase.rem_euclid(1.0) * WAVE_SIZE as f32;
        let index = (position as usize).min(WAVE_SIZE - 1);
        let fraction = position - index as f32;
        let next = (index + 1) & (WAVE_SIZE - 1);
        let lookup = |frame, level| {
            let first = Self::offset(wave, frame, level);
            mix(
                self.tables[first + index],
                self.tables[first + next],
                fraction,
            )
        };
        let bottom = mix(
            lookup(morph.frame, mip.low),
            lookup(morph.frame, mip.high),
            mip.blend,
        );
        let top = mix(
            lookup(morph.next, mip.low),
            lookup(morph.next, mip.high),
            mip.blend,
        );
        mix(bottom, top, morph.blend)
    }
}

fn partial(wave: usize, harmonic: usize, position: f32) -> (f32, f32) {
    let h = harmonic as f32;
    let odd = harmonic % 2 == 1;
    let gaussian = |center: f32, width: f32| (-0.5 * ((h - center) / width).powi(2)).exp();
    let fundamental = if harmonic == 1 { 1.0 } else { 0.0 };
    match wave {
        0 => (mix(fundamental, 1.0 / h, position), 0.0),
        1 => (
            if odd {
                mix(1.0 / (h * h), 1.0 / h, position)
            } else {
                position * 0.08 / h
            },
            if harmonic % 4 == 3 { PI } else { 0.0 },
        ),
        2 => (
            fundamental * 0.56
                + (0.36 * gaussian(2.0 + 9.0 * position, 1.1 + position)
                    + 0.29 * gaussian(10.0 + 16.0 * position, 3.7))
                    / h.sqrt(),
            h * 0.24,
        ),
        3 => (
            fundamental * 0.5
                + (0.52 * gaussian(3.0 + position * 10.0, 2.0)
                    + 0.41 * gaussian(15.0 + 17.0 * position, 4.5))
                    / h.sqrt(),
            (h * h * 0.71).sin() * PI,
        ),
        4 => (
            fundamental * 0.8 + 0.38 * gaussian(19.0 + 24.0 * position, 7.4) / h.sqrt(),
            h * h * 0.37,
        ),
        5 => (
            (0.55 + 0.45 * (h * (0.3 + 1.65 * position)).cos()) / h.powf(0.84),
            h * 0.14,
        ),
        6 => (
            if odd {
                (1.0 + 0.44 * (h * (position + 0.12)).cos()) / h.powf(0.83)
            } else {
                position * gaussian(5.0, 3.0) * 0.19 / h.sqrt()
            },
            h * 0.21,
        ),
        _ => (
            fundamental * 0.53
                + (0.7 * gaussian(5.0 + 17.0 * position, 2.5)
                    + 0.38 * (h * (2.0 + position)).sin().abs())
                    / h.powf(0.72),
            h * h * (0.07 + position * 0.13),
        ),
    }
}

#[inline]
fn mix(a: f32, b: f32, amount: f32) -> f32 {
    a + (b - a) * amount
}

#[derive(Clone, Copy, Default)]
struct Morph {
    frame: usize,
    next: usize,
    blend: f32,
}

impl Morph {
    fn new(value: f32) -> Self {
        let index = value.clamp(0.0, 1.0) * (MORPH_FRAMES - 1) as f32;
        let frame = index as usize;
        Self {
            frame,
            next: (frame + 1).min(MORPH_FRAMES - 1),
            blend: index.fract(),
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Mip {
    low: usize,
    high: usize,
    blend: f32,
}

impl Mip {
    fn new(rate: f32, frequency: f32) -> Self {
        // Turn over to the next richer level only after its highest harmonic
        // fits. Reserve headroom for interpolation, detune and phase warping.
        let budget = (0.44 * rate / frequency.max(1.0))
            .log2()
            .clamp(0.0, (MIPS) as f32);
        let high = (budget as usize).min(MAX_MIP);
        Self {
            low: high.saturating_sub(1),
            high,
            blend: (budget - high as f32).min(1.0),
        }
    }
}

#[cfg(windows)]
pub(crate) fn display_wave(wave: usize, position: f32, phase: f32) -> f32 {
    bank().sample(
        wave.min(WAVE_COUNT - 1),
        Morph::new(position),
        Mip {
            low: MAX_MIP,
            high: MAX_MIP,
            blend: 1.0,
        },
        phase,
    )
}

#[derive(Clone, Copy, Default)]
struct Envelope {
    stage: u8,
    value: f32,
}

#[derive(Clone, Copy)]
struct EnvelopeShape {
    attack: f32,
    decay: f32,
    sustain: f32,
    release: f32,
}

impl EnvelopeShape {
    fn new(ms: [f32; 4], rate: f32) -> Self {
        let alpha = |ms: f32| 1.0 - (-5.0 / (ms * 0.001 * rate).max(1.0)).exp();
        Self {
            attack: 1.0 / (ms[0] * 0.001 * rate).max(1.0),
            decay: alpha(ms[1]),
            sustain: ms[2] * 0.01,
            release: alpha(ms[3]),
        }
    }
}

impl Envelope {
    fn start(&mut self) {
        *self = Self {
            stage: 1,
            value: 0.0,
        };
    }

    fn release(&mut self) {
        if self.stage != 0 {
            self.stage = 3;
        }
    }

    #[inline]
    fn sample(&mut self, shape: EnvelopeShape) -> f32 {
        match self.stage {
            1 => {
                self.value = (self.value + shape.attack).min(1.0);
                if self.value >= 1.0 {
                    self.stage = 2;
                }
            }
            2 => self.value += shape.decay * (shape.sustain - self.value),
            3 => {
                self.value -= shape.release * self.value;
                if self.value < 0.000_04 {
                    *self = Self::default();
                }
            }
            _ => {}
        }
        self.value
    }
}

#[derive(Clone, Copy, Default)]
struct Filter {
    band: f32,
    low: f32,
}

impl Filter {
    #[inline]
    fn sample(&mut self, input: f32, g: f32, damping: f32, mode: usize) -> f32 {
        let delta = input - self.low;
        let band = (self.band + g * delta) / (1.0 + g * (g + damping));
        let low = self.low + g * band;
        self.band = 2.0 * band - self.band;
        self.low = 2.0 * low - self.low;
        let high = input - damping * band - low;
        match mode {
            1 => band,
            2 => high,
            3 => low + high,
            _ => low,
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Voice {
    pitch: i16,
    channel: i16,
    note_id: i32,
    held: bool,
    sustained: bool,
    frequency: f32,
    velocity: f32,
    amp: Envelope,
    env: Envelope,
    phase: [[f32; MAX_UNISON]; 2],
    advance: [[f32; MAX_UNISON]; 2],
    sub_phase: f32,
    sub_advance: f32,
    morph: [Morph; 2],
    mip: [Mip; 2],
    brightness: [f32; 2],
    filter: [Filter; 2],
    cutoff: f32,
    pan: f32,
    warp: f32,
    level: f32,
    noise: u32,
    last: [f32; 2],
    steal_tail: [f32; 2],
}

#[derive(Clone, Copy)]
struct Controls {
    table: [usize; 2],
    morph: [f32; 2],
    level: [f32; 2],
    tuning: [f32; 2],
    unison: usize,
    detune: [f32; MAX_UNISON],
    spread: [[f32; 2]; MAX_UNISON],
    sub: f32,
    noise: f32,
    warp_mode: usize,
    warp: f32,
    filter: usize,
    cutoff: f32,
    resonance: f32,
    drive: f32,
    amp: EnvelopeShape,
    env: EnvelopeShape,
    lfo_freq: [f32; 2],
    lfo_shape: [usize; 2],
    lfo_clock: [usize; 2],
    macros: [f32; 2],
    routes: [(usize, usize, f32); ROUTES.len()],
    chorus: f32,
    delay: f32,
    division: usize,
    feedback: f32,
    space: f32,
    room: f32,
    output: f32,
    bend: f32,
    wheel: f32,
    pedal: bool,
}

impl Controls {
    fn new(patch: Patch, rate: f32) -> Self {
        let value = |p| patch.get(p);
        let unit = |p| patch.unit(p);
        let index = |p| value(p) as usize;
        let unison = index(P::Unison);
        let width = unit(P::Width);
        let detune = value(P::Detune) / 1200.0;
        let spread_pos = |i: usize| {
            if unison == 1 {
                0.0
            } else {
                i as f32 / (unison - 1) as f32 * 2.0 - 1.0
            }
        };
        let norm = 0.80 / (unison as f32).sqrt();
        let env = |a, d, s, r| EnvelopeShape::new([value(a), value(d), value(s), value(r)], rate);
        Self {
            table: [index(P::TableA), index(P::TableB)],
            morph: [unit(P::MorphA), unit(P::MorphB)],
            level: [unit(P::LevelA), unit(P::LevelB)],
            tuning: [
                (value(P::SemiA) / 12.0 + value(P::FineA) / 1200.0).exp2(),
                (value(P::SemiB) / 12.0 + value(P::FineB) / 1200.0).exp2(),
            ],
            unison,
            detune: std::array::from_fn(|i| (spread_pos(i) * detune).exp2()),
            spread: std::array::from_fn(|i| {
                let pos = spread_pos(i) * width;
                [
                    (1.0 - pos).max(0.0).sqrt() * norm,
                    (1.0 + pos).max(0.0).sqrt() * norm,
                ]
            }),
            sub: unit(P::Sub),
            noise: unit(P::Noise),
            warp_mode: index(P::Warp),
            warp: unit(P::WarpAmount),
            filter: index(P::Filter),
            cutoff: value(P::Cutoff),
            resonance: 1.92 - 1.74 * unit(P::Resonance),
            drive: db_gain(value(P::FilterDrive)),
            amp: env(P::Attack, P::Decay, P::Sustain, P::Release),
            env: env(P::ModAttack, P::ModDecay, P::ModSustain, P::ModRelease),
            lfo_freq: [value(P::Lfo1Rate), value(P::Lfo2Rate)],
            lfo_shape: [index(P::Lfo1Shape), index(P::Lfo2Shape)],
            lfo_clock: [index(P::Lfo1Clock), index(P::Lfo2Clock)],
            macros: [unit(P::Macro1), unit(P::Macro2)],
            routes: ROUTES.map(|[source, target, amount]| {
                (index(source), index(target), value(amount) * 0.01)
            }),
            chorus: unit(P::Chorus),
            delay: unit(P::Delay),
            division: index(P::DelayTime),
            feedback: value(P::Feedback) * 0.01,
            space: unit(P::Space),
            room: unit(P::Room),
            output: db_gain(value(P::Output)),
            bend: value(P::Bend),
            wheel: unit(P::Wheel),
            pedal: index(P::Pedal) != 0,
        }
    }
}

fn db_gain(db: f32) -> f32 {
    10.0_f32.powf(db * 0.05)
}

#[inline]
fn soft_clip(x: f32) -> f32 {
    x / (1.0 + x * x).sqrt()
}

#[inline]
fn noise(state: &mut u32) -> f32 {
    *state ^= *state << 13;
    *state ^= *state >> 17;
    *state ^= *state << 5;
    (*state >> 8) as f32 / 8_388_608.0 - 1.0
}

struct Ring {
    samples: Vec<[f32; 2]>,
    index: usize,
}

impl Ring {
    fn new(frames: usize) -> Self {
        Self {
            samples: vec![[0.0; 2]; frames.max(4)],
            index: 0,
        }
    }

    fn read(&self, delay: f32) -> [f32; 2] {
        let delay = delay.clamp(1.0, (self.samples.len() - 2) as f32);
        let length = self.samples.len();
        let i = (self.index + length - delay as usize) % length;
        let next = (i + length - 1) % length;
        std::array::from_fn(|ch| mix(self.samples[i][ch], self.samples[next][ch], delay.fract()))
    }

    fn write(&mut self, sample: [f32; 2]) {
        self.samples[self.index] = sample;
        self.index = (self.index + 1) % self.samples.len();
    }

    fn reset(&mut self) {
        self.samples.fill([0.0; 2]);
        self.index = 0;
    }
}

struct Fx {
    chorus: Ring,
    delay: Ring,
    space: [Ring; 4],
    delay_low: [f32; 2],
    space_low: [f32; 4],
    chorus_phase: f32,
    delay_frames: f32,
}

impl Fx {
    fn new(rate: f32) -> Self {
        Self {
            chorus: Ring::new((rate * 0.042) as usize),
            delay: Ring::new((rate * 6.2) as usize),
            space: [0.0317, 0.0371, 0.0437, 0.0531].map(|time| Ring::new((rate * time) as usize)),
            delay_low: [0.0; 2],
            space_low: [0.0; 4],
            chorus_phase: 0.0,
            delay_frames: rate * 0.375,
        }
    }

    fn reset(&mut self) {
        self.chorus.reset();
        self.delay.reset();
        self.space.iter_mut().for_each(Ring::reset);
        self.delay_low = [0.0; 2];
        self.space_low = [0.0; 4];
        self.chorus_phase = 0.0;
    }

    fn sample(&mut self, input: [f32; 2], rate: f32, beat: f32, control: Controls) -> [f32; 2] {
        let phase = self.chorus_phase * TAU;
        self.chorus_phase = (self.chorus_phase + 0.31 / rate).fract();
        let chorus_left = self.chorus.read((0.016 + 0.0037 * phase.sin()) * rate)[0];
        let chorus_right = self.chorus.read((0.021 + 0.0044 * phase.cos()) * rate)[1];
        self.chorus.write(input);
        let stereo = [
            input[0] + chorus_left * control.chorus * 0.55,
            input[1] + chorus_right * control.chorus * 0.55,
        ];
        let wanted = [0.25, 0.5, 0.75, 1.0, 2.0][control.division] * beat * rate;
        self.delay_frames += (wanted - self.delay_frames) * (18.0 / rate);
        let delay = self.delay.read(self.delay_frames);
        for (current, delayed) in self.delay_low.iter_mut().zip(delay) {
            *current += 0.13 * (delayed - *current);
        }
        self.delay.write([
            stereo[0] + self.delay_low[1] * control.feedback,
            stereo[1] + self.delay_low[0] * control.feedback,
        ]);
        let echo = std::array::from_fn::<_, 2, _>(|i| stereo[i] + delay[i] * control.delay * 0.66);
        let mut a = [0.0; 4];
        for (i, line) in self.space.iter().enumerate() {
            let delayed = line.samples[line.index][0];
            self.space_low[i] += (0.23 - 0.11 * control.room) * (delayed - self.space_low[i]);
            a[i] = self.space_low[i];
        }
        let feedback = [
            a[0] + a[1] + a[2] + a[3],
            a[0] - a[1] + a[2] - a[3],
            a[0] + a[1] - a[2] - a[3],
            a[0] - a[1] - a[2] + a[3],
        ];
        let room = (0.42 + 0.51 * control.room) * 0.5;
        for (i, line) in self.space.iter_mut().enumerate() {
            let injection = if i == 3 { -echo[1] } else { echo[i & 1] };
            line.write([injection * 0.26 + feedback[i] * room, 0.0]);
        }
        let room_left = (a[0] + a[1] - a[3]) * control.space * 0.55;
        let room_right = (a[2] + a[3] - a[0]) * control.space * 0.55;
        [
            soft_clip((echo[0] + room_left) * control.output),
            soft_clip((echo[1] + room_right) * control.output),
        ]
    }
}

pub(crate) struct Engine {
    pub patch: Patch,
    rate: f32,
    beat_seconds: f32,
    bar_beats: f32,
    voices: [Voice; POLYPHONY],
    control: Controls,
    wavetable: &'static Bank,
    control_tick: usize,
    lfo: [f32; 2],
    seed: u32,
    fx: Fx,
}

impl Engine {
    pub fn new(rate: f32) -> Self {
        let patch = factory()[0].patch;
        Self {
            patch,
            rate,
            beat_seconds: 0.5,
            bar_beats: 4.0,
            voices: [Voice::default(); POLYPHONY],
            control: Controls::new(patch, rate),
            wavetable: bank(),
            control_tick: 0,
            lfo: [0.0, 0.0],
            seed: NOTE_SEED,
            fx: Fx::new(rate),
        }
    }

    pub fn prepare(&mut self, rate: f32) {
        let patch = self.patch;
        *self = Self::new(rate);
        self.set_patch(patch);
    }

    pub fn reset(&mut self) {
        self.voices.fill(Voice::default());
        self.lfo = [0.0; 2];
        self.control_tick = 0;
        self.seed = NOTE_SEED;
        self.fx.reset();
        self.fx.delay_frames =
            [0.25, 0.5, 0.75, 1.0, 2.0][self.control.division] * self.beat_seconds * self.rate;
    }

    pub fn transport(&mut self, bpm: f32, meter: (i32, i32)) {
        self.beat_seconds = 60.0 / bpm.clamp(20.0, 400.0);
        self.bar_beats = meter.0.clamp(1, 32) as f32 * 4.0 / meter.1.clamp(1, 32) as f32;
    }

    pub fn set_param(&mut self, id: usize, value: f32) {
        if id == P::Program as usize && value.is_finite() {
            let index = (value.clamp(0., 1.) * (factory().len() - 1) as f32).round() as usize;
            self.set_patch(factory()[index].patch);
        } else if self.patch.set_normalized(id, value) {
            self.refresh();
        }
    }

    pub fn set_patch(&mut self, patch: Patch) {
        self.patch = patch;
        self.refresh();
    }

    fn refresh(&mut self) {
        let old_pedal = self.control.pedal;
        self.control = Controls::new(self.patch, self.rate);
        self.control_tick = 0;
        if old_pedal && !self.control.pedal {
            for voice in &mut self.voices {
                if voice.sustained && !voice.held {
                    voice.sustained = false;
                    voice.amp.release();
                    voice.env.release();
                }
            }
        }
    }

    pub fn note_on(&mut self, pitch: i16, channel: i16, note_id: i32, velocity: f32, tuning: f32) {
        if !(0..=127).contains(&pitch) || !velocity.is_finite() || !tuning.is_finite() {
            return;
        }
        if velocity <= 0.0 {
            self.note_off(pitch, channel, note_id);
            return;
        }
        let slot = self
            .voices
            .iter()
            .position(|voice| voice.amp.stage == 0)
            .or_else(|| {
                self.voices
                    .iter()
                    .enumerate()
                    .min_by(|(_, a), (_, b)| {
                        (a.amp.value * a.velocity).total_cmp(&(b.amp.value * b.velocity))
                    })
                    .map(|(i, _)| i)
            })
            .unwrap_or(0);
        let tail = self.voices[slot].last;
        noise(&mut self.seed);
        let mut voice = Voice {
            pitch,
            channel,
            note_id,
            held: true,
            frequency: 440.0
                * ((f32::from(pitch) - 69.0 + tuning.clamp(-100.0, 100.0) * 0.01) / 12.0).exp2(),
            velocity: velocity.clamp(0.0, 1.0).powf(0.68),
            noise: self.seed,
            steal_tail: tail,
            ..Voice::default()
        };
        // Keep the center voice phase aligned. The other copies start offset
        // so wide presets do not begin with a loud coherent stack.
        for phases in &mut voice.phase {
            for (i, phase) in phases.iter_mut().enumerate() {
                *phase = if i == self.control.unison / 2 {
                    0.0
                } else {
                    (noise(&mut self.seed) + 1.0) * 0.5
                };
            }
        }
        voice.amp.start();
        voice.env.start();
        self.voices[slot] = voice;
        self.control_tick = 0;
    }

    pub fn note_off(&mut self, pitch: i16, channel: i16, note_id: i32) {
        let prior = self.voices.iter_mut().find(|voice| {
            voice.held
                && voice.channel == channel
                && if note_id >= 0 {
                    voice.note_id == note_id
                } else {
                    voice.pitch == pitch
                }
        });
        if let Some(voice) = prior {
            voice.held = false;
            voice.sustained = self.control.pedal;
            if !voice.sustained {
                voice.amp.release();
                voice.env.release();
            }
        }
    }

    #[inline]
    pub fn sample(&mut self) -> [f32; 2] {
        let control = self.control;
        let tick = self.control_tick == 0;
        self.control_tick = (self.control_tick + 1) % CONTROL_INTERVAL;
        let clock = [
            1.0,
            0.25,
            0.5,
            1.0,
            2.0,
            self.bar_beats,
            self.bar_beats * 2.0,
        ];
        let lfo_value = std::array::from_fn::<_, 2, _>(|i| {
            let phase = self.lfo[i];
            let frequency = if control.lfo_clock[i] == 0 {
                control.lfo_freq[i]
            } else {
                1.0 / (self.beat_seconds * clock[control.lfo_clock[i]])
            };
            self.lfo[i] = (phase + frequency / self.rate).fract();
            match control.lfo_shape[i] {
                1 => 1.0 - (phase * 2.0 - 1.0).abs() * 2.0,
                2 => phase * 2.0 - 1.0,
                3 => 1.0 - phase * 2.0,
                4 => {
                    if phase < 0.5 {
                        1.0
                    } else {
                        -1.0
                    }
                }
                5 => (phase * 4.0).floor() / 1.5 - 1.0,
                _ => (phase * TAU).sin(),
            }
        });
        let mut output = [0.0; 2];
        for voice in &mut self.voices {
            if voice.amp.stage == 0 {
                continue;
            }
            let env = voice.env.sample(control.env);
            let amp = voice.amp.sample(control.amp) * voice.velocity;
            if tick {
                let sources = [
                    0.0,
                    env,
                    lfo_value[0],
                    lfo_value[1],
                    voice.velocity,
                    control.wheel,
                    control.macros[0],
                    control.macros[1],
                ];
                let mut modulated = [0.0; 7];
                for (source, dest, depth) in control.routes {
                    modulated[dest] += sources[source] * depth;
                }
                let base =
                    voice.frequency * (control.bend / 12.0 + modulated[4].clamp(-1.0, 1.0)).exp2();
                let freq = control.tuning.map(|ratio| base * ratio);
                let warp = (control.warp + modulated[3]).clamp(0., 1.);
                for (osc, &frequency) in freq.iter().enumerate() {
                    voice.morph[osc] = Morph::new(control.morph[osc] + modulated[osc + 1] * 0.75);
                    voice.mip[osc] = Mip::new(self.rate, frequency * (1.04 + warp * 1.6));
                    voice.brightness[osc] = ((0.49 - frequency / self.rate) * 18.0).clamp(0., 1.);
                    for i in 0..control.unison {
                        voice.advance[osc][i] = frequency * control.detune[i] / self.rate;
                    }
                }
                voice.sub_advance = base * 0.5 / self.rate;
                voice.cutoff = (PI
                    * (control.cutoff * (modulated[0] * 4.0).exp2()).clamp(24.0, 0.43 * self.rate)
                    / self.rate)
                    .tan();
                voice.pan = modulated[5].clamp(-1.0, 1.0);
                voice.warp = warp;
                voice.level = (1.0 + modulated[6] * 0.88).clamp(0.0, 1.6);
            }
            let mut signal = [0.0; 2];
            for unison in 0..control.unison {
                let [a, b] = [voice.phase[0][unison], voice.phase[1][unison]];
                let wave_b =
                    self.wavetable
                        .sample(control.table[1], voice.morph[1], voice.mip[1], b)
                        * voice.brightness[1];
                let phase = match control.warp_mode {
                    1 => a + (a * TAU).sin() * voice.warp * 0.135,
                    2 => a + wave_b * voice.warp * 0.20,
                    _ => a,
                };
                let mut wave_a =
                    self.wavetable
                        .sample(control.table[0], voice.morph[0], voice.mip[0], phase)
                        * voice.brightness[0];
                if control.warp_mode == 3 {
                    wave_a = mix(wave_a, wave_a * wave_b, voice.warp);
                }
                let value = wave_a * control.level[0] + wave_b * control.level[1];
                signal[0] += value * control.spread[unison][0];
                signal[1] += value * control.spread[unison][1];
                voice.phase[0][unison] = (a + voice.advance[0][unison]).fract();
                voice.phase[1][unison] = (b + voice.advance[1][unison]).fract();
            }
            let sub = (voice.sub_phase * TAU).sin() * control.sub * 0.76;
            voice.sub_phase = (voice.sub_phase + voice.sub_advance).fract();
            let hiss = noise(&mut voice.noise) * control.noise * 0.28;
            let amp = amp * voice.level * 0.22;
            for (ch, sum) in output.iter_mut().enumerate() {
                let driven = soft_clip((signal[ch] + sub + hiss) * control.drive * 0.72);
                let filtered = voice.filter[ch].sample(
                    driven,
                    voice.cutoff,
                    control.resonance,
                    control.filter,
                );
                let pan = if ch == 0 {
                    1.0 - voice.pan
                } else {
                    1.0 + voice.pan
                };
                voice.last[ch] = filtered * amp * pan.sqrt() + voice.steal_tail[ch];
                voice.steal_tail[ch] *= 0.991;
                *sum += voice.last[ch];
            }
        }
        self.fx
            .sample(output, self.rate, self.beat_seconds, control)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn every_preset_synthesizes_a_distinct_stereo_phrase() {
        let mut engine = Engine::new(48_000.0);
        let mut fingerprints = HashSet::new();
        for preset in factory() {
            engine.reset();
            engine.set_patch(preset.patch);
            let pitch = if preset.category == 0 { 40 } else { 60 };
            engine.note_on(pitch, 0, 9, 0.82, 0.0);
            let mut peak = 0.0_f32;
            let mut features = [0.0_f32; 8];
            let mut previous = 0.0_f32;
            for i in 0..8_192 {
                if i == 6_000 {
                    engine.note_off(pitch, 0, 9);
                }
                let [l, r] = engine.sample();
                assert!(l.is_finite() && r.is_finite());
                peak = peak.max(l.abs()).max(r.abs());
                let at = i / 2048 * 2;
                features[at] += l * l + r * r;
                features[at + 1] += (l - previous).abs();
                previous = l;
            }
            assert!((0.001..1.0).contains(&peak), "{}: {peak}", preset.name);
            let fingerprint = features.map(|value| (value * 1_000.0).round() as u32);
            assert!(fingerprints.insert(fingerprint), "{}", preset.name);
        }
    }

    #[test]
    fn high_note_tables_drop_partials_above_nyquist() {
        let wave = bank();
        let sample = |i| {
            wave.sample(
                0,
                Morph::new(1.0),
                Mip::new(48_000.0, 7100.0),
                i as f32 / WAVE_SIZE as f32,
            )
        };
        let magnitude = |harmonic: f32| {
            (0..WAVE_SIZE)
                .map(|i| sample(i) * (i as f32 * TAU * harmonic / WAVE_SIZE as f32).sin())
                .sum::<f32>()
                .abs()
        };
        assert!(magnitude(1.0) > 50.0);
        assert!(magnitude(4.0) < 0.01);
    }
}
