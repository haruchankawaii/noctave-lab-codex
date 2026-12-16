use super::*;
use crate::{
    analysis::{Correction, Writer},
    cabinet::{Cabs, Convolver},
    neural::{CHUNK, Neural},
};
use std::sync::Arc;
mod engine;
mod guitar;
pub use engine::*;
use guitar::{Player, Strings, Tracking};
use std::f32::consts::TAU;

fn db(x: f32) -> f32 {
    10f32.powf(x * 0.05)
}
fn pole(h: f32, r: f32) -> f32 {
    1. - (-TAU * h / r).exp()
}
fn lp(s: &mut f32, x: f32, k: f32) -> f32 {
    *s += k * (x - *s);
    *s
}
fn sat(x: f32) -> f32 {
    let t = x.clamp(-3., 3.);
    t * (27. + t * t) / (27. + 9. * t * t)
}
fn mix(x: f32, y: f32, a: f32) -> f32 {
    x + (y - x) * a
}
struct Line {
    buf: Vec<f32>,
    i: usize,
}
impl Line {
    fn new(n: usize) -> Self {
        Self {
            buf: vec![0.; n.max(8)],
            i: 0,
        }
    }
    fn read(&self, t: f32) -> f32 {
        let n = self.buf.len();
        let d = t.clamp(1., n as f32 - 2.);
        let delay = d as usize;
        let a = if self.i >= delay {
            self.i - delay
        } else {
            self.i + n - delay
        };
        mix(
            self.buf[a],
            self.buf[if a == 0 { n - 1 } else { a - 1 }],
            d.fract(),
        )
    }
    fn send(&mut self, x: f32) {
        self.buf[self.i] = x;
        self.i += 1;
        if self.i == self.buf.len() {
            self.i = 0
        }
    }
    fn clear(&mut self) {
        self.buf.fill(0.);
        self.i = 0
    }
}
struct Pedal {
    line: Line,
    phase: f32,
    s: [f32; 5],
}
impl Pedal {
    fn new(r: f32) -> Self {
        Self {
            line: Line::new((r * 0.45) as usize),
            phase: 0.,
            s: [0.; 5],
        }
    }
    fn run(&mut self, n: usize, x: f32, k: f32, tone: f32, speed: f32, r: f32, env: f32) -> f32 {
        if n == 0 || k == 0. {
            return x;
        }
        self.phase = (self.phase + (0.13 + 7. * speed * speed) / r).fract();
        let t = self.phase;
        let l = (TAU * t).sin();
        let low = lp(&mut self.s[0], x, (1250. / r).min(0.8));
        let high = x - lp(&mut self.s[1], x, (6900. / r).min(0.92));
        let b = x + (tone - 0.5) * (high - low);
        let g = 1. + k * 9.;
        let y = match n {
            1 => x * (env * 180. - k).clamp(0., 1.),
            2 => x * env / (env + 0.012 * k),
            3 => x * 1.6 / (1. + env * 5.),
            4 => x * (0.09 / (env + 0.005)).sqrt().clamp(0.68, 3.),
            5 => sat(x * 4.) * 0.25,
            6 => x * (env * 8.).min(1.4),
            7 => sat((b - 0.83 * low - high * 0.43) * g * 2.) * 0.55,
            8 => sat(b * g) * 0.62 + 0.3 * x,
            9 => sat((b + 0.13) * g) * 0.6 - sat(0.13 * g) * 0.6,
            10 => b + high * 3. - low * 0.71,
            11 => (b - low * 0.92) * 2.9,
            12 => x * 2.6,
            13 => sat(b * g * 4.) * 0.45,
            14 => sat(sat((b - low * 0.78) * g) * 5.) * 0.36,
            15 => (b * g).clamp(-0.43, 0.43),
            16 => sat((b - high * 0.22 - low * 0.75) * g * 8.) * 0.41,
            17 => lp(
                &mut self.s[2],
                (b * g * 4.).clamp(-0.42, 0.42),
                0.18 + tone * 0.48,
            ),
            18 => sat(b * g + 0.14) - sat(0.14),
            19 => sat((b + 0.09) * g * 4.) * 0.44 - sat(0.09 * g * 4.) * 0.44,
            20 => sat((b + low * 0.7 - high * 0.75) * g * 7.) * 0.44,
            21 => sat(b.abs() * g * 5.) * 0.5,
            22 => sat(b * g * 9.) * (env * 28. - 0.15).clamp(0., 0.45),
            23 => (b * g * 8.).clamp(-0.48, 0.48),
            24 => sat(b * g * 12.) * (1. - sat(b.abs() * g) * 0.79) * 0.55,
            25 => x * 0.72 + self.line.read(r * (0.014 + 0.003 * l)) * 0.58,
            26 => {
                x * 0.62
                    + 0.34
                        * (self.line.read(r * (0.021 - 0.004 * l))
                            + self.line.read(r * (0.011 + 0.002 * l)))
            }
            27 => x + 0.72 * self.line.read(r * (0.0025 + 0.0022 * l)),
            28 => {
                let mut a = x;
                for state in &mut self.s[2..] {
                    let c = 0.59 + 0.35 * l;
                    let y = *state - c * a;
                    *state = a + c * y;
                    a = y
                }
                x + a * 0.81
            }
            29 => x * (0.56 + 0.44 * l),
            30 => self.line.read(r * (0.005 + 0.0015 * l)),
            31..=36 => {
                let ratio = [0.5, 1.498, 0.979, 2., 1. + 0.95 * (l + 1.) / 2., 1.007][n - 31];
                let a = (self.s[4] + (1. - ratio) / (0.047 * r)).rem_euclid(1.);
                self.s[4] = a;
                let shift = mix(
                    self.line.read(a * r * 0.047),
                    self.line.read((a + 0.5).fract() * r * 0.047),
                    (TAU * a).cos() * 0.5 + 0.5,
                );
                if n == 35 { shift } else { shift + x * 0.82 }
            }
            37..=42 => {
                let f = match n {
                    37 => 0.015 + tone * 0.34,
                    38 => 0.12 + 0.10 * l,
                    39 => 0.022 + env * 1.3,
                    40 => return x + k * (low + high - (x - low - high) * 0.7),
                    41 => 0.054 + tone * 0.11,
                    _ => 0.09 + 0.076 * l,
                };
                let f = (f * 48000. / r).clamp(0.005, 0.65);
                self.s[2] += f * self.s[3];
                self.s[3] += f * (x - self.s[2] - self.s[3] * if n == 42 { 0.21 } else { 0.46 });
                if n == 42 { self.s[2] } else { x + self.s[3] }
            }
            43 => (x * 40.).round() / 40.,
            44 => x * (TAU * t * 63.).sin(),
            45 => self.line.read((t * 2.).fract() * r * 0.32) * (TAU * t).sin().abs(),
            46 => {
                if t < 0.28 {
                    self.line.read(r * 0.074)
                } else {
                    x
                }
            }
            47 => x * if (t * 4.).fract() < 0.55 { 1. } else { 0. },
            48 => sat(self.line.read((0.01 + 0.0007 * l) * r) * 2.) * 0.6 - high * 0.42,
            _ => x,
        };
        self.line.send(if n == 27 { x - y * 0.24 } else { x });
        mix(x, y, k)
    }
}
// Drive, interstage low cut, presence turnover, power compression, asymmetry, stage count.
const HEAD: [[f32; 6]; 24] = [
    [1.8, 54., 3450., 0.23, 0.05, 1.],
    [1.25, 39., 4200., 0.12, 0.02, 1.],
    [2.2, 52., 1900., 0.28, 0.09, 1.],
    [2.5, 72., 3850., 0.24, 0.07, 1.],
    [3.3, 97., 3100., 0.39, 0.13, 1.],
    [4., 70., 2050., 0.55, 0.18, 1.],
    [4.8, 108., 2350., 0.38, 0.11, 1.],
    [3.7, 68., 2780., 0.37, 0.07, 1.],
    [5.2, 112., 2650., 0.44, 0.12, 2.],
    [6.2, 147., 2860., 0.36, 0.08, 2.],
    [4.9, 90., 2120., 0.51, 0.16, 2.],
    [6.8, 121., 2400., 0.57, 0.15, 2.],
    [8.6, 139., 1940., 0.57, 0.12, 2.],
    [7.5, 161., 3220., 0.33, 0.05, 2.],
    [8.1, 83., 2550., 0.52, 0.17, 2.],
    [9.6, 125., 2890., 0.4, 0.08, 2.],
    [11., 183., 3070., 0.31, 0.09, 3.],
    [12., 126., 2480., 0.48, 0.11, 3.],
    [13., 169., 3300., 0.23, 0.06, 3.],
    [9., 228., 3700., 0.16, 0.03, 3.],
    [10., 195., 2480., 0.25, 0.07, 3.],
    [12., 256., 2750., 0.18, 0.04, 3.],
    [14., 61., 1750., 0.7, 0.19, 3.],
    [13., 80., 3110., 0.64, 0.22, 3.],
];
// Cache rate and patch dependent coefficients across both channels. While a
// parameter is moving the smoothing pass rebuilds them sample by sample.
#[derive(Clone, Copy)]
struct HeadRates {
    hp: f32,
    edge: f32,
    dc: f32,
    color: f32,
    mic: f32,
    level: f32,
    lo: f32,
    coloured_hi: f32,
    hi: f32,
    res: f32,
}
#[derive(Clone, Copy)]
struct Rates {
    gate: f32,
    recover: f32,
    attack: f32,
    slow: f32,
    highpass: f32,
    lowpass: f32,
    pre: [f32; 4],
    post: [f32; 4],
    trim: f32,
    out: f32,
    nam_gain: [f32; 3],
    nam_drive: f32,
    nam_shelves: [f32; 3],
    power: [f32; 4],
    head: [HeadRates; 2],
    room: f32,
    room_hi: f32,
    delay: f32,
}
impl Rates {
    fn new(q: &Patch, r: f32) -> Self {
        let p = &q.0;
        let heads = [0, 1].map(|b| {
            let [_, hp, edge, ..] = HEAD[q.ix(15 + b)];
            let cab = q.ix(20 + b);
            let mic = |i: usize| {
                [
                    0.93, 0.86, 0.74, 0.66, 0.48, 0.59, 0.42, 1.05, 1.14, 0.81, 0.53, 1.,
                ][q.ix(22 + i)]
            };
            let color = mix(mic(b), mic(1 - b), p[86]) * (1.27 - 0.55 * p[24 + b] - 0.25 * p[87]);
            let (lo, hi, res) = if (15..31).contains(&cab) {
                [
                    (165., 3950., 0.14),
                    (117., 4870., 0.25),
                    (90., 6150., 0.28),
                    (85., 5450., 0.34),
                    (103., 4800., 0.29),
                    (79., 5720., 0.3),
                    (75., 5120., 0.38),
                    (99., 4590., 0.43),
                    (108., 4140., 0.4),
                    (86., 5060., 0.46),
                    (72., 4510., 0.55),
                    (64., 4250., 0.49),
                    (55., 3410., 0.59),
                    (375., 2600., 0.17),
                    (111., 6450., 0.2),
                    (94., 5200., 0.23),
                ][cab - 15]
            } else {
                (0., 0., 0.)
            };

            HeadRates {
                hp: pole(hp * (0.32 + p[6]), r),
                edge: pole(edge, r),
                dc: pole(33. + p[26 + b] * 57., r),
                color,
                mic: pole(1600. + mic(1 - b) * 4300., r),
                level: db(q.v(TRIM_A + b)),
                lo: pole(lo, r),
                hi: pole(hi, r),
                coloured_hi: pole(hi * color, r),
                res,
            }
        });
        // Replace the original head/cab loudness trim on A alone. This is
        // static gain staging, never an AGC. The Output knob, dry and B stay
        // independent. A compressed capture needs less drive compensation.
        let nam_gain = if q.ix(NAM) > 0 {
            let program_trim = factory()[q.ix(0)].patch.v(9);
            let mut shape = 0;
            for j in 0..q.ix(65) {
                if q.ix(SKIP + j) > 0 || p[61 + j] == 0. {
                    continue;
                }
                shape = shape.max(match q.ix(57 + j) {
                    7..=12 => 1,
                    13..=24 => 2,
                    _ => 0,
                });
            }
            let clean = [2.5, 0.5, -1.][shape] + (0.5 - p[2]) * [21., 15., 11.][shape];
            let driven = [-6.5, -5., -4.5][shape] + (p[2] - 0.5) * 1.6;
            [-5., clean, driven]
                .map(|level| db(q.v(NAM_GAIN) + (level - program_trim).clamp(-18., 18.)))
        } else {
            [1.; 3]
        };
        Self {
            gate: db(q.v(11)) * (1. + p[97] * 2.),
            recover: pole(4200. / q.v(12), r),
            attack: pole(1900., r),
            slow: pole(6., r),
            highpass: pole(q.v(81), r),
            lowpass: pole(q.v(82), r),
            pre: [148., 578., 2410., 4700.].map(|v| pole(v, r)),
            post: [27., 3800., 2600., 345.].map(|v| pole(v, r)),
            trim: db(q.v(10)),
            out: db(q.v(9) + p[BOOST] * 3.) * (1. - 2. * p[92]) * p[VOLUME],
            nam_gain,
            nam_drive: db((p[2] - 0.5) * 30.),
            nam_shelves: [pole(132., r), pole(1450., r), pole(4500., r)],
            power: [
                pole(14500., r * (2 << q.ix(13)) as f32),
                pole(9., r),
                pole(195., r),
                pole(1850., r),
            ],
            head: heads,
            room: pole(12000. - p[75] * 10300., r),
            room_hi: pole(1600., r),
            delay: pole(2800., r),
        }
    }
}
struct Head {
    conv: Convolver,
    s: [f32; 16],
    hist: [f32; 1536],
    mic: [f32; 768],
    pos: usize,
}
impl Head {
    fn new(r: f32) -> Self {
        Self {
            conv: Convolver::new(r),
            s: [0.; 16],
            hist: [0.; 1536],
            mic: [0.; 768],
            pos: 0,
        }
    }
    fn reset(&mut self) {
        self.conv.reset();
        self.s.fill(0.);
        self.hist.fill(0.);
        self.mic.fill(0.);
        self.pos = 0;
    }
    fn sample(
        &mut self,
        x: f32,
        q: &Patch,
        r: f32,
        b: usize,
        env: f32,
        irs: &Cabs,
        ch: usize,
        neural: Option<(f32, bool)>,
        rates: &Rates,
    ) -> f32 {
        let h = &rates.head[b];
        let p = &q.0;
        let id = q.ix(15 + b);
        let source = q.ix(IR_A + b);
        let direct = neural.is_some_and(|(_, direct)| direct);
        let cab = if direct { 31 } else { q.ix(20 + b) };
        let kernel = if direct {
            None
        } else {
            irs.kernel(cab, source, b, ch)
        };
        let [gain, _, _, comp, asym, stages] = HEAD[id];
        let drive = p[if b == 0 { 2 } else { 85 }];
        let s = &mut self.s;
        let mut y = if let Some((value, _)) = neural {
            // A capture owns its preamp. Keep the Quick shelves available even
            // with an integrated cabinet, independent of the hidden amp model.
            let bass = lp(&mut s[0], value, rates.nam_shelves[0]);
            let presence = value - lp(&mut s[1], value, rates.nam_shelves[1]);
            let mut shaped = value + bass * (0.5 - p[6]) * 0.85 + presence * (p[4] - 0.5) * 0.8;
            if cab == 31 && kernel.is_none() {
                let air = shaped - lp(&mut s[13], shaped, rates.nam_shelves[2]);
                shaped += air * (p[5] - 0.5);
            }
            shaped
        } else {
            let pre = x - lp(&mut s[0], x, h.hp) * (0.45 + 0.53 * p[6]);
            let treble = pre - lp(&mut s[1], pre, h.edge);
            let bright = pre + treble * (p[39] * 0.6 + p[40] * 0.6 + p[4] - 0.78);
            let tube = q.ix(38);
            let bias = asym + (p[35] - 0.5) * 0.38 + [0., 0.03, 0.06, -0.02, 0.09][tube];
            let power = [1., 1.12, 1.24, 0.82, 1.31][tube] * (0.5 + 1.65 * p[32])
                / (1. + comp * p[34] * s[2] * 3.5);
            let k = gain * (0.35 + drive * drive * 5.7);
            let os = 2 << q.ix(13);
            let mut y = 0.;
            let cutoff = rates.power[0];
            for i in 1..=os {
                let mut a = mix(s[3], bright, i as f32 / os as f32);
                a = sat(a * k + bias) - sat(bias);
                if stages > 1. {
                    a = sat(a * (1.22 + 2.2 * drive) - bias) + sat(bias)
                }
                if stages > 2. {
                    a = sat(a * (1.15 + 1.4 * drive))
                }
                a = sat(a * power * (1. + p[37] * 0.52) - s[4] * 0.16 * p[36]);
                s[4] = a;
                let f = lp(&mut s[5], a, cutoff);
                y = lp(&mut s[6], f, cutoff);
            }
            s[3] = bright;
            y
        };
        lp(&mut s[2], y.abs(), rates.power[1]);
        let low = lp(&mut s[7], y, rates.power[2]);
        let top = y - lp(&mut s[8], y, rates.power[3]);
        y = low * (0.12 + p[28] + p[3] * 0.65 + p[33] * 0.39)
            + (y - low - top) * (0.28 + 1.49 * p[29])
            + top * (0.16 + p[30] + 0.7 * p[31]);
        let color = h.color;
        y -= lp(&mut s[9], y, h.dc);
        self.pos = (self.pos + 767) % 768;
        self.hist[self.pos] = y;
        self.hist[self.pos + 768] = y;
        let samples = &self.hist[self.pos..self.pos + 768];
        if let Some((key, k)) = kernel {
            y = self.conv.run(key, k, &irs.stock, samples) * 1.82;
        } else if cab < 31 {
            y -= lp(&mut s[10], y, h.lo);
            y += h.res * (samples[(r * 0.00019) as usize] - samples[(r * 0.00031) as usize] * 0.64);
            y = lp(&mut s[11], y, h.coloured_hi);
            y = lp(&mut s[12], y, h.hi);
        }
        if kernel.is_none() && self.conv.active() {
            self.conv.reset()
        }
        if cab != 31 || kernel.is_some() {
            self.mic[self.pos] = y;
            let delayed = self.mic[(self.pos + (q.v(88) * r * 0.001).min(767.) as usize) % 768];
            let other = lp(&mut s[14], delayed, h.mic);
            y += other * p[86] * 0.49;
            y += p[84] * samples[(r * 0.005).min(767.) as usize] * 0.18;
            let h = y - lp(&mut s[13], y, pole(2910., r));
            y += h * (color - 0.87 + p[5] - 0.5 - 0.48 * p[50]);
        }
        y * h.level * (0.53 / (1. + 0.26 * drive)) * (1. + 0.17 * p[45] * env.min(1.))
    }
}
#[derive(Clone, Copy, Default)]
struct Front {
    x: f32,
    di: f32,
    env: f32,
    slow: f32,
    atk: f32,
    mid: f32,
    edge: f32,
    t: f32,
    gate: f32,
}
struct Channel {
    player: Player,
    heads: [Head; 2],
    pedals: [Pedal; 6],
    s: [f32; 20],
    delay: Line,
    room: [Line; 4],
    cloud: Line,
    phase: f32,
}
impl Channel {
    fn new(r: f32) -> Self {
        Self {
            player: Player::new(r),
            heads: [Head::new(r), Head::new(r)],
            pedals: std::array::from_fn(|_| Pedal::new(r)),
            s: [0.; 20],
            delay: Line::new((r * 2.1) as usize),
            room: std::array::from_fn(|_| Line::new((r * 0.1) as usize)),
            cloud: Line::new((r * 0.8) as usize),
            phase: 0.,
        }
    }
    fn clear(&mut self) {
        self.player.reset();
        self.s.fill(0.);
        self.phase = 0.;
        for h in &mut self.heads {
            h.reset()
        }
        for p in &mut self.pedals {
            p.s.fill(0.);
            p.phase = 0.;
            p.line.clear()
        }
        self.delay.clear();
        self.cloud.clear();
        for l in &mut self.room {
            l.clear()
        }
    }
    fn reverb(
        &mut self,
        x: f32,
        q: &Patch,
        r: f32,
        side: f32,
        phase: f32,
        env: f32,
        rates: &Rates,
    ) -> f32 {
        let p = &q.0;
        let n = q.ix(73);
        if n == 0 {
            return x;
        }
        let scale = [0., 0.36, 1., 1.47, 0.81, 0.48, 1.13, 1.17, 1.35, 0.74, 1.51][n];
        let len = scale * (1. + side * 0.028) * r;
        let mut z = [0.; 4];
        for (i, line) in self.room.iter().enumerate() {
            z[i] = line.read(len * [0.0277, 0.0329, 0.0411, 0.0533][i])
        }
        let sum = z.iter().sum::<f32>() * 0.5;
        let mut y = sum;
        let fb = (0.47 + 0.48 * p[74] + if n == 8 { 0.17 } else { 0. }).min(0.984);
        for (i, line) in self.room.iter_mut().enumerate() {
            let t = lp(&mut self.s[12 + i], sum - z[i], rates.room);
            line.send(x * if i == 2 { -0.39 } else { 0.39 } + t * fb)
        }
        if n == 6 {
            y += self.pedals[5].run(34, sum, 0.75, 0.5, 0.5, r, 0.) * 0.47
        }
        if n == 5 {
            y = sat(y * 2.) * 0.7 + z[3] * 0.35
        }
        if n == 7 {
            y += self.room[1].read(len * 0.062) * 0.78;
            y *= 1. - (env * 5.).min(0.92)
        }
        if n == 9 {
            y = lp(&mut self.s[16], y, rates.room_hi)
        }
        if n == 10 {
            y += self.room[2].read(len * (0.048 + 0.003 * (phase * TAU).sin())) * 0.56
        }
        x + y * p[76] * p[8] * 1.3
    }
    fn pre(
        &mut self,
        raw: f32,
        q: &Patch,
        r: f32,
        side: f32,
        tracking: Tracking,
        rates: &Rates,
    ) -> Front {
        let p = &q.0;
        let input = self.player.input(raw, q, r, tracking) * rates.trim;
        let fast = if input.abs() > self.s[0] {
            rates.attack
        } else {
            rates.recover
        };
        let env = lp(&mut self.s[0], input.abs(), fast);
        let slow = lp(&mut self.s[1], env, rates.slow);
        let atk = ((env - slow) * 12.).clamp(-0.4, 1.);
        let threshold = rates.gate;
        let gate = self
            .player
            .hold((env / threshold - 0.24).clamp(0., 1.), q, r);
        let mut x = input * gate * gate * (1. + atk * p[44] + p[54] * 0.62 / (1. + env * 39.));
        x -= lp(&mut self.s[2], x, rates.highpass);
        let low = lp(&mut self.s[3], x, rates.pre[0]);
        let mid = lp(&mut self.s[4], x, rates.pre[1]) - low;
        let hi = x - lp(&mut self.s[5], x, rates.pre[2]);
        let edge = x - lp(&mut self.s[6], x, rates.pre[3]);
        x += low * (p[48] * 0.6 + p[46] * atk * 0.9 - p[47] * 0.71) - mid * p[51] * 0.73
            + hi * (p[43] + p[53] * atk - p[42] + 0.31)
            - edge * p[55] * (1. - atk);
        x += p[49] * (sat(x * 5.) * 0.27 - x * 0.6) * 0.52;
        x = self.player.strings(x, low, atk, env, q, r);
        let di = x;
        self.phase = (self.phase + q.v(67) / r).fract();
        let t = self.phase;
        if q.ix(96) > 0 {
            x = self.reverb(x, q, r, side, t, env, rates)
        }
        for j in 0..q.ix(65) {
            x = self.pedal(j, x, q, r, env)
        }
        Front {
            x,
            di,
            env,
            slow,
            atk,
            mid,
            edge,
            t,
            gate,
        }
    }
    fn pedal(&mut self, j: usize, x: f32, q: &Patch, r: f32, env: f32) -> f32 {
        let p = &q.0;
        if q.ix(SKIP + j) != 0 {
            return x;
        }
        self.pedals[j].run(
            q.ix(57 + j),
            x,
            (p[61 + j] * (0.32 + 1.54 * p[94])).min(1.),
            p[93],
            p[95],
            r,
            env,
        )
    }
    fn post(
        &mut self,
        front: Front,
        q: &Patch,
        r: f32,
        ch: usize,
        irs: &Cabs,
        tempo: f32,
        other: f32,
        neural: Option<(f32, bool)>,
        rates: &Rates,
    ) -> f32 {
        let side = ch as f32 * 2. - 1.;
        let p = &q.0;
        let Front {
            mut x,
            di,
            env,
            slow,
            atk,
            mid,
            edge,
            t,
            ..
        } = front;
        let a = self.heads[0].sample(x, q, r, 0, env, irs, ch, neural, rates);
        let b = if p[17] + p[98] > 0. {
            self.heads[1].sample(x, q, r, 1, env, irs, ch, None, rates)
        } else {
            0.
        };
        x = mix(
            a * (1. + side * q.v(18) * 0.01),
            b * (1. + side * q.v(19) * 0.01) * (1. - 2. * p[83]),
            p[17] + p[98] * (1. - p[17]),
        );
        x = mix(x, di * 1.4, p[41]);
        for j in q.ix(65)..4 {
            x = self.pedal(j, x, q, r, env)
        }
        x -= lp(&mut self.s[7], x, rates.post[0]);
        let ring = lp(&mut self.s[8], x, rates.post[1]) - lp(&mut self.s[9], x, rates.post[2]);
        x -= ring * p[52] * 2.;
        let mode = q.ix(66);
        if mode > 0 {
            x = self.pedals[4].run(
                24 + mode,
                x,
                p[68],
                0.5,
                ((q.v(67) - 0.13).max(0.) / 7.).sqrt(),
                r,
                env,
            )
        }
        let lfo = (TAU * t).sin();
        let c = q.ix(77);
        let fx = match c {
            1 => self.cloud.read(r * (0.05 + 0.12 * (t * 4.).fract())) * (TAU * t * 2.).sin().abs(),
            2 => self.cloud.read(r * 0.21),
            3 => self.cloud.read(r * 0.108) + x * 0.66,
            4 => x * (1. - atk).max(0.) * (slow * 18.).min(1.),
            5 => x * (slow * 9.).min(1.),
            6 => self.cloud.read(r * 0.083) * 0.6 + self.cloud.read(r * 0.139) * 0.5,
            7 => self.cloud.read(r * 0.37) + x * 0.4,
            8 => self.cloud.read(r * (0.021 + lfo * 0.001)),
            9 => sat(self.cloud.read(r * (0.008 + lfo * 0.0002)) * 3.) * 0.5 - edge,
            10 => sat(mid * 15.) * 0.48,
            11 => sat(self.cloud.read(r * 0.063) * 1.35 + x) * 0.63,
            12 => x + (x.abs() - lp(&mut self.s[17], x.abs(), 0.035)) * 1.3,
            _ => x,
        };
        let double = self.cloud.read(r * (0.014 + side * 0.005 + 0.0006 * lfo));
        self.cloud.send(match c {
            2 if env < 0.012 => fx * 0.999,
            3 | 7 => sat(fx * 0.95),
            11 => fx,
            _ => x,
        });
        x = mix(x, fx, p[78]);
        x = if q.ix(DOUBLE) == 0 {
            x + side * p[56] * double * 0.55
        } else {
            self.player.layer(x, side, q, r, atk)
        };
        let d = q.ix(69);
        if d > 0 {
            let time = if q.ix(89) == 0 {
                q.v(70) * 0.001
            } else {
                [0., 0.5, 0.75, 1., 2.][q.ix(89)] * 60. / tempo
            };
            let len = r * time;
            let mut echo = self.delay.read(len);
            match d {
                1 => echo = lp(&mut self.s[10], echo, rates.delay),
                3 => echo = sat(self.delay.read(len * (1. + lfo * 0.003)) * 1.6) * 0.74,
                4 => echo = other,
                5 => echo = self.delay.read(len * (1. + side * 0.17)),
                6 => echo = self.delay.read(len * 2. * t) * (TAU * t * 0.5).sin(),
                7 => echo = 0.5 * (echo + self.delay.read(len * 0.86)),
                8 => {
                    echo = (echo + self.delay.read(len * 0.62) + self.delay.read(len * 0.33)) * 0.47
                }
                _ => {}
            }
            self.delay
                .send(if d == 4 && side > 0. { 0. } else { x } + sat(echo) * p[71] * 0.89);
            self.s[11] = self.delay.read(len);
            x += echo * p[8] * p[72] * 1.52;
        }
        if q.ix(96) == 0 {
            x = self.reverb(x, q, r, side, t, env, rates)
        }
        let bass = lp(&mut self.s[18], x, rates.post[3]);
        let y = match q.ix(79) {
            1 => x - (x - bass) * (env * 2.).min(0.46),
            2 => sat(bass * 3.) * 0.45 + sat((x - bass) * 2.) * 0.61,
            3 => x + side * double * 0.6,
            4 => sat(x * 2.3) * 0.61,
            5 => x * (1. + atk),
            6 => sat(x * 1.8) * 0.48,
            _ => x,
        };
        lp(&mut self.s[19], mix(x, y, p[80]), rates.lowpass)
    }
}
