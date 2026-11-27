#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AmpMode {
    Direct,
    Clean,
    Overdrive,
    HighGain,
    Fuzz,
}

impl AmpMode {
    pub fn from_index(index: usize) -> Self {
        [
            Self::Direct,
            Self::Clean,
            Self::Overdrive,
            Self::HighGain,
            Self::Fuzz,
        ][index]
    }
}

fn pole(hz: f32, rate: f32) -> f32 {
    1.0 - (-std::f32::consts::TAU * hz / rate).exp()
}

fn soft_clip(x: f32) -> f32 {
    x / (1.0 + x * x).sqrt()
}

fn biased_clip(input: f32, bias: f32, gain: f32) -> f32 {
    soft_clip(soft_clip(input + bias) * gain) - soft_clip(soft_clip(bias) * gain)
}

#[derive(Default)]
struct AmpChannel {
    previous: f32,
    tight: f32,
    presence: f32,
    speaker_low: f32,
    speaker_mid: f32,
    dc: f32,
    decimation: [f32; 2],
}

#[derive(Clone, Copy)]
pub struct AmpSettings {
    pub mode: AmpMode,
    gain: f32,
    tone: f32,
    low_cut: f32,
    speaker_lp: f32,
    output: f32,
}

impl AmpSettings {
    pub fn new(mode: AmpMode, drive: f32, tone: f32, rate: f32) -> Self {
        let (base, slope, low, high, output) = match mode {
            AmpMode::Direct => (1.0, 0.0, 28.0, 18_000.0, 1.0),
            AmpMode::Clean => (1.8, 3.3, 59.0, 6_400.0, 0.88),
            AmpMode::Overdrive => (4.4, 13.0, 91.0, 5_700.0, 0.73),
            AmpMode::HighGain => (8.0, 22.0, 132.0, 4_900.0, 0.61),
            AmpMode::Fuzz => (8.5, 25.0, 75.0, 4_250.0, 0.63),
        };
        Self {
            mode,
            gain: base + drive * slope,
            tone,
            low_cut: pole(low, rate),
            speaker_lp: pole(high * (1.0 + tone * 0.27), rate),
            output,
        }
    }
}

pub struct Amp {
    channels: [AmpChannel; 2],
    presence_pole: f32,
    middle_pole: f32,
    dc_pole: f32,
    anti_alias: f32,
}

impl Amp {
    pub fn new(rate: f32) -> Self {
        Self {
            channels: Default::default(),
            presence_pole: pole(962.0, rate),
            middle_pole: pole(520.0, rate),
            dc_pole: pole(22.0, rate),
            anti_alias: pole(8_300.0_f32.min(rate * 0.235), rate * 4.0),
        }
    }

    pub fn reset(&mut self) {
        self.channels = Default::default();
    }

    pub fn process(&mut self, input: [f32; 2], s: AmpSettings) -> [f32; 2] {
        if s.mode == AmpMode::Direct {
            return input;
        }
        std::array::from_fn(|channel| {
            let state = &mut self.channels[channel];
            let input = input[channel];
            state.tight += s.low_cut * (input - state.tight);
            let signal = input
                - state.tight
                    * if s.mode == AmpMode::HighGain {
                        0.93
                    } else {
                        0.68
                    };
            state.presence += self.presence_pole * (signal - state.presence);
            let treble = signal - state.presence;
            let driven = (signal + treble * (0.29 + s.tone * 0.63)) * s.gain;
            for substep in 1..=4 {
                let drive = state.previous + (driven - state.previous) * (substep as f32 * 0.25);
                let grit = match s.mode {
                    AmpMode::Direct | AmpMode::Clean => soft_clip(drive),
                    AmpMode::Overdrive => biased_clip(drive, 0.09, 1.55),
                    AmpMode::HighGain => biased_clip(drive, 0.085, 2.7),
                    AmpMode::Fuzz => biased_clip(drive, 0.21, 5.2),
                };
                state.decimation[0] += self.anti_alias * (grit - state.decimation[0]);
                state.decimation[1] +=
                    self.anti_alias * (state.decimation[0] - state.decimation[1]);
            }
            state.previous = driven;
            let stage = state.decimation[1];
            state.dc += self.dc_pole * (stage - state.dc);
            state.speaker_low += s.speaker_lp * (stage - state.dc - state.speaker_low);
            state.speaker_mid += self.middle_pole * (state.speaker_low - state.speaker_mid);
            let cabinet = state.speaker_low - state.speaker_mid * (0.15 + s.tone * 0.15);
            cabinet * s.output
        })
    }
}

struct Delay {
    samples: Box<[f32]>,
    cursor: usize,
    dark: f32,
}

impl Delay {
    fn new(rate: f32, seconds: f32) -> Self {
        Self {
            samples: vec![0.0; (rate * seconds).round() as usize].into_boxed_slice(),
            cursor: 0,
            dark: 0.0,
        }
    }

    fn clear(&mut self) {
        self.samples.fill(0.0);
        self.cursor = 0;
        self.dark = 0.0;
    }

    fn write(&mut self, x: f32) {
        self.samples[self.cursor] = x;
        self.cursor += 1;
        if self.cursor == self.samples.len() {
            self.cursor = 0;
        }
    }

    fn damped_read(&mut self, pole: f32) -> f32 {
        self.dark += pole * (self.samples[self.cursor] - self.dark);
        self.dark
    }
}

pub struct Space {
    echo: [Delay; 2],
    room: [Delay; 4],
}

impl Space {
    pub fn new(rate: f32) -> Self {
        Self {
            echo: [0.271, 0.397].map(|time| Delay::new(rate, time)),
            room: [0.0467, 0.0589, 0.0719, 0.0893].map(|time| Delay::new(rate, time)),
        }
    }

    pub fn reset(&mut self) {
        for line in self.echo.iter_mut().chain(&mut self.room) {
            line.clear();
        }
    }

    pub fn process(&mut self, [l, r]: [f32; 2], echo: f32, space: f32) -> [f32; 2] {
        let [a, b] = self.echo.each_mut().map(|line| line.damped_read(0.16));
        self.echo[0].write(l + b * 0.32);
        self.echo[1].write(r + a * 0.32);
        let [p, q, s, t] = self.room.each_mut().map(|line| line.damped_read(0.22));
        let feedback = (0.28 + space * 0.41) / 2.0;
        let blend = [l + a * echo * 0.25, r + b * echo * 0.25];
        let drives = [blend[0], blend[1], blend[0], -blend[1]];
        let matrix = [p + q + s + t, p - q + s - t, p + q - s - t, p - q - s + t];
        for (i, line) in self.room.iter_mut().enumerate() {
            line.write(drives[i] * 0.30 + matrix[i] * feedback);
        }
        [
            l + a * echo + (p + s * 0.85 - t * 0.45) * space,
            r + b * echo + (q + t * 0.85 - s * 0.45) * space,
        ]
    }
}
