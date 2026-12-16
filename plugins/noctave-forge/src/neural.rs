//! Path A can replace its analytic pre/power stages with a mono NAM
//! capture, evaluated independently for left and right. The block kernel
//! consumes only the frames offered by the host, including short tails.
use crate::{Capture, files::MAX_NAM};
use nam_rs::{Model, NamModel};
pub(crate) const CHUNK: usize = 128;
const RADIUS: usize = 16;
const PHASES: usize = 256;
const TAPS: usize = RADIUS * 2 + 1;
const HISTORY: usize = TAPS + 3;
const CAP: usize = CHUNK * 12 + 2;

pub(crate) fn parse(data: &[u8]) -> Result<NamModel, String> {
    if data.len() > MAX_NAM {
        return Err("NAM file exceeds 4 MB".into());
    }
    let bad = || String::from("Unsupported or oversized NAM network");
    // Do not allow an untrusted config to request unbounded delay lines or
    // prewarm work before inference validates its weights.
    fn check(v: &serde_json::Value, key: &str, depth: usize, cost: &mut u64) -> bool {
        use serde_json::Value::*;
        // Training dates, counters and long comments are not topology.
        if key == "metadata" {
            return true;
        }
        if depth > 32 {
            return false;
        }
        match v {
            Object(o) => {
                if o.contains_key("dilations") {
                    let n = |key: &str| o.get(key).and_then(|x| x.as_u64()).unwrap_or(1);
                    let channels = n("channels").max(n("bottleneck"));
                    let k = o
                        .get("kernel_sizes")
                        .and_then(|v| v.as_array())
                        .and_then(|a| a.iter().filter_map(|x| x.as_u64()).max())
                        .unwrap_or(n("kernel_size"));
                    let Some(d) = o["dilations"].as_array() else {
                        return false;
                    };
                    if d.len() > 64 || channels > 128 || k > 128 {
                        return false;
                    }
                    for n in d {
                        let Some(n) = n.as_u64() else { return false };
                        if n == 0 || n > 32768 {
                            return false;
                        }
                        *cost += k * channels * n;
                    }
                }
                o.iter().all(|(k, v)| check(v, k, depth + 1, cost))
            }
            Array(a) => {
                if key == "weights" {
                    return a.len() <= 250_000
                        && a.iter().all(|x| x.as_f64().is_some_and(|x| x.abs() <= 1e6));
                }
                a.len() <= 256 && a.iter().all(|v| check(v, key, depth + 1, cost))
            }
            Number(n) => {
                let v = n.as_f64().unwrap_or(f64::INFINITY).abs();
                v <= match key {
                    "hidden_size" | "channels" | "input_size" | "in_channels" | "out_channels"
                    | "condition_size" | "head_size" | "bottleneck" | "groups" | "kernel_sizes"
                    | "kernel_size" => 128.,
                    "num_layers" => 8.,
                    "receptive_field" => 8192.,
                    "sample_rate" => 96000.,
                    _ => 1e6,
                }
            }
            _ => true,
        }
    }
    let json: serde_json::Value = serde_json::from_slice(data).map_err(|_| "Invalid NAM file")?;
    let mut cost = 0;
    if !check(&json, "", 0, &mut cost) || cost > 4_000_000 {
        return Err(bad());
    }
    let file = NamModel::from_slice(data).map_err(|e| format!("Cannot load NAM · {e}"))?;
    if !(32000.0..=96000.0).contains(&file.expected_sample_rate()) {
        return Err("NAM must use 32–96 kHz".into());
    }
    Ok(file)
}
pub(crate) fn build(bytes: &[u8]) -> Result<Model, String> {
    Model::from_nam(&parse(bytes)?).map_err(|e| format!("Cannot run NAM · {e}"))
}

// Causal polyphase SRC in both directions. Time is counted in source frames
// using integer ticks, so host block partitioning cannot change the phase.
struct Converter {
    src: u64,
    dst: u64,
    ticks: u64,
    delay: f64,
    hist: [f32; 2 * HISTORY],
    pos: usize,
    table: Vec<[f32; TAPS]>,
}
impl Converter {
    fn new(src: u32, dst: u32, extra: f64) -> Self {
        let cutoff = (dst as f64 / src as f64).min(1.) * 0.933;
        let table = (0..=PHASES)
            .map(|p| {
                let mut a = [0.; TAPS];
                for (k, h) in a.iter_mut().enumerate() {
                    let t = k as f64 - RADIUS as f64 - p as f64 / PHASES as f64;
                    let arg = std::f64::consts::PI * t;
                    let w = (0.5 + 0.5 * (arg / (RADIUS as f64 + 1.)).cos()).powi(2);
                    *h = if arg.abs() < 1e-9 {
                        cutoff
                    } else {
                        w * (arg * cutoff).sin() / arg
                    } as f32;
                }
                let sum = a.iter().sum::<f32>();
                a.iter_mut().for_each(|x| *x /= sum);
                a
            })
            .collect();
        Self {
            src: src as u64,
            dst: dst as u64,
            ticks: 0,
            delay: extra,
            hist: [0.; 2 * HISTORY],
            pos: 0,
            table,
        }
    }
    fn reset(&mut self) {
        self.hist.fill(0.);
        self.pos = 0;
        self.ticks = 0
    }
    fn push(&mut self, x: f32) {
        self.pos = if self.pos == 0 {
            HISTORY - 1
        } else {
            self.pos - 1
        };
        self.hist[self.pos] = x;
        self.hist[self.pos + HISTORY] = x;
    }
    fn read(&self, back: f64) -> f32 {
        let d = back + self.delay;
        let row = &self.table[(d.fract() * PHASES as f64).round() as usize];
        let index = self.pos + d as usize;
        let samples = &self.hist[index..index + TAPS];
        let mut acc = [0.; 8];
        for j in 0..4 {
            for i in 0..8 {
                acc[i] += row[j * 8 + i] * samples[j * 8 + i];
            }
        }
        acc.into_iter().sum::<f32>() + row[32] * samples[32]
    }
    fn input(&mut self, input: &[f32], out: &mut [f32]) -> usize {
        let mut n = 0;
        for &x in input {
            self.push(x);
            self.ticks += self.dst;
            while self.ticks >= self.src {
                self.ticks -= self.src;
                out[n] = self.read(self.ticks as f64 / self.dst as f64);
                n += 1;
            }
        }
        n
    }
    fn output(&mut self, input: &[f32], out: &mut [f32]) {
        let mut pos = 0;
        for y in out {
            self.ticks += self.src;
            while self.ticks >= self.dst {
                self.ticks -= self.dst;
                self.push(input[pos]);
                pos += 1;
            }
            // Most recent available source sample is floor(current time).
            *y = self.read(1. - self.ticks as f64 / self.dst as f64);
        }
        debug_assert_eq!(pos, input.len());
    }
}
struct Voice {
    model: Model,
    converters: Option<(Converter, Converter)>,
    buffer: Vec<f32>,
    dc: [f32; 2],
    dc_filter: f32,
    started: bool,
}
pub(crate) fn latency(rate: u32, model: u32) -> usize {
    if rate == model {
        0
    } else {
        (RADIUS as f64 + (RADIUS + 1) as f64 * rate as f64 / model as f64).ceil() as usize
    }
}
impl Voice {
    fn new(model: Model, rate: u32, mr: u32) -> Self {
        let converters = (mr != rate).then(|| {
            let extra = latency(rate, mr) as f64
                - RADIUS as f64
                - (RADIUS + 1) as f64 * rate as f64 / mr as f64;
            (
                Converter::new(rate, mr, extra),
                Converter::new(mr, rate, 0.),
            )
        });
        Self {
            model,
            converters,
            buffer: vec![0.; CAP],
            dc: [0.; 2],
            dc_filter: 0.9988f32.powf(48000. / rate as f32),
            started: false,
        }
    }
    fn reset(&mut self) {
        if let Some((a, b)) = &mut self.converters {
            a.reset();
            b.reset();
        }
        self.model.reset();
        self.dc = [0.; 2];
        self.started = false;
    }
    fn process(&mut self, input: &mut [f32], live: bool) {
        // Trained offsets must not create a click on a silent channel. Start
        // at the first sounding frame, independent of host block boundaries.
        let input = if self.started {
            input
        } else {
            let Some(start) = input.iter().position(|v| *v != 0.) else {
                return;
            };
            self.started = true;
            &mut input[start..]
        };
        if let Some(bank) = self.model.as_slimmable_mut() {
            let index = if live { 0 } else { bank.len() - 1 };
            if bank.active_index() != index {
                bank.select_and_reset(index)
            }
        }
        if let Some((a, b)) = &mut self.converters {
            let n = a.input(input, &mut self.buffer);
            let frames = &mut self.buffer[..n];
            if !frames.is_empty() {
                self.model.process_buffer(frames)
            }
            b.output(frames, input)
        } else {
            self.model.process_buffer(input)
        }
        for x in input {
            let current = if x.is_finite() {
                x.clamp(-10., 10.)
            } else {
                0.
            };
            self.dc[1] = current - self.dc[0] + self.dc_filter * self.dc[1];
            self.dc[0] = current;
            *x = self.dc[1];
        }
    }
}
pub(crate) struct Neural {
    voices: [Voice; 2],
    pub full_rig: bool,
    pub latency: usize,
    pub gain: f32,
    pub voicing: usize,
}
impl Neural {
    pub fn new(capture: &Capture, rate: f32) -> Result<Option<Self>, String> {
        let Some(bytes) = capture.bytes() else {
            return Ok(None);
        };
        let config = parse(bytes)?;
        let mr = config.expected_sample_rate().round() as u32;
        let make = || {
            Model::from_nam(&config)
                .map(|m| Voice::new(m, rate as u32, mr))
                .map_err(|e| format!("Cannot run NAM · {e}"))
        };
        let loud = config
            .metadata
            .as_ref()
            .and_then(|m| m["loudness"].as_f64())
            .filter(|v| v.is_finite())
            .unwrap_or(-16.);
        let gain = 10f32.powf(((-10. - loud as f32) * 0.05).clamp(-0.6, 1.));
        // Imported copies of a bundled capture retain the same calibration.
        let voicing = if Capture::Clean.bytes() == Some(bytes) {
            1
        } else if Capture::Driven.bytes() == Some(bytes) {
            2
        } else {
            0
        };
        Ok(Some(Self {
            voices: [make()?, make()?],
            full_rig: capture.has_cab(),
            latency: latency(rate as u32, mr),
            gain,
            voicing,
        }))
    }
    pub fn reset(&mut self) {
        for voice in &mut self.voices {
            voice.reset()
        }
    }
    pub fn process(&mut self, sides: &mut [[f32; CHUNK]; 2], n: usize, live: bool) {
        for (side, voice) in sides.iter_mut().zip(&mut self.voices) {
            voice.process(&mut side[..n], live);
        }
    }
}
