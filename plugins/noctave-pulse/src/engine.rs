use crate::{
    bank::{Bank, Mapping, RATE, Sample},
    effects::Space,
    patch::{ELECTRONIC, LIVE_KITS, P, PRESETS, Patch},
};
use std::sync::Arc;

struct Hit {
    sample: Sample,
    pos: f64,
    speed: f64,
    delay: usize,
    group: usize,
    gain: [f32; 2],
    remaining: f32,
    fall: f32,
    key: i16,
    channel: i16,
    id: i32,
}
pub struct Pulse {
    bank: Arc<Bank>,
    rate: f32,
    pub patch: Patch,
    hits: Vec<Hit>,
    space: Space,
    low: [f32; 2],
    levels: [f32; 5],
    amp: f32,
    drive: f32,
    width: f32,
    bend: f64,
    tone: f32,
    seq: u32,
    takes: [usize; 128],
}

impl Pulse {
    pub fn new(bank: Arc<Bank>, rate: f32) -> Self {
        let mut synth = Self {
            bank,
            rate,
            patch: Patch::from_program(0),
            hits: Vec::with_capacity(64),
            space: Space::new(rate),
            low: [0.; 2],
            levels: [0.; 5],
            amp: 0.,
            drive: 0.,
            width: 0.,
            bend: 1.,
            tone: 0.,
            seq: 0,
            takes: [0; 128],
        };
        synth.update();
        synth
    }
    pub fn prepare(&mut self, rate: f32) -> Result<(), ()> {
        if !(8000.0..=384000.0).contains(&rate) {
            return Err(());
        }
        self.rate = rate;
        self.space = Space::new(rate);
        self.reset();
        self.update();
        Ok(())
    }
    pub fn reset(&mut self) {
        self.hits.clear();
        self.space.reset();
        self.low = [0.; 2];
        self.seq = 0;
        self.takes.fill(0);
        self.patch.0[P::Hit as usize] = 0.;
    }
    pub fn load_patch(&mut self, p: Patch) {
        self.reset();
        self.patch = p;
        self.update()
    }
    pub fn parameter(&mut self, id: usize, value: f32) {
        if !self.patch.apply(id, value) {
            return;
        }
        if id == P::Hit as usize {
            let pad = self.patch.plain(P::Hit).round() as i16;
            if pad > 0 {
                self.note_on(35 + pad, 0, -1, 0.9, 0.)
            }
        } else {
            self.update()
        }
    }
    fn update(&mut self) {
        let p = self.patch;
        self.levels = [P::Kick, P::Snare, P::Hats, P::Perc, P::Sub].map(|id| p.plain(id) * 0.01);
        self.amp = 10f32.powf(p.plain(P::Output) / 20.) * p.unit(P::Expression);
        self.drive = p.unit(P::Drive) * 2.6;
        self.width = p.plain(P::Width) * 0.01;
        self.bend = 2f64.powf((p.unit(P::Bend) as f64 - 8192. / 16383.) / 3.);
        self.tone = p.plain(P::Tone) * 0.01;
        self.space.decay(550. + p.unit(P::Room) * 2900.);
    }
    pub fn note_off(&mut self, key: i16, channel: i16, id: i32) {
        for h in &mut self.hits {
            if h.group == 4 && h.channel == channel && h.key == key && (id < 0 || h.id == id) {
                h.fall = h.fall.min((-60. / self.rate).exp());
            }
        }
    }
    pub fn note_on(&mut self, key: i16, channel: i16, id: i32, velocity: f32, tuning: f32) {
        if !velocity.is_finite() || !tuning.is_finite() {
            return;
        }
        if velocity <= 0. {
            self.note_off(key, channel, id);
            return;
        }
        let p = self.patch;
        let program = p.plain(P::Program) as usize;
        let electronic = program < ELECTRONIC;
        let recorded = (ELECTRONIC..ELECTRONIC + LIVE_KITS).contains(&program);
        let [kick, snare, clap, closed, open, accent] = PRESETS[program].sounds;
        let (source, group, level, pan): (usize, usize, f32, f32) = match key {
            24..=35 | 60..=83 => (56, 4, 0.68, 0.),
            36 => (kick, 0, 0.89, 0.),
            37 => (48, 1, 0.64, -0.08),
            38 => (snare, 1, 0.85, 0.),
            39 => (clap, 1, 0.72, 0.05),
            40 => (snare, 1, 0.34, -0.12),
            41 => (53, 3, 0.55, -0.24),
            42 => (closed, 2, 0.48, 0.19),
            43 => (54, 3, 0.55, 0.04),
            44 => (50, 1, 0.66, -0.09),
            45 => (52, 3, 0.55, 0.28),
            46 => (open, 2, 0.45, 0.21),
            47 => (49, 3, 0.41, -0.33),
            48 => (snare, 1, 0.59, 0.),
            49 => (40, 3, 0.49, -0.16),
            50 => (accent, 3, 0.41, 0.1),
            51 => (43, 3, 0.43, 0.35),
            52..=59 => (
                [41, 42, 51, 55, 47, 44, 46, 45][(key - 52) as usize],
                3,
                0.45,
                -0.18,
            ),
            _ => return,
        };
        let pitch = if key >= 60 { key - 24 } else { key };
        let source = if electronic && group != 4 {
            255
        } else if recorded {
            match key {
                24..=35 | 60..=83 => {
                    245 + usize::from(matches!(program - ELECTRONIC, 0 | 2 | 3 | 7 | 9))
                }
                36..=47 => kick + (key - 36) as usize,
                48 => snare,
                49..=51 => kick + (key - 37) as usize,
                52..=59 => 247 + (key - 52) as usize,
                _ => return,
            }
        } else {
            source
        };
        let take = self.takes[key as usize];
        self.takes[key as usize] = take.wrapping_add(1);
        let strike = (velocity.min(1.) * 127.).round() as u8;
        // Crossfade retriggers without cutting off unrelated kit voices.
        for h in &mut self.hits {
            if (group == 2 || group == 4 || group == 0) && h.group == group
                || key == 48 && h.key == 48
            {
                h.fall = h.fall.min((-900. / self.rate).exp());
                if h.delay > 0 {
                    h.remaining = 0.;
                }
            }
        }
        self.seq = self.seq.wrapping_mul(1664525).wrapping_add(1013904223);
        let human = if group == 0 || group == 4 {
            0.
        } else {
            p.unit(P::Human) * (self.seq as f32 / u32::MAX as f32 * 2. - 1.)
        };
        let velocity = velocity.min(1.).powf(1.45 * p.unit(P::Velocity));
        let amp = level * velocity * (1. + human * 0.17);
        let short = if recorded || electronic {
            12. * (1. - p.unit(P::Length)).powi(2)
        } else {
            match key {
                40 => 28.,
                48 => 62.,
                53 => 0.,
                _ => 12. * (1. - p.unit(P::Length)).powi(2),
            }
        };
        let fall = (-short / self.rate).exp();
        for i in 0..if key == 48 { 4 } else { 1 } {
            let offset = i as f32;
            // The roll alternates centre and ghost recordings. No pitch ramp on real hits.
            let ghost = (recorded || electronic) && key == 48 && i % 2 == 1;
            let voice = if ghost && recorded { kick + 4 } else { source };
            let dynamic = if recorded && key == 48 {
                strike.saturating_sub([0, 34, 20, 47][i])
            } else {
                strike
            };
            let (root, layer) = if voice == 255 {
                let slot = if key == 48 {
                    if ghost { 40 } else { 38 }
                } else {
                    key
                };
                (
                    if key >= 52 {
                        ELECTRONIC as u8
                    } else {
                        program as u8
                    },
                    slot as u8,
                )
            } else {
                (pitch as u8, dynamic)
            };
            let Some(sample) = self.bank.select(
                voice,
                root,
                layer,
                take.wrapping_add(i / 2),
                Mapping::Extended,
            ) else {
                continue;
            };
            let tune = if group == 4 {
                f32::from(pitch) - sample.root as f32
            } else if recorded || electronic {
                p.plain(P::Tune)
            } else {
                p.plain(P::Tune) + human * 0.5 + if key == 40 { -2. } else { 0. } + offset * 1.2
            };
            let gain = amp * (1. - offset * 0.16);
            let speed = RATE * sample.tune / self.rate as f64
                * 2f64.powf(((tune + tuning.clamp(-1200., 1200.) * 0.01) / 12.) as f64);
            if self.hits.len() >= 64 {
                let quietest = self
                    .hits
                    .iter()
                    .enumerate()
                    .min_by(|(_, a), (_, b)| {
                        (a.remaining * a.gain[0]).total_cmp(&(b.remaining * b.gain[0]))
                    })
                    .unwrap()
                    .0;
                self.hits.swap_remove(quietest);
            }
            self.hits.push(Hit {
                sample,
                pos: 0.,
                speed,
                delay: (offset * 0.043 * self.rate) as usize,
                group,
                gain: [gain * (1. - pan).sqrt(), gain * (1. + pan).sqrt()],
                remaining: 1.,
                fall,
                key,
                channel,
                id,
            });
        }
    }
    pub fn sample(&mut self) -> [f32; 2] {
        let mut mix = [0.; 2];
        self.hits.retain_mut(|h| {
            if h.remaining < 0.00003 {
                return false;
            }
            if h.delay > 0 {
                h.delay -= 1;
                return true;
            }
            let Some(frame) = self.bank.play(h.sample, &mut h.pos, h.speed * self.bend) else {
                return false;
            };
            for c in 0..2 {
                mix[c] += frame[c] * h.gain[c] * h.remaining * self.levels[h.group];
            }
            h.remaining *= h.fall;
            true
        });
        let mid = (mix[0] + mix[1]) * 0.5;
        for (x, low) in mix.iter_mut().zip(&mut self.low) {
            *x = mid + (*x - mid) * self.width;
            *low += ((18000. + self.tone.min(0.) * 13000.) / self.rate).min(1.) * (*x - *low);
            *x += self.tone * (*x - *low);
            if self.drive > 0. {
                *x = (*x * (1. + self.drive)).tanh() / (1. + self.drive * 0.32);
            }
        }
        self.space
            .process(
                mix,
                self.patch.plain(P::Room) * 0.01,
                self.patch.unit(P::Wheel) * 0.48,
                185.,
            )
            .map(|v| {
                let x = v * self.amp;
                if x.abs() < 0.78 {
                    x
                } else {
                    x.signum() * (0.78 + 0.20 * ((x.abs() - 0.78) * 5.).tanh())
                }
            })
    }
}
