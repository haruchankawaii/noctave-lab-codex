//! Only the desks used in the current score render audio. A solo program runs
//! its original signal path, so reopening a session does not add another hall.
use crate::{
    bank::Library,
    contract::LEGACY,
    effects::Space,
    gallery::Gallery,
    patch::{GALLERY_START, P, Patch},
    percussion,
    scenes::{Desk, SCORES, Staff},
    strings, voices, winds,
};
use std::{io, sync::Arc};

pub struct Engine {
    pub patch: Patch,
    pub monitor: Option<Arc<crate::monitor::Monitor>>,
    audition: Option<i16>,
    _library: Arc<Library>,
    strings: Box<strings::engine::Strings>,
    winds: Box<winds::engine::Winds>,
    brass: Box<winds::engine::Winds>,
    voices: Box<voices::engine::Voices>,
    drums: Box<percussion::engine::Percussion>,
    gallery: Box<Gallery>,
    levels: [f32; 5],
    stage: Stage,
    rate: f32,
    route: Route,
    expression: f32,
    slew: f32,
}

#[derive(Clone, Copy)]
enum Route {
    Direct(Desk, usize),
    Gallery(usize),
    Score(&'static [Staff]),
}
impl Route {
    fn new(id: usize) -> Self {
        match id {
            0..32 => Self::Score(SCORES[id].parts),
            32..112 => Self::Direct(Desk::Strings, 0),
            112..219 => Self::Direct(Desk::Winds, 1),
            219..299 => Self::Direct(Desk::Voices, 2),
            299..408 => Self::Direct(Desk::Percussion, 3),
            _ => Self::Gallery(id - GALLERY_START),
        }
    }
}

macro_rules! play {
    ($e:expr,$desk:expr,$method:ident($($a:expr),*))=>{
        match $desk {
            Desk::Strings=>$e.strings.$method($($a),*),
            Desk::Winds=>$e.winds.$method($($a),*),
            Desk::Brass=>$e.brass.$method($($a),*),
            Desk::Voices=>$e.voices.$method($($a),*),
            Desk::Percussion=>$e.drums.$method($($a),*),
            Desk::Gallery=>$e.gallery.$method($($a),*),
        }
    }
}

impl Engine {
    pub fn new(bank: Arc<Library>, rate: f32) -> Self {
        let mut engine = Self {
            patch: Patch::from_program(0),
            monitor: None,
            audition: None,
            strings: Box::new(strings::engine::Strings::new(bank.strings.clone(), rate)),
            winds: Box::new(winds::engine::Winds::new(bank.winds.clone(), rate)),
            brass: Box::new(winds::engine::Winds::new(bank.winds.clone(), rate)),
            voices: Box::new(voices::engine::Voices::new(bank.voices.clone(), rate)),
            drums: Box::new(percussion::engine::Percussion::new(
                bank.percussion.clone(),
                rate,
            )),
            gallery: Box::new(Gallery::new(bank.gallery.clone(), rate)),
            _library: bank,
            levels: [1.; 5],
            stage: Stage::new(rate),
            rate,
            route: Route::new(0),
            expression: 1.,
            slew: 1. - (-100. / rate).exp(),
        };
        engine.load_patch(engine.patch);
        engine
    }
    pub fn prepare(&mut self, rate: f32) -> io::Result<()> {
        if !(8000. ..=384000.).contains(&rate) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        if self.rate != rate {
            self.strings.prepare(rate)?;
            self.winds.prepare(rate)?;
            self.brass.prepare(rate)?;
            self.voices.prepare(rate)?;
            self.drums.prepare(rate)?;
            self.stage = Stage::new(rate);
            self.slew = 1. - (-100. / rate).exp();
            self.rate = rate;
        }
        self.load_patch(self.patch);
        Ok(())
    }
    pub fn preview_block(&mut self, offline: bool) {
        let Some(monitor) = &self.monitor else { return };
        if offline {
            monitor.stop();
            if self.audition.is_some() {
                self.reset();
            }
            return;
        }
        let command = monitor.command();
        let next = command.map(|c| c.0);
        if next == self.audition {
            return;
        }
        if let Some(key) = self.audition.take() {
            self.note_off(key, 15, i32::MAX);
        }
        self.audition = next;
        if let Some((key, vel)) = command {
            self.note_on(key, 15, i32::MAX, vel, 0.);
        }
    }
    fn clear_keys(&mut self) {
        self.audition = None;
        if let Some(monitor) = &self.monitor {
            monitor.clear();
        }
    }
    pub fn reset(&mut self) {
        self.clear_keys();
        self.expression = self.patch.unit(P::Expression);
        match self.route {
            Route::Direct(d, _) => play!(self, d, reset()),
            Route::Gallery(_) => {
                self.gallery.reset();
                self.stage.reset();
            }
            Route::Score(parts) => {
                for part in parts {
                    play!(self, part.desk, reset());
                }
                self.stage.reset();
            }
        }
    }
    pub fn load_patch(&mut self, p: Patch) {
        self.clear_keys();
        self.patch = p;
        self.expression = p.unit(P::Expression);
        self.route = Route::new(p.program());
        self.levels = crate::patch::PARTS.map(|id| p.plain(id));
        match self.route {
            Route::Direct(d, i) => match d {
                Desk::Strings => self.strings.load_patch(strings::patch::Patch(p.project(i))),
                Desk::Winds => self.winds.load_patch(winds::patch::Patch(p.project(i))),
                Desk::Voices => self.voices.load_patch(voices::patch::Patch(p.project(i))),
                Desk::Percussion => self
                    .drums
                    .load_patch(percussion::patch::Patch(p.project(i))),
                _ => unreachable!(),
            },
            Route::Gallery(i) => {
                self.gallery.load(i, self.rate, p);
                self.stage.load(p);
            }
            Route::Score(parts) => {
                for part in parts {
                    self.staff(*part, None);
                }
                self.stage.load(p);
            }
        }
    }

    fn staff(&mut self, part: Staff, change: Option<usize>) {
        let (desk, index) = (part.desk, part.program);
        let family = match desk {
            Desk::Strings => 0,
            Desk::Winds | Desk::Brass => 1,
            Desk::Voices => 2,
            Desk::Percussion => 3,
            Desk::Gallery => {
                let mut sub = Patch::from_program(index + GALLERY_START);
                for id in [
                    P::Bend,
                    P::BendRange,
                    P::Pedal,
                    P::Wheel,
                    P::Hold,
                    P::Dynamics,
                ] {
                    sub.0[id as usize] = self.patch.unit(id);
                }
                sub.set(P::Release, self.patch.plain(P::Release));
                sub.set(P::Attack, self.patch.plain(P::Attack));
                if change.is_none() {
                    self.gallery.load(index, self.rate, sub);
                } else {
                    self.gallery.refresh(sub);
                }
                return;
            }
        };
        let mut sub = Patch::from_program(LEGACY[family].first + index);
        // In a score the desks share a single acoustic space and expression
        // pedal. Leave their recorded attacks and individual level trims intact.
        sub.set(P::Room, 0.);
        sub.set(P::Echo, 0.);
        let attack = if desk == Desk::Voices {
            P::VoiceAttack
        } else {
            P::Attack
        };
        sub.set(attack, sub.plain(attack) + self.patch.plain(P::Attack) - 1.);
        sub.set(P::Release, self.patch.plain(P::Release));
        for id in [P::Hold, P::BendRange, P::Bend, P::Wheel, P::Pedal] {
            sub.0[id as usize] = self.patch.unit(id);
        }
        sub.0[P::Dynamics as usize] =
            (sub.unit(P::Dynamics) + self.patch.unit(P::Dynamics) - 0.5).clamp(0., 1.);
        if let Some(id) = change {
            let dest = if id == P::Attack as usize {
                attack as usize
            } else {
                id
            };
            if let Some(local) = local_id(family, dest) {
                self.forward(desk, local, sub.0[dest]);
            }
            return;
        }
        match desk {
            Desk::Strings => self
                .strings
                .load_patch(strings::patch::Patch(sub.project(0))),
            Desk::Winds => self.winds.load_patch(winds::patch::Patch(sub.project(1))),
            Desk::Brass => self.brass.load_patch(winds::patch::Patch(sub.project(1))),
            Desk::Voices => self.voices.load_patch(voices::patch::Patch(sub.project(2))),
            Desk::Percussion => self
                .drums
                .load_patch(percussion::patch::Patch(sub.project(3))),
            Desk::Gallery => unreachable!(),
        }
    }

    fn forward(&mut self, d: Desk, id: usize, v: f32) {
        match d {
            Desk::Strings => self.strings.parameter(id, v),
            Desk::Winds => self.winds.parameter(id, v),
            Desk::Brass => self.brass.parameter(id, v),
            Desk::Voices => self.voices.parameter(id, v),
            Desk::Percussion => self.drums.parameter(id, v),
            Desk::Gallery => {}
        }
    }

    pub fn parameter(&mut self, id: usize, value: f32) {
        if !self.patch.apply(id, value) {
            return;
        }
        if id == P::Program as usize {
            self.load_patch(self.patch);
            return;
        }
        match self.route {
            Route::Direct(d, i) => {
                if let Some(local) = local_id(i, id) {
                    self.forward(d, local, self.patch.0[id]);
                }
            }
            Route::Gallery(_) => {
                self.gallery.refresh(self.patch);
                self.stage.refresh(self.patch);
            }
            Route::Score(parts) => {
                if [
                    P::Attack,
                    P::Hold,
                    P::Release,
                    P::BendRange,
                    P::Bend,
                    P::Wheel,
                    P::Pedal,
                    P::Dynamics,
                ]
                .iter()
                .any(|p| *p as usize == id)
                {
                    for part in parts {
                        self.staff(*part, Some(id));
                    }
                }
                self.stage.refresh(self.patch);
            }
        }
    }
    pub fn note_on(&mut self, key: i16, ch: i16, id: i32, vel: f32, cents: f32) {
        if !(0..128).contains(&key) || !vel.is_finite() || !cents.is_finite() {
            return;
        }
        if vel <= 0. {
            self.note_off(key, ch, id);
            return;
        }
        if let Some(monitor) = &self.monitor {
            monitor.set(key, true);
        }
        let vel = vel.min(1.);
        let cents = cents.clamp(-120., 120.);
        match self.route {
            Route::Direct(d, _) => play!(self, d, note_on(key, ch, id, vel, cents)),
            Route::Gallery(_) => self.gallery.note_on(key, ch, id, vel, cents),
            Route::Score(parts) => {
                for part in parts {
                    if let Some((pitch, v)) = part.route(key, vel) {
                        play!(self, part.desk, note_on(pitch, ch, id, v, cents));
                    }
                }
            }
        }
    }
    pub fn note_off(&mut self, key: i16, ch: i16, id: i32) {
        if !(0..128).contains(&key) {
            return;
        }
        if let Some(monitor) = &self.monitor {
            monitor.set(key, false);
        }
        match self.route {
            Route::Direct(d, _) => play!(self, d, note_off(key, ch, id)),
            Route::Gallery(_) => self.gallery.note_off(key, ch, id),
            Route::Score(parts) => {
                for part in parts {
                    if (part.lo..=part.hi).contains(&key) {
                        play!(self, part.desk, note_off(key + part.transpose, ch, id));
                    }
                }
            }
        }
    }
    #[inline]
    pub fn sample(&mut self) -> [f32; 2] {
        self.expression += (self.patch.unit(P::Expression) - self.expression) * self.slew;
        match self.route {
            Route::Direct(d, _) => {
                let out = play!(self, d, sample());
                if matches!(d, Desk::Voices | Desk::Strings) {
                    out.map(|v| v * self.expression)
                } else {
                    out
                }
            }
            Route::Gallery(_) => self.stage.render(self.gallery.sample(), self.expression),
            Route::Score(parts) => {
                let mut sum = [0.; 2];
                for (i, part) in parts.iter().enumerate() {
                    let target = if self.patch.unit(crate::patch::PARTS[i]) >= 0.5 {
                        1.
                    } else {
                        0.
                    };
                    let level = &mut self.levels[i];
                    *level += (target - *level) * self.slew;
                    if level.abs() < 1e-8 {
                        *level = 0.;
                    }
                    let mut f = play!(self, part.desk, sample());
                    if part.desk == Desk::Gallery {
                        f = f.map(|x| x * 0.38);
                    }
                    sum[0] += f[0] * *level * part.gain * (1. - part.pan.max(0.));
                    sum[1] += f[1] * *level * part.gain * (1. + part.pan.min(0.));
                }
                self.stage.render(sum, self.expression)
            }
        }
    }
}

fn local_id(family: usize, id: usize) -> Option<usize> {
    LEGACY[family].ids.iter().position(|&p| p as usize == id)
}

struct Stage {
    hall: Space,
    low: [f32; 2],
    filter: f32,
    glide: f32,
    current: [f32; 5],
    target: [f32; 5],
    time: f32,
}
impl Stage {
    fn new(rate: f32) -> Self {
        Self {
            hall: Space::new(rate),
            low: [0.; 2],
            filter: 1. - (-std::f32::consts::TAU * 1800. / rate).exp(),
            glide: 1. - (-80. / rate).exp(),
            current: [0.; 5],
            target: [0.; 5],
            time: 320.,
        }
    }
    fn reset(&mut self) {
        self.hall.reset();
        self.low = [0.; 2];
        self.current = self.target;
    }
    fn refresh(&mut self, p: Patch) {
        let gain = 10_f32.powf(p.plain(P::Output) * 0.05);
        let motion = p.unit(P::Wheel);
        self.target = [
            gain * (1. + 0.2 * motion),
            p.plain(P::Width) * 0.01,
            p.plain(P::Tone) * 0.008 + 0.34 * motion,
            p.plain(P::Room) * 0.01,
            p.plain(P::Echo) * 0.01,
        ];
        self.time = p.plain(P::Time);
        self.hall.decay(p.plain(P::Decay));
    }
    fn load(&mut self, p: Patch) {
        self.refresh(p);
        self.reset();
    }
    #[inline]
    fn render(&mut self, mut input: [f32; 2], expression: f32) -> [f32; 2] {
        for (current, target) in self.current.iter_mut().zip(self.target) {
            *current += (target - *current) * self.glide;
        }
        let [gain, width, tone, room, echo] = self.current;
        for (x, low) in input.iter_mut().zip(&mut self.low) {
            *low += (*x - *low) * self.filter;
            if low.abs() < 1e-16 {
                *low = 0.;
            }
            *x += (*x - *low) * tone;
        }
        let [l, r] = self.hall.process(input, room, echo, self.time);
        let mid = (l + r) * 0.5;
        let side = (l - r) * width * 0.5;
        [mid + side, mid - side].map(|v| {
            let x = v * gain * expression;
            let excess = x.abs() - 0.82;
            if excess <= 0. {
                x
            } else {
                (0.82 + excess / (1. + excess / 0.17)).copysign(x)
            }
        })
    }
}
