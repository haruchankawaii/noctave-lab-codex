//! The C oscillator and note-clock share the main oscillator mipmaps and voice lifetime.
//! No table generation, heap traffic or time-dependent random seeds in the callback.
use super::{Bank, Mip, Morph, P, PI, Patch, TAU, db_gain, mix, soft_clip};
#[cfg(test)]
mod tests;
pub(crate) const OFFSET: usize = 8;

// Magnitudes and phases of harmonic bins, evaluated only while building the bank.
// Preserve the fundamental at every frame so mip transitions retain a pitch centre.
pub(super) fn partial(index: usize, harmonic: usize, x: f32) -> (f32, f32) {
    let n = harmonic as f32;
    let root = if harmonic == 1 { 1. } else { 0. };
    let odd = if harmonic % 2 == 1 { 1. } else { 0. };
    let band = |centre: f32, width: f32| (-0.5 * ((n - centre) / width).powi(2)).exp();
    let phase = (n * n * 1.632).sin();
    match index {
        0 => (n.powf(-1.24 + 0.43 * x), 0.11 * phase * x),
        1 => (
            root * 0.7 + (0.72 + 0.63 * (n * (0.2 + 1.65 * x)).cos()) / n.powf(0.86),
            0.15 * phase,
        ),
        2 => (
            root * 0.56 + 0.45 * band(3. + 12. * x, 1.2) + 0.26 * band(22. - 9. * x, 2.1),
            0.45 * n,
        ),
        3 => (
            root * 0.75 + (0.4 * band(5., 1.2) + 0.44 * band(9. + 18. * x, 3.)) * (0.12 + odd),
            phase * PI,
        ),
        4 => (
            root + 0.52 * band(3., 0.3)
                + 0.35 * band(7., 0.45)
                + x * (0.22 * band(13., 0.42) + 0.45 * band(2., 0.25)),
            phase,
        ),
        5 => (
            (1. - 0.72 * (1. - odd) * (1. - x)) / n.powf(2.2 - 1.1 * x),
            phase * 1.9,
        ),
        6 => (
            root * 0.75 + ((n * 0.82 + x * 4.).sin().abs().powi(8) + 0.14) / n.powf(0.60),
            n * 0.42,
        ),
        7 => (
            root * 0.9
                + 0.52 * band(2., 0.23)
                + 0.28 * band(4., 0.25)
                + 0.2 * band(6. + 7. * x, 0.9)
                + 0.09 * band(13. + 8. * x, 2.),
            0.17 * n,
        ),
        8 => (
            root + 0.29 * band(2., 0.24) + odd * band(4. + 6. * x, 1.75) * 0.52 / n.sqrt(),
            phase * 0.3,
        ),
        9 => {
            let z = PI * n * (0.5 - 0.435 * x);
            (z.sin() / n.powf(0.9) + root * 0.32, -z)
        }
        10 => (
            root * 0.68 + 0.63 * band(1. + 14. * x, 0.48) + 0.2 * band(2. + 28. * x, 0.85),
            0.,
        ),
        _ => (
            root * 0.71
                + (0.4 + 0.6 * phase.abs()) * band(6. + 27. * x, 4. + 6. * x) / n.powf(0.37),
            TAU * phase,
        ),
    }
}

const REST: i8 = -99;
const NOTES: [[i8; 8]; 13] = [
    [0; 8],
    [0; 8],
    [0, 0, REST, 0, 0, REST, 0, REST],
    [0, 7, 12, 19, 24, 19, 12, 7],
    [24, 19, 12, 7, 12, 0, 7, -5],
    [0, 12, 0, 0, 12, 0, 12, 12],
    [0, 0, 12, 7, 7, 12, 0, 7],
    [0, 19, 12, 7, 24, 7, 12, 19],
    [0, 0, 0, REST, 0, REST, 0, 0],
    [0, 7, 0, 12, 0, 19, 0, 12],
    [0, REST, 12, 7, REST, 19, 7, REST],
    [0, 0, 7, 12, 12, 19, 24, 31],
    [12, 7, 0, REST, 7, 0, -5, -12],
];
pub(crate) fn step(pattern: usize, i: usize) -> Option<(i8, f32)> {
    let n = NOTES[pattern][i % 8];
    let a = if pattern == 0 {
        1.
    } else if pattern == 1 {
        [1., 0.48, 0.91, 0.66, 0.4, 1., 0.58, 0.91][i % 8]
    } else {
        [1., 0.64, 0.86, 0.76, 0.92, 0.67, 0.83, 0.70][i % 8]
    };
    (n != REST).then_some((n, a))
}

#[derive(Clone, Copy)]
pub(super) struct Layer {
    pub(super) parallel: f32,
    table: usize,
    pitch: [f32; 2],
    level: f32,
    position: f32,
    contour: f32,
    c_decay: f32,
    punch: f32,
    fall: f32,
    pattern: usize,
    speed: f32,
    gate: f32,
    depth: f32,
    swing: f32,
    slew: f32,
    drive: f32,
    compression: f32,
    shelf: f32,
    cross: [f32; 2],
    attack: f32,
    release: f32,
}
impl Layer {
    pub(super) fn new(p: Patch, rate: f32) -> Self {
        let get = |id| p.get(id);
        let ratio = |c: f32| (get(P::SemiC) / 12. + (get(P::FineC) + c) / 1200.).exp2();
        let split = get(P::SplitC) * 0.5;
        let pole = |hz: f32| 1. - (-TAU * hz / rate).exp();
        Self {
            parallel: p.unit(P::Parallel),
            table: OFFSET + get(P::TableC) as usize,
            pitch: [ratio(-split), ratio(split)],
            level: p.unit(P::LevelC),
            position: p.unit(P::MorphC),
            contour: get(P::ContourC) * 0.01,
            c_decay: (-3000. / (rate * get(P::TimeC))).exp(),
            punch: get(P::Punch) / 12.,
            fall: (-4600. / (rate * get(P::PunchTime))).exp(),
            pattern: get(P::Pattern) as usize,
            speed: [8., 6., 4., 3., 2., 4. / 3., 1., 0.5][get(P::Division) as usize],
            gate: get(P::Gate) * 0.01,
            depth: p.unit(P::Depth),
            swing: get(P::Swing) * 0.01,
            slew: pole(122.),
            drive: p.unit(P::Color),
            compression: p.unit(P::Glue),
            shelf: db_gain(get(P::Air)) - 1.,
            cross: [pole(145.), pole(3450.)],
            attack: pole(42.),
            release: pole(1.6),
        }
    }
}
#[derive(Clone, Copy, Default)]
pub(super) struct Motion {
    phase: [f32; 2],
    advance: [f32; 2],
    morph: Morph,
    mip: Mip,
    gain: f32,
    step: f64,
    mask: f32,
    pitch: f32,
    contour: f32,
}
impl Motion {
    pub(super) fn start() -> Self {
        Self {
            pitch: 1.,
            contour: 1.,
            mask: 1.,
            ..Self::default()
        }
    }
    #[inline]
    pub(super) fn clock(&mut self, c: &Layer, rate: f32, beat: f32) -> (f32, f32, f32) {
        let pitch = c.punch * self.pitch;
        self.pitch = if self.pitch > 1e-8 {
            self.pitch * c.fall
        } else {
            0.
        };
        self.contour = if self.contour > 1e-8 {
            self.contour * c.c_decay
        } else {
            0.
        };
        if c.pattern == 0 || c.depth == 0. {
            self.mask = 1.;
            return (pitch, 1., 0.);
        }
        let pair = self.step * 0.5;
        let t = (pair.fract() * 2.) as f32;
        let odd = t >= 1. + c.swing;
        let pos = if odd {
            (t - 1. - c.swing) / (1. - c.swing)
        } else {
            t / (1. + c.swing)
        };
        let index = pair as usize * 2 + usize::from(odd);
        self.step += f64::from(c.speed) / (f64::from(rate) * f64::from(beat));
        if self.step >= 8. {
            self.step -= 8.;
        }
        let (interval, accent) = step(c.pattern, index).unwrap_or((0, 0.));
        // Short release at the end of every gate to soften changes of pitch.
        let gate = accent * ((c.gate - pos) * 24.).clamp(0., 1.);
        self.mask += c.slew * (gate - self.mask);
        (
            pitch + f32::from(interval) / 12.,
            mix(1., self.mask, c.depth),
            self.mask,
        )
    }
    pub(super) fn update(&mut self, c: &Layer, rate: f32, base: f32, mods: &[f32; 11]) {
        let contour = if c.contour > 0. {
            1. - c.contour * self.contour
        } else {
            1. + c.contour * (1. - self.contour)
        };
        self.gain = (c.level + mods[8]).clamp(0., 1.) * contour * 0.83;
        if self.gain == 0. {
            return;
        }
        let hz = base * mods[9].clamp(-2., 2.).exp2();
        let high = hz * c.pitch[1];
        self.gain *= ((0.49 - high / rate) * 18.).clamp(0., 1.);
        self.advance = c.pitch.map(|k| hz * k / rate);
        self.mip = Mip::new(rate, high);
        self.morph = Morph::new(c.position + mods[7]);
    }
    #[inline]
    pub(super) fn add(&mut self, c: &Layer, bank: &Bank, dst: &mut [f32; 2]) {
        if self.gain == 0. {
            return;
        }
        for (ch, x) in dst.iter_mut().enumerate() {
            *x += self.gain * bank.sample(c.table, self.morph, self.mip, self.phase[ch]);
            self.phase[ch] = (self.phase[ch] + self.advance[ch]).fract();
        }
    }
}

// Complementary splits sum to the dry sample. Stereo-linked detection avoids
// image shifts. Bound upward gain instead of pulling up silence or delay tails.
#[derive(Default)]
pub(super) struct Finish {
    split: [[f32; 2]; 2],
    env: [f32; 3],
}
impl Finish {
    #[inline]
    pub(super) fn sample(&mut self, mut input: [f32; 2], c: &Layer) -> [f32; 2] {
        if c.drive > 0. {
            let k = 1. + c.drive * 10.;
            input = input.map(|x| mix(x, soft_clip(x * k) / k.sqrt(), c.drive));
        }
        if c.compression == 0. && c.shelf == 0. {
            return input;
        }
        let mut bands = [[0.; 2]; 3];
        for (j, &x) in input.iter().enumerate() {
            for (s, coef) in self.split[j].iter_mut().zip(c.cross) {
                *s += coef * (x - *s);
            }
            let [lo, body] = self.split[j];
            bands[0][j] = lo;
            bands[1][j] = body - lo;
            bands[2][j] = x - body;
        }
        let mut result = [0.; 2];
        for (i, band) in bands.iter().enumerate() {
            let peak = band[0].abs().max(band[1].abs());
            let env = &mut self.env[i];
            *env += (peak - *env) * if peak > *env { c.attack } else { c.release };
            let gain = ([0.19, 0.16, 0.076][i] / (*env + 0.007))
                .sqrt()
                .clamp(0.56, 2.6);
            let amount = mix(1., gain, c.compression) * if i == 2 { 1. + c.shelf } else { 1. };
            for j in 0..2 {
                result[j] += band[j] * amount;
            }
        }
        result
    }
}
