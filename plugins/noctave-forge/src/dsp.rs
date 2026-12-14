use super::{N, PARAMS, Patch, set_parameter};
use std::f32::consts::TAU;
const IR: &[u8] = include_bytes!("../cabs.bin");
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
        let a = (self.i + n - d as usize) % n;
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
struct Head {
    s: [f32; 16],
    hist: [f32; 1536],
    mic: [f32; 768],
    pos: usize,
}
impl Head {
    fn new() -> Self {
        Self {
            s: [0.; 16],
            hist: [0.; 1536],
            mic: [0.; 768],
            pos: 0,
        }
    }
    fn sample(&mut self, x: f32, q: &Patch, r: f32, b: usize, env: f32, irs: &[Vec<f32>]) -> f32 {
        let p = &q.0;
        let id = q.ix(15 + b);
        let cab = q.ix(20 + b);
        let [gain, hp, edge, comp, asym, stages] = HEAD[id];
        let drive = p[if b == 0 { 2 } else { 85 }];
        let s = &mut self.s;
        let pre = x - lp(&mut s[0], x, pole(hp * (0.32 + p[6]), r)) * (0.45 + 0.53 * p[6]);
        let treble = pre - lp(&mut s[1], pre, pole(edge, r));
        let bright = pre + treble * (p[39] * 0.6 + p[40] * 0.6 + p[4] - 0.78);
        let tube = q.ix(38);
        let bias = asym + (p[35] - 0.5) * 0.38 + [0., 0.03, 0.06, -0.02, 0.09][tube];
        let power = [1., 1.12, 1.24, 0.82, 1.31][tube] * (0.5 + 1.65 * p[32])
            / (1. + comp * p[34] * s[2] * 3.5);
        let k = gain * (0.35 + drive * drive * 5.7);
        let os = 2 << q.ix(13);
        let mut y = 0.;
        let cutoff = pole(14500., r * os as f32);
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
        lp(&mut s[2], y.abs(), pole(9., r));
        let low = lp(&mut s[7], y, pole(195., r));
        let top = y - lp(&mut s[8], y, pole(1850., r));
        y = low * (0.12 + p[28] + p[3] * 0.65 + p[33] * 0.39)
            + (y - low - top) * (0.28 + 1.49 * p[29])
            + top * (0.16 + p[30] + 0.7 * p[31]);
        let mic = |i: usize| {
            [
                0.93, 0.86, 0.74, 0.66, 0.48, 0.59, 0.42, 1.05, 1.14, 0.81, 0.53, 1.,
            ][q.ix(22 + i)]
        };
        let color = mix(mic(b), mic(1 - b), p[86]) * (1.27 - 0.55 * p[24 + b] - 0.25 * p[87]);
        y -= lp(&mut s[9], y, pole(33. + p[26 + b] * 57., r));
        self.pos = (self.pos + 767) % 768;
        self.hist[self.pos] = y;
        self.hist[self.pos + 768] = y;
        let samples = &self.hist[self.pos..self.pos + 768];
        if cab < 15 {
            let mut acc = [0.; 8];
            for (a, h) in samples.chunks_exact(8).zip(irs[cab].chunks_exact(8)) {
                for j in 0..8 {
                    acc[j] += a[j] * h[j]
                }
            }
            y = acc.iter().sum::<f32>() * 1.82;
        } else if cab < 31 {
            let (lo, hi, res) = [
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
            ][cab - 15];
            y -= lp(&mut s[10], y, pole(lo, r));
            y += res * (samples[(r * 0.00019) as usize] - samples[(r * 0.00031) as usize] * 0.64);
            y = lp(&mut s[11], y, pole(hi * color, r));
            y = lp(&mut s[12], y, pole(hi, r));
        }
        if cab != 31 {
            self.mic[self.pos] = y;
            let delayed = self.mic[(self.pos + (q.v(88) * r * 0.001).min(767.) as usize) % 768];
            let other = lp(&mut s[14], delayed, pole(1600. + mic(1 - b) * 4300., r));
            y += other * p[86] * 0.49;
            y += p[84] * samples[(r * 0.005).min(767.) as usize] * 0.18;
            let h = y - lp(&mut s[13], y, pole(2910., r));
            y += h * (color - 0.87 + p[5] - 0.5 - 0.48 * p[50]);
        }
        y * (0.53 / (1. + 0.26 * drive)) * (1. + 0.17 * p[45] * env.min(1.))
    }
}
struct Channel {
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
            heads: [Head::new(), Head::new()],
            pedals: std::array::from_fn(|_| Pedal::new(r)),
            s: [0.; 20],
            delay: Line::new((r * 2.1) as usize),
            room: std::array::from_fn(|_| Line::new((r * 0.1) as usize)),
            cloud: Line::new((r * 0.8) as usize),
            phase: 0.,
        }
    }
    fn clear(&mut self) {
        self.s.fill(0.);
        self.phase = 0.;
        for h in &mut self.heads {
            *h = Head::new()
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
    fn reverb(&mut self, x: f32, q: &Patch, r: f32, side: f32) -> f32 {
        let p = q.0;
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
            let t = lp(
                &mut self.s[12 + i],
                sum - z[i],
                pole(12000. - p[75] * 10300., r),
            );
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
            y *= 1. - (self.s[0] * 5.).min(0.92)
        }
        if n == 9 {
            y = lp(&mut self.s[16], y, pole(1600., r))
        }
        if n == 10 {
            y += self.room[2].read(len * (0.048 + 0.003 * (self.phase * TAU).sin())) * 0.56
        }
        x + y * p[76] * p[8] * 1.3
    }
    fn process(
        &mut self,
        raw: f32,
        q: &Patch,
        r: f32,
        side: f32,
        irs: &[Vec<f32>],
        tempo: f32,
        other: f32,
    ) -> f32 {
        let p = &q.0;
        let input = raw * db(q.v(10));
        let fast = if input.abs() > self.s[0] {
            1900.
        } else {
            4200. / q.v(12)
        };
        let env = lp(&mut self.s[0], input.abs(), pole(fast, r));
        let slow = lp(&mut self.s[1], env, pole(6., r));
        let atk = ((env - slow) * 12.).clamp(-0.4, 1.);
        let threshold = db(q.v(11)) * (1. + p[97] * 2.);
        let gate = (env / threshold - 0.24).clamp(0., 1.);
        let mut x = input * gate * gate * (1. + atk * p[44] + p[54] * 0.62 / (1. + env * 39.));
        x -= lp(&mut self.s[2], x, pole(q.v(81), r));
        let low = lp(&mut self.s[3], x, pole(148., r));
        let mid = lp(&mut self.s[4], x, pole(578., r)) - low;
        let hi = x - lp(&mut self.s[5], x, pole(2410., r));
        let edge = x - lp(&mut self.s[6], x, pole(4700., r));
        x += low * (p[48] * 0.6 + p[46] * atk * 0.9 - p[47] * 0.71) - mid * p[51] * 0.73
            + hi * (p[43] + p[53] * atk - p[42] + 0.31)
            - edge * p[55] * (1. - atk);
        x += p[49] * (sat(x * 5.) * 0.27 - x * 0.6) * 0.52;
        let di = x;
        self.phase = (self.phase + q.v(67) / r).fract();
        let t = self.phase;
        if q.ix(96) > 0 {
            x = self.reverb(x, q, r, side)
        }
        let split = q.ix(65);
        for j in 0..=4 {
            if j == split {
                let a = self.heads[0].sample(x, q, r, 0, env, irs);
                let b = if p[17] + p[98] > 0. {
                    self.heads[1].sample(x, q, r, 1, env, irs)
                } else {
                    0.
                };
                x = mix(
                    a * (1. + side * q.v(18) * 0.01),
                    b * (1. + side * q.v(19) * 0.01) * (1. - 2. * p[83]),
                    p[17] + p[98] * (1. - p[17]),
                );
                x = mix(x, di * 1.4, p[41]);
            }
            if j < 4 {
                x = self.pedals[j].run(
                    q.ix(57 + j),
                    x,
                    (p[61 + j] * (0.32 + 1.54 * p[94])).min(1.),
                    p[93],
                    p[95],
                    r,
                    env,
                )
            }
        }
        x -= lp(&mut self.s[7], x, pole(27., r));
        let ring = lp(&mut self.s[8], x, pole(3800., r)) - lp(&mut self.s[9], x, pole(2600., r));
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
        x = mix(x, fx, p[78]) + side * p[56] * double * 0.55;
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
                1 => echo = lp(&mut self.s[10], echo, pole(2800., r)),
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
            x = self.reverb(x, q, r, side)
        }
        let bass = lp(&mut self.s[18], x, pole(345., r));
        let y = match q.ix(79) {
            1 => x - (x - bass) * (env * 2.).min(0.46),
            2 => sat(bass * 3.) * 0.45 + sat((x - bass) * 2.) * 0.61,
            3 => x + side * double * 0.6,
            4 => sat(x * 2.3) * 0.61,
            5 => x * (1. + atk),
            6 => sat(x * 1.8) * 0.48,
            _ => x,
        };
        lp(&mut self.s[19], mix(x, y, p[80]), pole(q.v(82), r))
    }
}
pub struct Engine {
    pub patch: Patch,
    sm: Patch,
    r: f32,
    channels: [Channel; 2],
    irs: Vec<Vec<f32>>,
    tempo: f32,
    fade: f32,
    frozen: [f32; 2],
    last: [f32; 2],
}
impl Engine {
    pub fn new(r: f32) -> Self {
        let r = r.clamp(8000., 384000.);
        let irs = IR
            .chunks_exact(768 * 4)
            .map(|bytes| {
                let mut a = vec![0.; 768];
                for (j, x) in a.iter_mut().enumerate() {
                    let i = j as f32 * 48000. / r;
                    let k = i as usize;
                    if k < 767 {
                        let f = |n: usize| {
                            f32::from_le_bytes(bytes[n * 4..n * 4 + 4].try_into().unwrap())
                        };
                        *x = mix(f(k), f(k + 1), i.fract()) * 48000. / r
                    }
                }
                a
            })
            .collect();
        Self {
            patch: Patch::defaults(),
            sm: Patch::defaults(),
            r,
            channels: [Channel::new(r), Channel::new(r)],
            irs,
            tempo: 0.,
            fade: 1.,
            frozen: [0.; 2],
            last: [0.; 2],
        }
    }
    pub fn reset(&mut self) {
        for c in &mut self.channels {
            c.clear()
        }
        self.sm = self.patch;
        self.last = [0.; 2];
        self.fade = 1.
    }
    pub fn tail_seconds(&self, _: u32) -> f64 {
        if self.patch.ix(73) > 0 || self.patch.ix(69) > 0 || self.patch.ix(77) > 0 {
            12.
        } else {
            0.6
        }
    }
    pub fn prepare(&mut self, r: f32) {
        if self.r != r {
            let p = self.patch;
            *self = Self::new(r);
            self.patch = p;
        }
        self.reset()
    }
    pub fn transport(&mut self, b: f32, _: (i32, i32)) {
        self.tempo = b.clamp(40., 240.)
    }
    pub fn set_patch(&mut self, p: Patch) {
        if self.patch != p {
            if [0, 1, 15, 16, 20, 21, 57, 58, 59, 60, 66, 69, 73, 77]
                .iter()
                .any(|&i| p.ix(i) != self.patch.ix(i))
            {
                self.frozen = self.last;
                self.fade = 0.;
            }
            self.patch = p
        }
    }
    pub fn set_param(&mut self, i: usize, v: f32) {
        let mut p = self.patch;
        if set_parameter(&mut p, i, v) {
            self.set_patch(p)
        }
    }
    pub fn process(&mut self, frames: &mut [[f32; 2]]) {
        for x in frames {
            *x = self.tick(*x)
        }
    }
    pub fn tick(&mut self, raw: [f32; 2]) -> [f32; 2] {
        let dry = raw.map(|x| if x.is_finite() { x.clamp(-8., 8.) } else { 0. });
        if self.patch.ix(14) > 0 {
            return dry;
        }
        for i in 0..N {
            let a = self.patch.0[i];
            if a != self.sm.0[i] {
                let d = a - self.sm.0[i];
                self.sm.0[i] = if PARAMS[i].steps() > 0 || d.abs() < 0.00001 {
                    a
                } else {
                    self.sm.0[i] + d * 330. / self.r
                }
            }
        }
        let q = &self.sm;
        let p = &q.0;
        let tempo = if self.tempo > 0. { self.tempo } else { q.v(90) };
        let pair = [self.channels[1].s[11], self.channels[0].s[11]];
        let [l, r] = [0, 1].map(|i| {
            self.channels[i].process(
                dry[i],
                q,
                self.r,
                i as f32 * 2. - 1.,
                &self.irs,
                tempo,
                pair[i],
            )
        });
        let mid = (l + r) * 0.5;
        let side = (l - r) * p[7];
        let gain = db(q.v(9)) * (1. - 2. * p[92]);
        self.fade = (self.fade + 170. / self.r).min(1.);
        self.last = [0, 1].map(|i| {
            let v = (mid + if i == 0 { side } else { -side }) * gain;
            let safe = if v.abs() > 0.84 {
                v.signum() * (0.84 + 0.15 * sat((v.abs() - 0.84) / 0.15))
            } else {
                v
            };
            let out = mix(self.frozen[i], mix(dry[i], safe, p[91]), self.fade);
            if out.is_finite() { out } else { 0. }
        });
        self.last
    }
}
