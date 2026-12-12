use crate::{
    bank::{Bank, Mapping, RATE, Sample},
    effects::Space,
    patch::{P, PRESETS, Patch},
};
use std::{io, sync::Arc};

#[derive(Clone, Copy)]
struct Trigger {
    key: i16,
    channel: i16,
    id: i32,
    velocity: f32,
}
#[derive(Clone, Copy)]
struct Playback {
    source: Sample,
    trigger: Trigger,
    origin: usize,
    steps: usize,
    index: usize,
    order: usize,
    phase: f64,
    single: bool,
    reverse: bool,
}
#[derive(Clone, Copy)]
struct Settings {
    tick: f64,
    pitch: f64,
    sliced: bool,
    swing: f64,
    gate: f64,
    repeat: usize,
    drive: f32,
    tone: f32,
    width: f32,
    volume: f32,
    room: f32,
    echo: f32,
}
impl Settings {
    fn from(p: Patch, tempo: Option<f64>, rate: f64) -> Self {
        let plain = |id| p.plain(id);
        let source = PRESETS[plain(P::Program) as usize].bpm;
        let bpm = if plain(P::Clock) == 2. {
            source
        } else {
            tempo.unwrap_or(source)
        };
        let factor = [0.5, 1., 2.][plain(P::Speed) as usize];
        let cents = plain(P::Tune) + 2. * (p.unit(P::Bend) - 8192. / 16383.) * 2.;
        Self {
            tick: bpm * factor / (15. * rate),
            pitch: 2f64.powf(f64::from(cents) / 12.),
            sliced: plain(P::Clock) == 1.,
            swing: f64::from(plain(P::Swing)) * 0.005,
            gate: f64::from(plain(P::Gate)) * 0.01,
            repeat: [1, 2, 3, 4, 8][plain(P::Repeat) as usize],
            drive: p.unit(P::Drive) * 3.,
            tone: plain(P::Tone) * 0.01,
            width: plain(P::Width) * 0.01,
            volume: 10f32.powf(plain(P::Output) / 20.) * p.unit(P::Expression),
            room: plain(P::Room) * 0.01,
            echo: p.unit(P::Wheel) * 0.52,
        }
    }
}

// Precompute fractional delays for accelerated playback. Filtering before
// decimation reduces folded cymbal energy when the project runs faster.
const TAPS: usize = 24;
const PHASES: usize = 64;
const BANDS: usize = 32;
type Kernel = [f32; TAPS];
fn filters() -> &'static [Kernel] {
    static TABLE: std::sync::OnceLock<Vec<Kernel>> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| {
        (0..BANDS * PHASES)
            .map(|n| {
                let cutoff = (n / PHASES + 1) as f64 / BANDS as f64;
                let frac = (n % PHASES) as f64 / PHASES as f64;
                let mut taps: Kernel = std::array::from_fn(|i| {
                    let x = std::f64::consts::PI * (i as f64 - 11. - frac);
                    let sinc = if x.abs() < 1e-10 {
                        cutoff
                    } else {
                        (cutoff * x).sin() / x
                    };
                    (sinc * (0.5 + 0.5 * (x / 12.).cos())) as f32
                });
                let sum: f32 = taps.iter().sum();
                for k in &mut taps {
                    *k /= sum;
                }
                taps
            })
            .collect()
    })
}

pub struct Breaks {
    filters: &'static [Kernel],
    pub patch: Patch,
    bank: Arc<Bank>,
    rate: f64,
    tempo: Option<f64>,
    settings: Settings,
    player: Option<Playback>,
    overlays: [Option<Playback>; 4],
    next: usize,
    space: Space,
    low: [f32; 2],
    tail: [f32; 2],
    last: [f32; 2],
    filter: f32,
}
impl Breaks {
    pub const NEEDS_TEMPO: bool = true;
    pub fn new(bank: Arc<Bank>, rate: f32) -> Self {
        let patch = Patch::from_program(0);
        let mut space = Space::new(rate);
        space.decay(830.);
        Self {
            filters: filters(),
            bank,
            rate: rate.into(),
            patch,
            tempo: None,
            settings: Settings::from(patch, None, rate.into()),
            player: None,
            overlays: [None; 4],
            next: 0,
            space,
            low: [0.; 2],
            tail: [0.; 2],
            last: [0.; 2],
            filter: 1. - (-std::f32::consts::TAU * 1500. / rate).exp(),
        }
    }
    pub fn host_tempo(&mut self, tempo: Option<f64>) {
        let tempo = tempo
            .filter(|v| v.is_finite() && *v > 0.)
            .map(|v| v.clamp(10., 999.));
        if self.tempo != tempo {
            self.tempo = tempo;
            self.refresh();
        }
    }
    fn refresh(&mut self) {
        self.settings = Settings::from(self.patch, self.tempo, self.rate);
    }
    pub fn reset(&mut self) {
        self.player = None;
        self.overlays.fill(None);
        self.next = 0;
        self.low = [0.; 2];
        self.last = [0.; 2];
        self.tail = [0.; 2];
        self.space.reset();
        self.patch.0[P::Hit as usize] = 0.;
    }
    pub fn prepare(&mut self, rate: f32) -> io::Result<()> {
        if !(8000. ..=384000.).contains(&rate) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let patch = self.patch;
        *self = Self::new(self.bank.clone(), rate);
        self.load_patch(patch);
        Ok(())
    }
    pub fn load_patch(&mut self, p: Patch) {
        self.patch = p;
        self.reset();
        self.refresh();
    }
    pub fn parameter(&mut self, id: usize, value: f32) {
        if !self.patch.apply(id, value) {
            return;
        }
        if id == P::Order as usize
            && let Some(v) = &mut self.player
            && v.trigger.key <= 60
        {
            v.order = self.patch.plain(P::Order) as usize;
        }
        if id == P::Program as usize {
            self.reset();
        }
        if id == P::Hit as usize {
            let pad = self.patch.plain(P::Hit) as i16;
            if pad == 17 {
                self.note_on(60, -1, -2, 0.92, 0.);
            } else if pad == 0 {
                self.note_off(60, -1, -2);
            } else {
                self.note_on(35 + pad, 0, -1, 0.93, 0.);
            }
        } else {
            self.refresh();
        }
    }
    pub fn note_on(&mut self, key: i16, channel: i16, id: i32, velocity: f32, _cents: f32) {
        if !velocity.is_finite() {
            return;
        }
        if velocity <= 0. {
            self.note_off(key, channel, id);
            return;
        }
        let program = self.patch.plain(P::Program) as usize;
        let preset = &PRESETS[program];
        let Some(source) = self.bank.select(program + 1, 60, 100, 0, Mapping::Extended) else {
            return;
        };
        let single = matches!(key,36..=51|72..=87);
        let origin = match key {
            36..=51 => preset.pads[(key - 36) as usize],
            72..=87 => preset.pads[(key - 72) as usize],
            24..=27 => (key as usize - 24) % preset.bars * 16,
            60..=65 => self.patch.plain(P::Bar) as usize % preset.bars * 16,
            _ => return,
        };
        let order = if key > 60 && key <= 65 {
            (key - 60) as usize
        } else {
            self.patch.plain(P::Order) as usize
        };
        let voice = Playback {
            source,
            trigger: Trigger {
                key,
                channel,
                id,
                velocity: velocity.min(1.),
            },
            origin,
            steps: 16 * preset.bars,
            index: 0,
            order,
            phase: 0.,
            single,
            reverse: key >= 72,
        };
        if single {
            self.overlays[self.next] = Some(voice);
            self.next = (self.next + 1) % self.overlays.len();
        } else {
            self.tail = self.last;
            self.player = Some(voice);
        }
    }
    pub fn note_off(&mut self, key: i16, channel: i16, id: i32) {
        if let Some(v) = self.player
            && v.trigger.key == key
            && v.trigger.channel == channel
            && (id < 0 || id == v.trigger.id)
        {
            self.player = None;
            self.tail = self.last;
            self.last = [0.; 2];
        }
    }
    pub fn sample(&mut self) -> [f32; 2] {
        let s = self.settings;
        let mut mix = self.tail;
        self.tail = self
            .tail
            .map(|x| if x.abs() < 1e-8 { 0. } else { x * 0.96 });
        if let Some(v) = &mut self.player {
            self.last = v.render(&self.bank, s, self.rate, self.filters);
            for (a, b) in mix.iter_mut().zip(self.last) {
                *a += b;
            }
        }
        for slot in &mut self.overlays {
            if let Some(v) = slot {
                for (a, b) in mix
                    .iter_mut()
                    .zip(v.render(&self.bank, s, self.rate, self.filters))
                {
                    *a += b;
                }
                if v.index != 0 {
                    *slot = None;
                }
            }
        }
        for (x, low) in mix.iter_mut().zip(&mut self.low) {
            *low += self.filter * (*x - *low);
            *x += s.tone * (*x - *low);
            if s.drive > 0. {
                *x = (*x * (1. + s.drive)).tanh() / (1. + 0.3 * s.drive);
            }
        }
        let [l, r] = self.space.process(
            mix,
            s.room,
            s.echo,
            (0.375 / (s.tick * self.rate) * 1000. * 4.).clamp(45., 1100.) as f32,
        );
        let mid = (l + r) * 0.5;
        let side = (l - r) * 0.5 * s.width;
        [mid + side, mid - side].map(|x| {
            let v = x * s.volume;
            let a = (v.abs() - 0.85).max(0.);
            if a > 0. {
                (0.85 + a / (1. + a / 0.145)).copysign(v)
            } else {
                v
            }
        })
    }
}
impl Playback {
    fn render(&mut self, bank: &Bank, s: Settings, rate: f64, filters: &[Kernel]) -> [f32; 2] {
        let n = self.index % 16;
        let duration = if self.single {
            1.
        } else if n.is_multiple_of(2) {
            1. + s.swing
        } else {
            1. - s.swing
        };
        let t = self.phase / duration;
        let mode = if self.single { 0 } else { self.order };
        let step = match mode {
            1 => [0, 1, 6, 7, 4, 5, 2, 3, 10, 11, 8, 9, 12, 13, 14, 15][n],
            2 => [0, 6, 2, 3, 4, 4, 10, 7, 0, 9, 10, 2, 12, 15, 6, 14][n],
            4 => 15 - n,
            5 => [0, 1, 10, 7, 4, 12, 5, 3, 8, 6, 2, 11, 12, 4, 9, 0][n],
            _ => n,
        };
        let repeats = match (mode, n) {
            (3, 7 | 15) | (5, 14) => 4,
            (3, 3 | 11) | (5, 5 | 9 | 15) => 2,
            _ => s.repeat,
        };
        let local = (t * repeats as f64).fract();
        let length = self.source.frames as f64 / self.steps as f64;
        let index = (self.origin + self.index - n + step) % self.steps;
        let reverse = self.reverse || mode == 4 || mode == 5 && matches!(n, 3 | 7 | 13);
        let ratio = if s.sliced {
            RATE * duration / (s.tick * rate * length)
        } else {
            1.
        };
        let fraction = local * s.pitch * ratio / repeats as f64;
        let continuous = !self.single
            && mode == 0
            && !reverse
            && repeats == 1
            && s.gate >= 1.
            && (s.pitch * ratio - 1.).abs() < 1e-6;
        let mut out = [0.; 2];
        if local < s.gate && fraction < 1. {
            let mut pos = length * (index as f64 + if reverse { 1. - fraction } else { fraction });
            if reverse {
                pos = (pos - 1.).max(0.);
            }
            let fade = if continuous {
                1.
            } else {
                let remaining =
                    (s.gate - local).min((1. - fraction) * repeats as f64 / (ratio * s.pitch));
                let frames = duration / (s.tick * repeats as f64);
                (local * frames / (rate * 0.00035))
                    .min(remaining * frames / (rate * 0.0016))
                    .clamp(0., 1.) as f32
            };
            let speed = length * s.pitch * ratio * s.tick / duration;
            if speed > 1.035 {
                let band = ((BANDS as f64 / speed) as usize).saturating_sub(1);
                let phase = (pos.fract() * PHASES as f64) as usize;
                for (i, k) in filters[band * PHASES + phase].iter().enumerate() {
                    let mut at = pos.floor() + i as f64 - 11.;
                    if let Some(sample) = bank.play(self.source, &mut at, 0.) {
                        out[0] += k * sample[0];
                        out[1] += k * sample[1];
                    }
                }
            } else {
                out = bank.play(self.source, &mut pos, 0.).unwrap_or_default();
            }
            out = out.map(|x| x * self.trigger.velocity * fade);
        }
        self.phase += s.tick;
        if self.phase >= duration - 1e-11 {
            self.phase = (self.phase - duration).max(0.);
            self.index = (self.index + 1) % self.steps;
        }
        out
    }
}
