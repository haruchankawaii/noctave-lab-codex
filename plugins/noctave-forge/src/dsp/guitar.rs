//! Guitar input, string tracking and layered takes. None of these replace
//! silence with a free-running effect. Feedback is excited by the strings.
use super::{Line, lp, mix, pole, sat};
use crate::*;
use std::f32::consts::TAU;

pub(super) struct Strings {
    samples: [f32; 512],
    pos: usize,
    ready: usize,
    count: usize,
    phase: f32,
    down: usize,
    filtered: f32,
    low: f32,
    period: f32,
    confidence: f32,
    osc: f32,
    held: f32,
    r: f32,
    energy: f32,
    delay: f32,
    grain: f32,
    span: f32,
    ratio: f32,
    drop: usize,
    quiet: usize,
}
#[derive(Default, Clone, Copy)]
pub(super) struct Tracking {
    offsets: [f32; 2],
    balance: f32,
    feedback: f32,
}
impl Strings {
    pub fn new(r: f32) -> Self {
        Self {
            samples: [0.; 512],
            pos: 0,
            ready: 0,
            count: 0,
            phase: 0.,
            down: ((r / 6000.).round() as usize).max(1),
            filtered: 0.,
            low: 0.,
            period: r / 110.,
            confidence: 0.,
            osc: 0.,
            held: 0.,
            r,
            energy: 0.,
            delay: 0.,
            grain: 0.,
            span: r * 0.036,
            ratio: 1.,
            drop: 0,
            quiet: 0,
        }
    }
    fn track(&mut self) {
        let rate = self.r / self.down as f32;
        let hi = (rate / 45.) as usize;
        let lo = (rate / 1250.).max(2.) as usize;
        let window = (rate * 0.021) as usize;
        let at = |i: usize| self.samples[(self.pos + 511 - i) & 511];
        let mut scores = [0f32; 256];
        let mut best = lo;
        for lag in lo..=hi.min(self.ready.saturating_sub(window)).min(254) {
            let mut ab = 0.;
            let mut power = 1e-7;
            for n in (0..window).step_by(2) {
                let a = at(n);
                let b = at(n + lag);
                ab += a * b;
                power += a * a + b * b;
            }
            scores[lag] = 2. * ab / power;
            if scores[lag] > scores[best] {
                best = lag
            }
        }
        let threshold = (scores[best] * 0.91).max(0.72);
        if let Some(lag) = (lo + 1..best).find(|&i| {
            scores[i] >= threshold && scores[i] > scores[i - 1] && scores[i] >= scores[i + 1]
        }) {
            best = lag
        }
        self.confidence = scores[best].max(0.);
        if self.confidence > 0.62 && best > lo {
            let [a, b, c] = [scores[best - 1], scores[best], scores[best + 1]];
            let frac = (0.5 * (c - a) / (2. * b - a - c).max(1e-5)).clamp(-0.5, 0.5);
            let period = (best as f32 + frac) * self.down as f32;
            if (period / self.period - 1.).abs() > 0.085 {
                self.held *= 0.12
            }
            self.period = period;
        }
    }
    fn splice(&self, delay: f32) -> f32 {
        // For chords and noisy releases choose the closest short waveform
        // match. This search runs only at a splice, on decimated samples.
        let down = self.down as f32;
        let n = (delay / down) as usize;
        let mut best = (-2., n / 2);
        let at = |i: usize| self.samples[self.pos.wrapping_sub(i + 1) & 511];
        for lag in n / 2..n {
            let mut cross = 0.;
            let mut energy = 0.0000001;
            for i in 0..32 {
                let a = at(n + i);
                let b = at(n + i - lag);
                cross += a * b;
                energy += a * a + b * b;
            }
            let score = cross / energy;
            if score > best.0 {
                best = (score, lag)
            }
        }
        best.1 as f32 * down
    }
    pub fn run(&mut self, x: f32, p: &Patch) -> Tracking {
        let drop = p.ix(DROP);
        if drop == 0 && p.0[HOWL] == 0. {
            self.drop = 0;
            self.ready = 0;
            self.held = 0.;
            self.confidence = 0.;
            return Tracking::default();
        }
        let r = self.r;
        let high = x - lp(&mut self.low, x, pole(38., r));
        let mid = lp(&mut self.filtered, high, pole(1400., r));
        self.count += 1;
        if self.count >= self.down {
            self.count = 0;
            self.samples[self.pos] = mid;
            self.pos = (self.pos + 1) & 511;
            self.ready = (self.ready + 1).min(512);
            self.phase += 1.;
            if self.phase >= r * 0.012 / self.down as f32 {
                self.phase = 0.;
                if self.ready >= 128 {
                    self.track()
                }
            }
        }
        if self.drop != drop {
            self.drop = drop;
            self.delay = 0.;
            self.grain = 0.;
            self.ratio = 2f32.powf(-(drop as f32) / 12.);
            self.span = r * 0.034;
        }
        let mut out = Tracking::default();
        if drop > 0 {
            // Increase the delay at 1 - pitch ratio. At a splice, jump
            // forward by whole periods, never by a fixed grain length. Keep
            // both heads moving at the same speed through a raised cosine.
            self.quiet = if x.abs() < 0.0004 { self.quiet + 1 } else { 0 };
            if self.quiet > (r * 0.038) as usize {
                self.delay = 0.;
                self.grain = 0.;
            }
            if self.grain == 0. && self.delay >= r * 0.021 {
                let interval = if self.confidence > 0.66 {
                    self.period * (r * 0.015 / self.period).round().max(1.)
                } else {
                    self.splice(self.delay)
                };
                if self.delay >= interval {
                    self.span = interval;
                    self.grain = 0.00001;
                }
            }
            out.offsets = [2. + self.delay, 2. + (self.delay - self.span).max(0.)];
            out.balance = if self.grain == 0. {
                1.
            } else {
                0.5 + 0.5 * (std::f32::consts::PI * self.grain).cos()
            };
            self.delay += 1. - self.ratio;
            if self.grain > 0. {
                self.grain += 1. / (0.009 * r);
                if self.grain >= 1. {
                    self.grain = 0.;
                    self.delay = (self.delay - self.span).max(0.);
                }
            }
        }
        if p.0[HOWL] > 0. {
            let level = lp(&mut self.energy, x.abs(), pole(13., r));
            let stable = level > 0.00075 && self.confidence > 0.64;
            let k = if stable {
                2.4 / (p.v(BLOOM) * 0.001 * r)
            } else {
                29. / r
            };
            let swell = lp(&mut self.held, if stable { 1. } else { 0. }, k);
            let ratio = if drop > 0 { self.ratio } else { 1. };
            let f = [1., 2., 3., 4., 5.][p.ix(OVERTONE)] * ratio / self.period;
            self.osc = (self.osc + f.min(0.37)).fract();
            let a = self.osc * TAU;
            out.feedback = p.0[HOWL]
                * swell
                * swell
                * (level * 0.16).sqrt().min(0.12)
                * (a.sin() + 0.12 * (a * 2.).sin());
        }
        out
    }
}

pub(super) struct Player {
    shift: Line,
    coil: Line,
    take: Line,
    env: [f32; 8],
    clock: f32,
    held: f32,
}
impl Player {
    pub fn new(r: f32) -> Self {
        Self {
            shift: Line::new((r * 0.055) as usize + 6),
            coil: Line::new((r * 0.003) as usize + 6),
            take: Line::new((r * 0.10) as usize + 6),
            env: [0.; 8],
            clock: 0.,
            held: 0.,
        }
    }
    pub fn reset(&mut self) {
        self.shift.clear();
        self.coil.clear();
        self.take.clear();
        self.env.fill(0.);
        self.clock = 0.;
        self.held = 0.
    }
    pub fn input(&mut self, x: f32, q: &Patch, r: f32, t: Tracking) -> f32 {
        let mut v = x;
        if t.offsets[0] > 0. {
            let a = self.shift.read(t.offsets[0]);
            let b = self.shift.read(t.offsets[1]);
            v = mix(b, a, t.balance);
        }
        self.shift.send(x);
        let voice = q.ix(PICK);
        if voice == 0 {
            return v + t.feedback;
        }
        // RLC-like pickup resonance and aperture comb. Load damps the top
        // end, position moves the cancellation notch independently of level.
        let (hz, damp, level, body, aperture) = [
            (0., 0., 1., 0., 0.),
            (4850., 0.63, 0.87, -0.15, 0.12),
            (3620., 0.76, 0.91, 0.21, 0.25),
            (3150., 0.64, 1.09, 0.13, 0.19),
            (2360., 0.93, 1.13, 0.26, 0.36),
            (3450., 0.86, 1.24, 0.08, 0.23),
            (4370., 1.06, 1.34, -0.16, 0.18),
        ][voice];
        let pos = q.0[PICK_POS];
        let load = q.0[PICK_LOAD];
        let coil = self.coil.read((0.00013 + 0.00084 * pos * pos) * r);
        self.coil.send(v);
        let magnet = mix(v, coil, aperture * (0.48 + pos));
        let g = (std::f32::consts::PI * (hz * (1.19 - 0.53 * load) / r).min(0.435)).tan();
        let k = damp + load * 0.43;
        let b = (self.env[0] + g * (magnet - self.env[1])) / (1. + g * (k + g));
        let l = self.env[1] + g * b;
        self.env[0] = 2. * b - self.env[0];
        self.env[1] = 2. * l - self.env[1];
        let lo = lp(&mut self.env[2], magnet, pole(335., r));
        let signal = level * (0.71 * l + 0.29 * magnet + lo * (body + 0.22 * (pos - 0.5)));
        if voice >= 5 {
            sat(signal * 2.6) * 0.385 + t.feedback
        } else {
            signal + t.feedback
        }
    }
    pub fn hold(&mut self, value: f32, p: &Patch, r: f32) -> f32 {
        if p.0[HOLD] <= 0. {
            return value;
        }
        if value > 0.98 {
            self.held = p.v(HOLD) * 0.001 * r;
        }
        if self.held > 0. {
            self.held -= 1.;
            1.
        } else {
            value
        }
    }
    pub fn strings(&mut self, x: f32, low: f32, atk: f32, env: f32, p: &Patch, r: f32) -> f32 {
        if p.0[PALM] + p.0[CHIME] + p.0[TOUCH] == 0. {
            return x;
        }
        let body = lp(&mut self.env[3], low.abs(), pole(22., r));
        let muted = ((body / (env + 0.006) - 0.24) * 1.65).clamp(0., 1.);
        let edge = x - lp(&mut self.env[4], x, pole(940., r));
        let ring = sat(edge * 6.) / 6. - edge;
        let high = ring - lp(&mut self.env[5], ring, pole(2600., r));
        let attack = atk.max(0.);
        let control = muted * p.0[PALM];
        let pulse = x + control * (edge * attack * 0.64 - low * (0.83 - 0.64 * attack));
        let dynamic = 1. + p.0[TOUCH] * (attack * 0.76 - 0.24 / (1. + env * 45.));
        dynamic * pulse + p.0[CHIME] * (0.31 * edge + high * 1.3)
    }
    pub fn layer(&mut self, x: f32, side: f32, q: &Patch, r: f32, atk: f32) -> f32 {
        let mode = q.ix(DOUBLE);
        let amount = q.0[56];
        if mode == 0 || amount == 0. {
            return x;
        }
        self.clock = (self.clock + 1. / r).rem_euclid(100.);
        let u = self.clock * TAU;
        let slow = (u * (0.23 + side * 0.04) + side * 1.7).sin();
        let wobble = slow + 0.41 * (u * (0.61 + 0.12 * side)).sin();
        let time = q.v(GAP) * 0.001;
        let variance = wobble * q.0[TIMING] * 0.0022;
        let detune = q.v(DRIFT) * 0.00045;
        let lag =
            (time * (1. + 0.18 * side) + variance + (u * 0.21 + side).sin() * detune).max(0.002);
        let take = self.take.read(lag * r);
        let extra = self.take.read(
            (time * 1.56 - variance * 0.78 + (u * 0.29 - side).cos() * detune * 0.78).max(0.003)
                * r,
        );
        self.take.send(x);
        let body = lp(&mut self.env[6], take, pole(580., r));
        let colour = take + (take - body) * (0.16 * side - 0.10) + (atk * 0.1) * body;
        match mode {
            1 => mix(x, colour, 0.43 * amount),
            2 => {
                if side < 0. {
                    x
                } else {
                    mix(x, colour, amount)
                }
            }
            _ => mix(x, 0.63 * colour + 0.55 * extra, 0.62 * amount),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn drop_tracks_notes_without_shifting_the_clock() {
        for (rate, hz) in [
            (44100., 82.41),
            (48000., 110.),
            (48000., 329.63),
            (96000., 196.),
            (48000., 55.),
        ] {
            for semi in [1., 2., 5., 7., 12.] {
                let mut p = Patch::defaults();
                p.put(DROP, semi);
                let mut s = Strings::new(rate);
                let mut g = Player::new(rate);
                let target = hz * 2f32.powf(-semi / 12.);
                let mut phase = [0f32; 2];
                let mut power = 0.;
                let mut count = 0;
                for i in 0..rate as usize {
                    let t = i as f32 / rate;
                    let x = 0.16 * (t * TAU * hz).sin();
                    let out = g.input(x, &p, rate, s.run(x, &p));
                    if t >= 0.3 {
                        let a = t * TAU * target;
                        phase[0] += a.cos() * out;
                        phase[1] += a.sin() * out;
                        power += out * out;
                        count += 1;
                    }
                }
                let ratio = 2. * (phase[0].powi(2) + phase[1].powi(2)) / (power * count as f32);
                println!("{rate} Hz · {hz} -{semi} st · {ratio:.3} target power");
                assert!(ratio > 0.86, "{hz} Hz -{semi} st: {ratio}");
            }
        }
    }
}
