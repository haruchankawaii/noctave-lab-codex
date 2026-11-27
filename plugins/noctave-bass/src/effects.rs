fn pole(hz: f32, rate: f32) -> f32 {
    1.0 - (-std::f32::consts::TAU * hz / rate).exp()
}

fn settle(milliseconds: f32, rate: f32) -> f32 {
    1.0 - (-1.0 / (milliseconds * 0.001 * rate)).exp()
}

fn saturate(x: f32) -> f32 {
    x / (1.0 + x * x).sqrt()
}

#[derive(Clone, Copy)]
pub struct AmpSettings {
    mode: u8,
    body: f32,
    gain: f32,
    blend: f32,
    tone: f32,
    speaker: f32,
}

impl AmpSettings {
    pub fn new(mode: u8, drive: f32, blend: f32, tone: f32, body: f32, rate: f32) -> Self {
        let (gain, cutoff) = match mode {
            0 => (1.0, 7_000.0),
            1 => (1.5 + 4.0 * drive, 5_600.0),
            2 => (2.0 + 11.0 * drive, 4_900.0),
            3 => (4.0 + 26.0 * drive, 5_000.0),
            _ => (6.0 + 39.0 * drive, 3_400.0),
        };
        Self {
            mode,
            body: 10.0_f32.powf(body / 20.0),
            gain,
            blend: if mode == 0 { 0.0 } else { blend },
            tone,
            speaker: pole(f32::min(cutoff * (1.0 + tone * 0.43), rate * 0.39), rate),
        }
    }
}

pub struct Amp {
    dc: f32,
    bass: f32,
    low_level: f32,
    upper_warmth: f32,
    previous: f32,
    filtered: [f32; 2],
    grit_low: f32,
    speaker: f32,
    dc_pole: f32,
    split_pole: f32,
    shaping_pole: f32,
    antialias: f32,
    attack: f32,
    release: f32,
}

impl Amp {
    pub fn new(rate: f32) -> Self {
        Self {
            dc: 0.0,
            bass: 0.0,
            low_level: 0.0,
            upper_warmth: 0.0,
            previous: 0.0,
            filtered: [0.0; 2],
            grit_low: 0.0,
            speaker: 0.0,
            dc_pole: pole(10.5, rate),
            split_pole: pole(165.0, rate),
            shaping_pole: pole(1050.0, rate),
            antialias: pole(10_000.0_f32.min(0.22 * rate), 4.0 * rate),
            attack: settle(8.0, rate),
            release: settle(84.0, rate),
        }
    }

    pub fn process(&mut self, input: f32, s: AmpSettings) -> f32 {
        self.dc += self.dc_pole * (input - self.dc);
        let input = input - self.dc;
        self.bass += self.split_pole * (input - self.bass);
        let high = input - self.bass;
        if s.mode == 0 {
            return high + self.bass * s.body;
        }

        // Compress the fundamental separately. Only the upper band enters
        // the nonlinear stage, so a hard pick can cut without breaking up the sub.
        let magnitude = self.bass.abs();
        let coefficient = if magnitude > self.low_level {
            self.attack
        } else {
            self.release
        };
        self.low_level += (magnitude - self.low_level) * coefficient;
        let compression = 1.0 / (1.0 + (self.low_level - 0.053).max(0.0) * 6.8);
        self.upper_warmth += self.shaping_pole * (high - self.upper_warmth);
        let driven = (high + (high - self.upper_warmth) * (0.35 + 0.53 * s.tone)) * s.gain;
        for substep in 1..=4 {
            let x = self.previous + (driven - self.previous) * (substep as f32 * 0.25);
            let signal = match s.mode {
                1 => saturate(x),
                2 => saturate(x + 0.12) - saturate(0.12),
                3 => saturate(saturate(x + 0.145) * 2.1) - saturate(saturate(0.145) * 2.1),
                _ => saturate(x * 2.4) * 0.83 + saturate(x) * 0.17,
            };
            self.filtered[0] += self.antialias * (signal - self.filtered[0]);
            self.filtered[1] += self.antialias * (self.filtered[0] - self.filtered[1]);
        }
        self.previous = driven;
        self.grit_low += self.split_pole * (self.filtered[1] - self.grit_low);
        self.speaker += s.speaker * (self.filtered[1] - self.grit_low - self.speaker);
        let grit = self.speaker
            * match s.mode {
                1 => 0.32,
                2 => 0.27,
                3 => 0.24,
                _ => 0.29,
            };
        self.bass * s.body * compression + high * (1.0 - s.blend) + grit * s.blend
    }
}
