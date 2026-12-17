//! Additional acoustic performances. Zones are in concert pitch throughout.
//! The organ switches to its recorded pedal division below the manuals.
use crate::{
    bank::{Bank, Mapping, RATE, Sample},
    patch::{Family, P, Patch},
};
use std::sync::Arc;

#[derive(Clone, Copy)]
struct Rank {
    source: usize,
    low: i16,
    high: i16,
    transpose: i16,
    gain: f32,
}

const fn rank(source: usize, low: i16, high: i16, transpose: i16, gain: f32) -> Rank {
    Rank {
        source,
        low,
        high,
        transpose,
        gain,
    }
}

pub struct Program {
    pub name: &'static str,
    pub category: &'static str,
    pub family: Family,
    pub low: i16,
    pub high: i16,
    ranks: &'static [Rank],
    release: f32,
    room: f32,
}

impl Program {
    pub fn apply(&self, p: &mut Patch) {
        let source = self.ranks[0].source;
        p.set(
            P::Attack,
            match source {
                11..=14 => 12.,
                15 => 5.,
                _ => 0.5,
            },
        );
        p.set(P::Release, self.release);
        p.set(P::Room, self.room);
        p.set(
            P::Decay,
            match source {
                11..=14 => 3650.,
                15 | 16 => 1450.,
                _ => 2350.,
            },
        );
        p.set(
            P::Dynamics,
            if (11..=14).contains(&source) {
                38.
            } else {
                62.
            },
        );
        p.set(
            P::Output,
            match source {
                5 => -12.,
                11..=14 => -11.,
                _ => -8.,
            },
        );
    }
}

use Family::{Harp, Keys, Mallets, Strings};
macro_rules! patch {
    ($name:literal,$category:literal,$family:ident,$low:literal,$high:literal,$release:literal,$room:literal,$($rank:expr),+) => {
        Program{name:$name,category:$category,family:$family,low:$low,high:$high,
            release:$release,room:$room,ranks:&[$($rank),+]}
    }
}

// Rank numbers refer to the versioned recording manifest. Register offsets are
// used only for intentionally doubled parts; the first rank is concert pitch.
#[rustfmt::skip]
pub const PROGRAMS:[Program;24]=[
    patch!("Concert Harp","Pedal harp",Harp,24,103,2420.,18.,rank(1,24,103,0,1.)),
    patch!("Folk Harp","Lever harp",Harp,33,94,1860.,12.,rank(2,33,94,0,1.)),
    patch!("French Harpsichord","Harpsichord",Keys,26,86,134.,10.,rank(3,26,86,0,1.)),
    patch!("Concert Marimba","Rosewood",Mallets,38,96,1280.,15.,rank(4,38,96,0,1.)),
    patch!("Orchestral Glockenspiel","Metal bars",Mallets,70,108,2600.,17.,rank(5,70,108,0,1.)),
    patch!("Tubular Bells","Chimes",Mallets,60,91,3750.,23.,rank(6,60,91,0,1.)),
    patch!("Vibraphone Felt","Soft mallets",Mallets,48,91,515.,14.,rank(7,48,91,0,1.)),
    patch!("Vibraphone Hard","Hard mallets",Mallets,48,91,430.,11.,rank(8,48,91,0,1.)),
    patch!("Xylophone Soft","Soft mallets",Mallets,60,108,770.,15.,rank(9,60,108,0,1.)),
    patch!("Xylophone Hard","Hard mallets",Mallets,60,108,550.,9.,rank(10,60,108,0,1.)),
    patch!("Chapel Organ","Quiet pipes",Keys,24,96,310.,21.,rank(11,36,96,0,1.),rank(13,24,35,0,0.85)),
    patch!("Grand Organ","Open pipes",Keys,24,96,340.,22.,rank(12,36,96,0,1.),rank(14,24,35,0,0.85)),
    patch!("Cathedral Plenum","Full organ",Keys,24,96,438.,29.,rank(12,36,96,0,0.73),rank(11,43,84,12,0.34),rank(14,24,35,0,0.85),rank(14,36,60,-12,0.46)),
    patch!("Double Bass 1958 Arco","Bowed bass",Strings,21,72,368.,9.,rank(15,21,72,0,1.)),
    patch!("Double Bass 1958 Pizz","Plucked bass",Strings,21,64,1080.,8.,rank(16,21,64,0,1.)),
    patch!("Harp Duet","Two harps",Harp,24,103,2150.,22.,rank(1,24,103,0,0.74),rank(2,36,91,0,0.59)),
    patch!("Harp and Silver","Harp & glockenspiel",Harp,26,101,3160.,24.,rank(1,26,101,0,0.93),rank(5,54,95,12,0.24)),
    patch!("Celestial Chimes","Harp & bells",Harp,35,93,3450.,28.,rank(2,35,93,0,0.82),rank(6,55,79,12,0.33)),
    patch!("Two Manuals","Octave harpsichord",Keys,26,86,162.,15.,rank(3,26,86,0,0.87),rank(3,36,71,12,0.44)),
    patch!("Continuo","Harpsichord & bass",Keys,24,86,374.,14.,rank(3,30,86,0,0.79),rank(16,24,53,0,0.71)),
    patch!("Nave and Chancel","Organ & bells",Keys,24,96,1035.,28.,rank(11,36,96,0,0.92),rank(13,24,35,0,0.84),rank(6,57,88,0,0.40)),
    patch!("Marimba and Glass","Wood & metal",Mallets,40,96,1500.,19.,rank(4,40,96,0,0.83),rank(7,48,89,0,0.44)),
    patch!("Mallet Quartet","Four registers",Mallets,34,108,1130.,17.,rank(4,34,74,0,0.80),rank(8,54,81,0,0.47),rank(9,66,103,0,0.50),rank(5,80,108,0,0.61)),
    patch!("Bass and Rosewood","Pizzicato & marimba",Strings,21,92,925.,12.,rank(16,21,61,0,0.84),rank(4,38,92,0,0.64)),
];

#[derive(Clone, Copy)]
struct Voice {
    key: i16,
    channel: i16,
    id: i32,
    sample: Sample,
    position: f64,
    step: f64,
    gain: f32,
    amp: f32,
    released: bool,
    fade: bool,
    hold: usize,
    last: [f32; 2],
}

pub struct Gallery {
    bank: Arc<Bank>,
    rate: f32,
    program: usize,
    voices: [Option<Voice>; 64],
    takes: [[u8; 128]; 17],
    residual: [f32; 2],
    attack: f32,
    release: f32,
    hold: usize,
    pedal: bool,
    dynamics: f32,
    bend: f64,
    target: f64,
    slew: f64,
}

impl Gallery {
    pub fn new(bank: Arc<Bank>, rate: f32) -> Self {
        Self {
            bank,
            rate,
            program: 0,
            voices: [None; 64],
            takes: [[0; 128]; 17],
            residual: [0.; 2],
            attack: 1.,
            release: 0.,
            hold: 0,
            pedal: false,
            dynamics: 0.5,
            bend: 1.,
            target: 1.,
            slew: 0.,
        }
    }
    pub fn reset(&mut self) {
        self.voices.fill(None);
        self.takes.fill([0; 128]);
        self.residual = [0.; 2];
        self.bend = self.target;
    }
    pub fn load(&mut self, index: usize, rate: f32, p: Patch) {
        self.program = index;
        self.rate = rate;
        self.refresh(p);
        self.reset();
    }
    pub fn refresh(&mut self, p: Patch) {
        self.dynamics = p.unit(P::Dynamics);
        self.attack = 1000. / (p.plain(P::Attack) * self.rate);
        self.release = (-6907.755 / (p.plain(P::Release) * self.rate)).exp();
        self.hold = (p.plain(P::Hold) * 0.001 * self.rate) as usize;
        self.pedal = p.unit(P::Pedal) >= 0.5;
        let bend =
            (p.unit(P::Bend) - crate::winds::patch::BEND_CENTER) * 2. * p.plain(P::BendRange);
        self.target = 2f64.powf(f64::from(bend) / 12.);
        self.slew = 1. - (-600. / f64::from(self.rate)).exp();
    }
    pub fn note_on(&mut self, pitch: i16, channel: i16, id: i32, velocity: f32, cents: f32) {
        for rank in PROGRAMS[self.program].ranks {
            if !(rank.low..=rank.high).contains(&pitch) {
                continue;
            }
            let key = (pitch + rank.transpose) as u8;
            let seq = &mut self.takes[rank.source][key as usize];
            let attack = velocity.clamp(0.01, 1.);
            let vel = (attack * 127.).round() as u8;
            let Some(sample) =
                self.bank
                    .select(rank.source, key, vel, *seq as usize, Mapping::Chromatic)
            else {
                continue;
            };
            *seq = seq.wrapping_add(1);
            let delta = f64::from(key) - f64::from(sample.root) + f64::from(cents) * 0.01;
            let step = sample.tune * RATE / f64::from(self.rate) * 2f64.powf(delta / 12.);
            // The sampled pedal organ is pressure independent. A soft touch
            // on a bowed or struck instrument should have a much wider range.
            let touch = if (11..=14).contains(&rank.source) {
                0.26
            } else {
                1.
            };
            let gain = rank.gain * attack.powf((0.33 + 1.48 * self.dynamics) * touch);
            let voice = Voice {
                key: pitch,
                channel,
                id,
                sample,
                position: 0.,
                step,
                gain,
                amp: 0.,
                released: false,
                fade: false,
                hold: self.hold,
                last: [0.; 2],
            };
            let slot = self
                .voices
                .iter()
                .position(Option::is_none)
                .unwrap_or_else(|| {
                    self.voices
                        .iter()
                        .enumerate()
                        .min_by(|(_, a), (_, b)| {
                            let score =
                                |v: Voice| v.gain * v.amp + if v.released { 0. } else { 1. };
                            score(a.unwrap()).total_cmp(&score(b.unwrap()))
                        })
                        .unwrap()
                        .0
                });
            if let Some(old) = self.voices[slot].replace(voice) {
                for (tail, sample) in self.residual.iter_mut().zip(old.last) {
                    *tail += sample;
                }
            }
        }
    }
    pub fn note_off(&mut self, pitch: i16, channel: i16, id: i32) {
        for voice in self.voices.iter_mut().flatten() {
            if voice.channel == channel
                && if id >= 0 {
                    voice.id == id
                } else {
                    voice.key == pitch
                }
            {
                voice.released = true;
            }
        }
    }
    #[inline]
    pub fn sample(&mut self) -> [f32; 2] {
        let mut out = self.residual;
        for v in &mut self.residual {
            *v = if v.abs() < 1e-7 { 0. } else { *v * 0.985 };
        }
        self.bend += (self.target - self.bend) * self.slew;
        for slot in &mut self.voices {
            let Some(v) = slot else { continue };
            if v.released && !self.pedal {
                if v.hold == 0 {
                    v.fade = true
                } else {
                    v.hold -= 1
                }
            }
            if v.fade {
                v.amp *= self.release;
                if v.amp < 1e-5 {
                    *slot = None;
                    continue;
                }
            } else {
                v.amp = (v.amp + self.attack).min(1.);
            }
            let Some(frame) = self
                .bank
                .play(v.sample, &mut v.position, v.step * self.bend)
            else {
                *slot = None;
                continue;
            };
            v.last = frame.map(|s| s * v.gain * v.amp);
            out[0] += v.last[0];
            out[1] += v.last[1];
        }
        out
    }
}
