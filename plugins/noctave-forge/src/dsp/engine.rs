use super::*;
#[derive(Clone, Copy, Default)]
struct Frame {
    dry: [f32; 2],
    front: [Front; 2],
}
pub(crate) struct Prepared {
    pub(crate) files: Assets,
    cabs: Cabs,
    neural: Option<Neural>,
}
impl Prepared {
    pub(crate) fn new(r: f32, files: &Assets) -> Result<Self, String> {
        let cabs = Cabs::new(r, files)?;
        let neural = Neural::new(&files.capture, r)?;
        Ok(Self {
            files: files.clone(),
            cabs,
            neural,
        })
    }
}
pub struct Engine {
    pub patch: Patch,
    sm: Patch,
    smoothing: bool,
    r: f32,
    channels: [Channel; 2],
    stock: Prepared,
    strings: Strings,
    tone: Correction,
    tempo: f32,
    fade: f32,
    frozen: [f32; 2],
    last: [f32; 2],
    monitor: Option<Arc<Monitor>>,
    writer: Writer,
    rates: Rates,
    control: Vec<(Patch, Rates)>,
    alignment: Vec<Frame>,
    cursor: usize,
}
impl Engine {
    pub fn new(rate: f32) -> Self {
        let r = if rate.is_finite() {
            rate.clamp(8000., 384000.)
        } else {
            48000.
        };
        let p = Patch::defaults();
        let rates = Rates::new(&p, r);
        Self {
            patch: p,
            sm: p,
            smoothing: false,
            r,
            channels: [Channel::new(r), Channel::new(r)],
            stock: Prepared::new(r, &Assets::default()).expect("factory cabinets"),
            strings: Strings::new(r),
            tone: Correction::default(),
            tempo: 0.,
            fade: 1.,
            frozen: [0.; 2],
            last: [0.; 2],
            monitor: None,
            writer: Writer::default(),
            rates,
            control: vec![(p, rates); CHUNK],
            alignment: vec![Frame::default(); 256],
            cursor: 0,
        }
    }
    pub fn reset(&mut self) {
        for c in &mut self.channels {
            c.clear()
        }
        if let Some(n) = &mut self.stock.neural {
            n.reset()
        }
        self.sm = self.patch;
        self.rates = Rates::new(&self.patch, self.r);
        self.smoothing = false;
        self.last = [0.; 2];
        self.frozen = [0.; 2];
        self.fade = 1.;
        self.strings = Strings::new(self.r);
        self.tone = Correction::default();
        self.cursor = 0;
        self.alignment.fill(Frame::default());
        self.writer = Writer::default();
    }
    pub fn monitor(&mut self, mon: Arc<Monitor>) {
        self.monitor = Some(mon)
    }
    pub fn files(&self) -> &Assets {
        &self.stock.files
    }
    pub fn latency_frames(&self) -> usize {
        if self.patch.ix(NAM) == 1 && self.patch.ix(14) == 0 {
            self.capture_latency()
        } else {
            0
        }
    }
    pub(crate) fn capture_latency(&self) -> usize {
        self.stock.neural.as_ref().map_or(0, |n| n.latency)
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
            let mut engine = Self::new(r);
            engine.patch = self.patch;
            engine.monitor = self.monitor.take();
            let _ = engine.set_assets(self.files());
            *self = engine;
        }
        self.reset()
    }
    /// Control/prepare thread only. Failed loads leave both paths intact.
    pub fn set_assets(&mut self, files: &Assets) -> Result<(), String> {
        if self.stock.files.midi != files.midi
            && self.stock.files.ir == files.ir
            && self.stock.files.capture == files.capture
        {
            if !files.midi.valid() {
                return Err("Invalid controller map".into());
            }
            self.stock.files.midi = files.midi;
            return Ok(());
        }
        if self.files() != files {
            self.replace(Prepared::new(self.r, files)?);
        }
        Ok(())
    }
    pub(crate) fn replace(&mut self, next: Prepared) -> Prepared {
        self.frozen = self.last;
        self.fade = 0.;
        self.alignment.fill(Frame::default());
        self.cursor = 0;
        for c in &mut self.channels {
            for h in &mut c.heads {
                h.reset();
            }
        }
        std::mem::replace(&mut self.stock, next)
    }
    pub fn transport(&mut self, b: f32, _: (i32, i32)) {
        self.tempo = if b.is_finite() {
            b.clamp(40., 240.)
        } else {
            0.
        }
    }
    pub fn set_patch(&mut self, p: Patch) {
        if p == self.patch || !p.check() {
            return;
        }
        if [
            0, 1, 15, 16, 20, 21, 57, 58, 59, 60, 66, 69, 73, 77, DROP, PICK, DOUBLE, IR_A, IR_B,
            NAM, NAM_CAB, 132, 133, 134, 135,
        ]
        .iter()
        .any(|&i| p.ix(i) != self.patch.ix(i))
        {
            self.frozen = self.last;
            self.fade = 0.;
        }
        if p.ix(NAM) != self.patch.ix(NAM) {
            if let Some(n) = &mut self.stock.neural {
                n.reset()
            }
            self.alignment.fill(Frame::default());
            self.cursor = 0;
        }
        if p.ix(14) != self.patch.ix(14) {
            self.reset()
        }
        self.patch = p;
        self.smoothing = true;
    }
    pub fn set_param(&mut self, i: usize, v: f32) {
        let mut p = self.patch;
        if set_parameter(&mut p, i, v) {
            self.set_patch(p)
        }
    }
    fn smooth(&mut self) {
        if !self.smoothing {
            return;
        }
        self.smoothing = false;
        for (i, par) in PARAMS.iter().enumerate() {
            let target = self.patch.0[i];
            let d = target - self.sm.0[i];
            self.sm.0[i] = if par.steps() > 0 || d.abs() < 0.00001 {
                target
            } else {
                self.smoothing = true;
                self.sm.0[i] + d * (330. / self.r)
            };
        }
        self.rates = Rates::new(&self.sm, self.r);
    }
    pub fn process(&mut self, frames: &mut [[f32; 2]]) {
        for block in frames.chunks_mut(CHUNK) {
            self.block(block)
        }
    }
    fn block(&mut self, frames: &mut [[f32; 2]]) {
        let mut input = [[0.; 2]; CHUNK];
        for (dst, source) in input.iter_mut().zip(frames.iter()) {
            *dst = source.map(|x| if x.is_finite() { x.clamp(-8., 8.) } else { 0. })
        }
        if self.patch.ix(14) > 0 {
            frames.copy_from_slice(&input[..frames.len()]);
            if let Some(mon) = &self.monitor {
                self.writer.send(mon, self.r, &input, frames, 0.)
            }
            return;
        }
        let mut pre = [Frame::default(); CHUNK];
        let mut amp = [[0.; CHUNK]; 2];
        let neural = self.patch.ix(NAM) == 1 && self.stock.neural.is_some();
        let latency = self.latency_frames();
        let moving = self.smoothing;
        // Stage the DI and pre pedals. Non-neural paths and wet/dry share
        // the sample-rate conversion delay, including when both amps play.
        for j in 0..frames.len() {
            self.smooth();
            let q = &self.sm;
            if moving {
                self.control[j] = (*q, self.rates);
            }
            let dry = input[j];
            let track = self.strings.run((dry[0] + dry[1]) * 0.5, q);
            let front = [0, 1].map(|ch| {
                self.channels[ch].pre(dry[ch], q, self.r, ch as f32 * 2. - 1., track, &self.rates)
            });
            if neural {
                let drive = self.rates.nam_drive;
                for i in 0..2 {
                    amp[i][j] = (front[i].x * drive).clamp(-3., 3.)
                }
            }
            let mut f = Frame { dry, front };
            if latency > 0 {
                std::mem::swap(&mut f, &mut self.alignment[self.cursor]);
                self.cursor = (self.cursor + 1) % latency;
            }
            pre[j] = f;
        }
        if neural && let Some(n) = &mut self.stock.neural {
            n.process(&mut amp, frames.len(), self.patch.ix(13) == 0)
        }
        let mut reduction = 0f32;
        for (j, dest) in frames.iter_mut().enumerate() {
            let (q, rates) = if moving {
                (&self.control[j].0, &self.control[j].1)
            } else {
                (&self.sm, &self.rates)
            };
            let p = &q.0;
            let Frame { dry, front } = pre[j];
            let tempo = if self.tempo > 0. { self.tempo } else { q.v(90) };
            let pair = [self.channels[1].s[11], self.channels[0].s[11]];
            let mut pair = [0, 1].map(|i| {
                let replacement = if neural {
                    self.stock.neural.as_ref().map(|n| {
                        let direct = match q.ix(NAM_CAB) {
                            1 => false,
                            2 => true,
                            _ => n.full_rig,
                        };
                        (amp[i][j] * n.gain * rates.nam_gain[n.voicing], direct)
                    })
                } else {
                    None
                };
                self.channels[i].post(
                    front[i],
                    q,
                    self.r,
                    i,
                    &self.stock.cabs,
                    tempo,
                    pair[i],
                    replacement,
                    rates,
                )
            });
            self.tone.process(&mut pair, q, self.r);
            let [l, r] = pair;
            let mid = (l + r) * 0.5;
            let side = (l - r) * p[7];
            let gain = rates.out;
            self.fade = (self.fade + 170. / self.r).min(1.);
            let open = front[0].gate.max(front[1].gate);
            if dry[0].abs().max(dry[1].abs()) > 1e-5 {
                reduction = reduction.max(1. - open * open)
            }
            self.last = [0, 1].map(|i| {
                let v = (mid + if i == 0 { side } else { -side }) * gain;
                let safe = if v.abs() > 0.84 {
                    let limited = 0.84 + 0.15 * sat((v.abs() - 0.84) / 0.15);
                    reduction = reduction.max(1. - limited / v.abs());
                    v.signum() * limited
                } else {
                    v
                };
                let wet = if p[91] == 1. {
                    safe
                } else {
                    mix(dry[i], safe, p[91])
                };
                let out = if self.fade == 1. {
                    wet
                } else {
                    mix(self.frozen[i], wet, self.fade)
                };
                if out.is_finite() { out } else { 0. }
            });
            *dest = self.last;
        }
        if let Some(mon) = &self.monitor {
            self.writer.send(mon, self.r, &input, frames, reduction)
        }
    }
    pub fn tick(&mut self, mut raw: [f32; 2]) -> [f32; 2] {
        self.process(std::slice::from_mut(&mut raw));
        raw
    }
}
/// Used by the desktop preview worker and the Tone Match reference pass.
/// No signal is injected into an active native project or export.
pub fn render_take(
    id: usize,
    rate: u32,
    p: Patch,
    assets: &Assets,
) -> Result<Vec<[f32; 2]>, String> {
    if !(8000..=384000).contains(&rate) || id >= TAKES.len() {
        return Err("Invalid guitar preview".into());
    }
    let mut frames = dry_take(id, rate);
    let mut engine = Engine::new(rate as f32);
    engine.set_assets(assets)?;
    engine.set_patch(p);
    engine.reset();
    frames.resize(frames.len() + rate as usize * 3 / 4, [0.; 2]);
    engine.process(&mut frames);
    let fade = rate as usize / 7;
    for (k, x) in frames.iter_mut().rev().take(fade).enumerate() {
        *x = x.map(|v| v * k as f32 / fade as f32);
    }
    Ok(frames)
}
