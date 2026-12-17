//! Short scores for keyboard performance. Each staff has a fixed seat, a
//! written register, and an optional octave doubling or velocity entrance.
use crate::patch::{P, Patch};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Desk {
    Strings,
    Winds,
    Brass,
    Voices,
    Percussion,
    Gallery,
}

#[derive(Clone, Copy)]
pub struct Staff {
    pub desk: Desk,
    pub program: usize,
    pub lo: i16,
    pub hi: i16,
    pub gain: f32,
    pub pan: f32,
    pub transpose: i16,
    pub threshold: f32,
}

impl Staff {
    const fn octave(mut self, n: i16) -> Self {
        self.transpose = n * 12;
        self
    }
    const fn accent(mut self, min: f32) -> Self {
        self.threshold = min;
        self
    }
    const fn seat(mut self, pan: f32) -> Self {
        self.pan = pan;
        self
    }

    pub fn route(self, key: i16, velocity: f32) -> Option<(i16, f32)> {
        if !(self.lo..=self.hi).contains(&key) || velocity < self.threshold {
            return None;
        }
        let weight = if self.threshold > 0. {
            ((velocity - self.threshold) / 0.22).clamp(0.12, 1.)
        } else {
            1.
        };
        Some((key + self.transpose, velocity * weight))
    }
}

macro_rules! desk {
    ($fn:ident,$desk:ident,$pan:expr) => {
        const fn $fn(program: usize, lo: i16, hi: i16, gain: f32) -> Staff {
            Staff {
                desk: Desk::$desk,
                program,
                lo,
                hi,
                gain,
                pan: $pan,
                transpose: 0,
                threshold: 0.,
            }
        }
    };
}
desk!(s, Strings, -0.09);
desk!(w, Winds, -0.17);
desk!(b, Brass, 0.20);
desk!(v, Voices, 0.06);
desk!(p, Percussion, -0.04);
desk!(g, Gallery, 0.12);

pub struct Score {
    pub name: &'static str,
    pub group: &'static str,
    pub parts: &'static [Staff],
    pub release: f32,
    pub hall: f32,
    pub decay: f32,
}
impl Score {
    pub fn apply(&self, patch: &mut Patch) {
        patch.set(P::Output, -6.);
        patch.set(P::Dynamics, 50.);
        patch.set(P::Attack, 1.);
        patch.set(P::Release, self.release);
        patch.set(P::Room, self.hall);
        patch.set(P::Decay, self.decay);
    }
}

macro_rules! score {
    ($name:literal,$group:literal,$release:literal,$hall:literal,$decay:literal,$($staff:expr),+) => {
        Score{name:$name,group:$group,release:$release,hall:$hall,decay:$decay,parts:&[$($staff),+]}
    }
}

// s, w, b, v, p and g point to local program IDs in the corresponding sections.
// Each desk appears at most once per score. The editor lists the actual parts.
#[rustfmt::skip]
pub const SCORES:[Score;32]=[
    score!("Grand Orchestra","Symphonic",610.,19.,2750.,
        s(0,24,96,0.93),w(0,55,90,0.60),b(40,37,72,0.71),g(13,24,47,0.55),p(1,36,51,0.51).accent(0.73)),
    score!("The Coronation","Symphonic",745.,23.,3160.,
        s(0,28,93,0.80),b(89,43,79,0.82),v(34,45,80,0.57),w(6,65,88,0.34).octave(1),p(22,36,52,0.40).accent(0.67)),
    score!("Chamber Orchestra","Symphonic",426.,12.,1680.,
        s(43,36,88,0.96),w(84,50,78,0.62),g(14,25,47,0.69),b(39,44,59,0.34).seat(0.24)),
    score!("Opening Fanfare","Symphonic",266.,15.,2100.,
        b(91,38,80,0.87),s(47,28,93,0.83),p(16,38,54,0.58),w(62,62,84,0.32).octave(1).accent(0.62)),
    score!("Satin Overture","Symphonic",485.,18.,2650.,
        s(45,33,95,0.92),w(11,58,84,0.74),b(55,41,64,0.61),g(0,31,93,0.32)),
    score!("Bass Section","Low orchestra",387.,15.,2410.,
        s(13,28,67,0.97),w(14,33,65,0.67),b(50,28,55,0.61),g(13,21,51,0.66).seat(-0.15)),
    score!("Bronze and Bow","Low orchestra",576.,19.,2760.,
        b(90,28,67,0.84),s(8,36,75,1.00),g(13,36,60,0.64).octave(-1),p(1,36,50,0.38).accent(0.72)),
    score!("String Cathedral","Symphonic",1150.,28.,4650.,
        s(44,28,95,0.97),g(10,24,85,0.38),v(37,36,75,0.64),w(3,63,91,0.44)),
    score!("The Clockmaker","Short notes",196.,12.,1500.,
        s(28,33,88,0.92),w(63,51,81,0.59),g(2,29,83,0.56),b(74,41,62,0.38).accent(0.57)),
    score!("Scherzo","Short notes",210.,15.,1740.,
        s(21,32,94,0.97),w(64,56,79,0.79),g(3,40,79,0.40),b(76,37,60,0.55).accent(0.55)),
    score!("Feather Steps","Short notes",486.,18.,2070.,
        s(24,55,93,0.81),w(61,60,89,0.67),g(1,35,94,0.65)),
    score!("Woodland Chase","Short notes",230.,13.,1810.,
        g(8,53,87,0.48).octave(1),w(65,36,62,0.88),s(17,54,92,0.90),b(74,41,68,0.45).accent(0.65)),
    score!("Tambour March","Short notes",187.,12.,1590.,
        p(30,36,59,0.39).accent(0.57),s(19,36,65,0.91),w(62,60,84,0.46).octave(1),b(75,55,81,0.89)),
    score!("Winter Pizzicato","Short notes",603.,16.,2090.,
        s(28,30,91,1.0),w(66,64,89,0.38),g(4,48,82,0.18).octave(2),v(46,49,73,0.32).accent(0.70)),
    score!("Baroque Concerto","Chamber",330.,13.,1750.,
        g(19,24,86,0.61),s(6,55,94,0.81),w(18,58,81,0.55),b(42,60,78,0.31).accent(0.77)),
    score!("Ivory and Reed","Chamber",392.,11.,1490.,
        w(8,50,86,0.98),s(5,35,64,0.91).seat(0.31),g(2,30,82,0.39)),
    score!("The Lark","Chamber",650.,21.,2450.,
        w(4,60,95,1.03),g(0,28,94,0.77).seat(-0.31),s(7,46,72,0.62).seat(0.32)),
    score!("Nocturne for Two","Chamber",530.,16.,2110.,
        s(1,36,65,1.03).seat(0.21),w(12,57,84,0.91).seat(-0.21)),
    score!("English Garden","Chamber",420.,14.,1840.,
        s(4,55,93,0.96),w(85,42,74,0.69),g(14,26,56,0.72).seat(0.31)),
    score!("The Music Box","Chamber",1280.,23.,3170.,
        g(16,36,95,0.77),w(26,55,84,0.48),s(23,36,68,0.67).seat(0.33)),
    score!("Vespers","Sacred",951.,26.,4070.,
        g(10,24,93,0.42),v(0,36,81,0.94),s(12,56,92,0.57)),
    score!("Sanctuary","Sacred",1540.,31.,5400.,
        v(38,36,83,0.92),g(20,28,96,0.35),b(100,42,72,0.49)),
    score!("Stained Glass","Sacred",785.,25.,3600.,
        v(27,53,83,0.97),g(6,49,89,0.41),s(8,36,67,0.73),w(17,66,87,0.36)),
    score!("Requiem","Sacred",1140.,29.,4330.,
        v(2,32,65,0.91),s(13,28,71,0.77),b(45,40,64,0.59),g(11,26,84,0.35)),
    score!("The Cantor","Sacred",635.,22.,3640.,
        v(11,49,71,1.04).seat(-0.05),g(1,34,87,0.62),w(22,42,58,0.54)),
    score!("Orpheus","Sacred",963.,24.,3530.,
        v(21,58,83,1.0).seat(0.14),g(0,26,97,0.68),s(38,39,73,0.63).seat(-0.25)),
    score!("First Light","Cinematic",1380.,26.,3820.,
        s(2,33,96,0.91),w(96,55,87,0.57),v(39,48,80,0.61),g(6,51,88,0.29)),
    score!("Across the Glacier","Cinematic",932.,25.,4410.,
        s(30,55,95,0.72),v(43,48,82,0.59),b(55,43,70,0.64),g(17,35,93,0.52)),
    score!("Storm Front","Cinematic",727.,20.,3020.,
        s(3,30,90,0.94),b(53,30,57,0.70),p(21,36,55,0.54),w(16,42,63,0.42).accent(0.64)),
    score!("A Thousand Bows","Cinematic",382.,17.,2390.,
        s(49,28,95,0.93),w(75,56,80,0.51),b(47,39,66,0.70),p(52,30,53,0.43).accent(0.64),g(13,26,51,0.54)),
    score!("Crown of Ash","Cinematic",453.,18.,2510.,
        s(48,30,88,0.88),b(81,28,58,0.71),p(95,27,48,0.37).accent(0.68),v(47,38,65,0.64),w(65,43,62,0.51)),
    score!("Last Curtain","Cinematic",1320.,27.,4860.,
        s(0,25,96,0.77),v(3,40,83,0.81),g(12,24,89,0.40),b(1,43,71,0.63),p(19,37,49,0.41).accent(0.77)),
];
