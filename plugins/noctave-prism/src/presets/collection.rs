use crate::params::{P, Patch};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Wave {
    Core,
    Hollow,
    Vowel,
    Alloy,
    Air,
    Stack,
    Reed,
    Shards,
}

#[derive(Clone, Copy)]
enum Color {
    Clear,
    Warm,
    Breath,
    Choir,
    Crystal,
    Steel,
    Grit,
    Pulse,
    Acid,
}

#[derive(Clone, Copy)]
enum Gesture {
    Touch,
    Strike,
    Bloom,
    Drift,
    Flutter,
    Pulse,
    Stutter,
    Vibrato,
    Sweep,
    Drop,
    Rise,
}

#[derive(Clone, Copy)]
enum Room {
    Close,
    Booth,
    Plate,
    Chamber,
    Hall,
    Echo,
    Orbit,
    Cloud,
}

pub(super) struct Sketch {
    pub name: &'static str,
    a: (Wave, f32, f32),
    b: (Wave, f32, f32),
    filter: [f32; 3],
    amp: [f32; 4],
    color: Color,
    gesture: Gesture,
    room: Room,
}

#[allow(clippy::too_many_arguments)]
const fn s(
    name: &'static str,
    a: (Wave, f32, f32),
    b: (Wave, f32, f32),
    filter: [f32; 3],
    amp: [f32; 4],
    color: Color,
    gesture: Gesture,
    room: Room,
) -> Sketch {
    Sketch {
        name,
        a,
        b,
        filter,
        amp,
        color,
        gesture,
        room,
    }
}

pub(super) fn voice(sketch: &Sketch, category: usize) -> Patch {
    let mut patch = Patch::defaults();
    let (a, a_position, a_semitones) = sketch.a;
    let (b, b_position, b_semitones) = sketch.b;
    let [cutoff, resonance, layer] = sketch.filter;
    let [attack, decay, sustain, release] = sketch.amp;
    let [unison, spread, detune, sub, key_track, bass_mono, output] = [
        [3., 46., 9., 32., 48., 150., -3.],
        [5., 83., 13., 13., 41., 98., -5.],
        [2., 52., 5., 5., 53., 72., -4.],
        [3., 65., 8., 6., 44., 82., -3.],
        [5., 91., 15., 8., 34., 112., -5.],
        [4., 79., 10., 16., 35., 103., -4.],
        [5., 92., 18., 5., 20., 112., -4.],
        [2., 71., 12., 14., 23., 120., -4.],
    ][category];
    patch.set_many(&[
        (P::TableA, a as u8 as f32),
        (P::MorphA, a_position),
        (P::SemiA, a_semitones),
        (P::TableB, b as u8 as f32),
        (P::MorphB, b_position),
        (P::SemiB, b_semitones),
        (
            P::LevelA,
            if a == b && a_semitones == b_semitones {
                79.0
            } else {
                88.0
            },
        ),
        (P::LevelB, layer),
        (P::FineB, if a_semitones == b_semitones { 4.0 } else { 0.0 }),
        (P::Cutoff, cutoff),
        (P::Resonance, resonance),
        (P::Attack, attack),
        (P::Decay, decay),
        (P::Sustain, sustain),
        (P::Release, release),
        (P::Unison, unison),
        (P::Width, spread),
        (P::Detune, detune),
        (P::Sub, sub),
        (P::KeyTrack, key_track),
        (P::BassMono, bass_mono),
        (P::Output, output),
    ]);
    color(&mut patch, sketch.color);
    gesture(&mut patch, sketch.gesture);
    space(&mut patch, sketch.room);
    if category == 0 {
        patch.set(P::Space, patch.get(P::Space).min(15.0));
        patch.set(P::Delay, patch.get(P::Delay).min(13.0));
    }
    patch
}

pub(super) fn polish(patch: &mut Patch, category: usize) {
    let center = (patch.get(P::Cutoff) * 0.53).clamp(450.0, 4_800.0);
    let shape = match patch.get(P::TableA) as usize {
        2 | 6 => 1.0,
        3 | 4 => 2.0,
        _ => 3.0,
    };
    let phase = if matches!(category, 0 | 2 | 3 | 7) {
        55.0
    } else {
        92.0
    };
    patch.set_many(&[
        (P::ToneShape, shape),
        (P::ToneCenter, center),
        (
            P::ToneMix,
            if matches!(category, 4 | 6) {
                24.0
            } else {
                14.0
            },
        ),
        (P::ReverbDiffusion, if category == 0 { 18.0 } else { 42.0 }),
        (P::ReverbDamping, 33.0),
        (P::KeyTrack, if category == 0 { 45.0 } else { 28.0 }),
        (P::PhaseRandom, phase),
        (P::BassMono, if category == 0 { 135.0 } else { 94.0 }),
        (
            P::Output,
            if matches!(category, 0 | 2 | 3) {
                -3.0
            } else {
                -4.5
            },
        ),
    ]);
}

fn color(patch: &mut Patch, color: Color) {
    // Tone model, center/cutoff ratio, blend, drive, warp mode and depth,
    // pulse-warp depth, sub oscillator type, noise, random phase.
    let [
        shape,
        center,
        mix,
        drive,
        warp,
        depth,
        pulse,
        sub,
        noise,
        phase,
    ] = match color {
        Color::Clear => [0., 0.7, 0., 0.4, 0., 0., 0., 0., 0.2, 38.],
        Color::Warm => [3., 0.63, 19., 2.7, 1., 12., -9., 1., 1.1, 48.],
        Color::Breath => [2., 0.66, 34., 0.5, 1., 19., 0., 0., 6.8, 89.],
        Color::Choir => [1., 0.69, 57., 1.4, 1., 24., 14., 1., 2.4, 82.],
        Color::Crystal => [2., 0.75, 46., 0.8, 3., 24., -13., 0., 0.4, 62.],
        Color::Steel => [3., 0.88, 42., 3.9, 3., 44., 11., 0., 3.4, 73.],
        Color::Grit => [3., 0.67, 36., 7.8, 2., 46., 18., 2., 1.7, 61.],
        Color::Pulse => [1., 0.64, 26., 3.5, 0., 0., -52., 2., 2.1, 67.],
        Color::Acid => [3., 1.17, 33., 6.6, 1., 29., 31., 2., 0.7, 19.],
    };
    let center = (patch.get(P::Cutoff) * center).clamp(345.0, 6_200.0);
    patch.set_many(&[
        (P::ToneShape, shape),
        (P::ToneCenter, center),
        (P::ToneMix, mix),
        (P::FilterDrive, drive),
        (P::Warp, warp),
        (P::WarpAmount, depth),
        (P::PulseWarp, pulse),
        (P::SubShape, sub),
        (P::Noise, noise),
        (P::PhaseRandom, phase),
    ]);
}

fn gesture(patch: &mut Patch, gesture: Gesture) {
    let [attack, decay, sustain, release, cutoff, bend] = match gesture {
        Gesture::Touch => [2., 250., 12., 240., 9., 0.],
        Gesture::Strike => [1., 108., 0., 200., 24., 0.],
        Gesture::Bloom => [480., 870., 42., 910., 18., 0.],
        Gesture::Drift => [170., 950., 45., 1300., 6., 0.],
        Gesture::Flutter => [42., 280., 39., 540., 5., 0.],
        Gesture::Pulse => [4., 370., 18., 420., 8., 0.],
        Gesture::Stutter => [1., 200., 12., 220., 5., 0.],
        Gesture::Vibrato => [220., 470., 31., 330., 6., 0.],
        Gesture::Sweep => [280., 950., 22., 1100., 31., 0.],
        Gesture::Drop => [1., 43., 0., 46., 9., 34.],
        Gesture::Rise => [970., 420., 85., 1150., 17., 19.],
    };
    let [shape, clock, rate, target, depth] = match gesture {
        Gesture::Touch => [0., 0., 0.36, 1., 8.],
        Gesture::Strike => [1., 0., 0.27, 2., 11.],
        Gesture::Bloom => [1., 0., 0.21, 1., 22.],
        Gesture::Drift => [0., 6., 0.14, 2., 31.],
        Gesture::Flutter => [1., 0., 3.86, 3., 25.],
        Gesture::Pulse => [0., 3., 0.66, 6., 76.],
        Gesture::Stutter => [5., 1., 1.67, 0., 43.],
        Gesture::Vibrato => [0., 0., 5.31, 4., 3.3],
        Gesture::Sweep => [2., 5., 0.19, 1., 37.],
        Gesture::Drop => [1., 0., 0.55, 3., 10.],
        Gesture::Rise => [3., 4., 0.47, 2., -28.],
    };
    patch.set_many(&[
        (P::ModAttack, attack),
        (P::ModDecay, decay),
        (P::ModSustain, sustain),
        (P::ModRelease, release),
        (P::FilterEnvelope, cutoff),
        (P::PitchEnvelope, bend),
        (P::Src1, 4.),
        (P::Dst1, 0.),
        (P::Mod1, 13.),
        (P::Lfo1Shape, shape),
        (P::Lfo1Clock, clock),
        (P::Lfo1Rate, rate),
        (P::Src2, 2.),
        (P::Dst2, target),
        (P::Mod2, depth),
        (P::Src3, 6.),
        (P::Dst3, 0.),
        (P::Mod3, 29.),
        (P::Src4, 5.),
        (P::Dst4, 1.),
        (P::Mod4, 32.),
        (P::Lfo2Shape, 1.),
        (P::Lfo2Rate, 0.14 + rate * 0.19),
    ]);
    if matches!(gesture, Gesture::Drop) {
        patch.set(P::Unison, 1.);
        patch.set(P::PhaseRandom, 0.);
    }
}

fn space(patch: &mut Patch, room: Room) {
    let [
        chorus,
        delay,
        division,
        feedback,
        verb,
        size,
        damping,
        diffusion,
        width,
    ] = match room {
        Room::Close => [1., 0., 1., 15., 1., 12., 58., 16., 92.],
        Room::Booth => [3., 2., 0., 21., 7., 24., 53., 32., 99.],
        Room::Plate => [7., 6., 2., 24., 16., 48., 44., 59., 104.],
        Room::Chamber => [8., 8., 1., 26., 20., 60., 39., 64., 109.],
        Room::Hall => [15., 9., 3., 30., 31., 78., 41., 75., 115.],
        Room::Echo => [5., 24., 2., 41., 14., 52., 46., 55., 106.],
        Room::Orbit => [22., 19., 4., 45., 25., 70., 38., 73., 121.],
        Room::Cloud => [27., 14., 3., 40., 43., 90., 32., 86., 127.],
    };
    patch.set_many(&[
        (P::Chorus, chorus),
        (P::Delay, delay),
        (P::DelayTime, division),
        (P::Feedback, feedback),
        (P::Space, verb),
        (P::Room, size),
        (P::ReverbDamping, damping),
        (P::ReverbDiffusion, diffusion),
        (P::StereoWidth, width),
    ]);
}

use Wave::{Air, Alloy, Core, Hollow, Reed, Shards, Stack, Vowel};

#[rustfmt::skip]
pub(super) const SKETCHES: [[Sketch; 24]; 8] = [
    [
        // Bass
        s("Graviton Driver", (Core, 8., 0.), (Hollow, 34., -12.), [650., 9., 23.], [3., 580., 79., 145.], Color::Clear, Gesture::Touch, Room::Close),
        s("Abyssal Reese", (Stack, 73., 0.), (Shards, 64., 0.), [2850., 16., 44.], [11., 650., 81., 240.], Color::Grit, Gesture::Drift, Room::Booth),
        s("Downshift Acid", (Core, 93., 0.), (Reed, 40., -12.), [530., 56., 18.], [2., 282., 63., 109.], Color::Acid, Gesture::Strike, Room::Close),
        s("Iron Jaw", (Vowel, 72., 0.), (Alloy, 21., 12.), [2740., 31., 14.], [8., 315., 48., 185.], Color::Grit, Gesture::Flutter, Room::Plate),
        s("Shale 808", (Core, 4., 0.), (Hollow, 18., 0.), [1120., 11., 18.], [1., 870., 0., 560.], Color::Warm, Gesture::Drop, Room::Close),
        s("Rumble Circuit", (Hollow, 75., 0.), (Stack, 22., 0.), [1360., 22., 38.], [9., 550., 66., 192.], Color::Pulse, Gesture::Pulse, Room::Booth),
        s("Fretwire", (Reed, 49., 0.), (Core, 26., 12.), [2660., 14., 27.], [2., 410., 21., 160.], Color::Warm, Gesture::Strike, Room::Close),
        s("Plasma Eel", (Shards, 33., 0.), (Vowel, 78., 7.), [4100., 27., 20.], [17., 440., 72., 318.], Color::Steel, Gesture::Sweep, Room::Echo),
        s("Sunken Circuit", (Alloy, 8., 0.), (Core, 15., -12.), [820., 19., 37.], [34., 830., 87., 280.], Color::Warm, Gesture::Drift, Room::Chamber),
        s("Frost-Pick Bass", (Hollow, 18., 0.), (Air, 49., 19.), [3170., 17., 21.], [2.5, 319., 31., 220.], Color::Crystal, Gesture::Strike, Room::Booth),
        s("Slag Furnace", (Stack, 95., 0.), (Reed, 76., -12.), [3780., 15., 29.], [6., 750., 76., 240.], Color::Grit, Gesture::Stutter, Room::Close),
        s("Cinder Octave", (Core, 56., 0.), (Shards, 85., -12.), [2220., 11., 31.], [4., 520., 54., 182.], Color::Steel, Gesture::Touch, Room::Booth),
        s("Bog Signal", (Vowel, 15., 0.), (Hollow, 65., -5.), [1160., 38., 37.], [27., 390., 70., 250.], Color::Choir, Gesture::Pulse, Room::Plate),
        s("Tarmac Saw", (Core, 83., 0.), (Stack, 49., -12.), [4810., 12., 34.], [13., 370., 77., 142.], Color::Warm, Gesture::Touch, Room::Booth),
        s("Chrome Fangs", (Alloy, 62., 0.), (Reed, 19., 12.), [3010., 47., 26.], [6., 290., 62., 166.], Color::Acid, Gesture::Stutter, Room::Booth),
        s("Scored Rubber", (Reed, 77., 0.), (Vowel, 47., 0.), [1850., 49., 28.], [2., 290., 42., 195.], Color::Pulse, Gesture::Strike, Room::Close),
        s("Afterburn Sub", (Core, 1., 0.), (Air, 17., 0.), [1440., 7., 13.], [4.5, 700., 83., 210.], Color::Clear, Gesture::Touch, Room::Close),
        s("Crushed Quartz", (Shards, 6., 0.), (Hollow, 48., -12.), [3330., 19., 32.], [6.5, 375., 68., 242.], Color::Grit, Gesture::Pulse, Room::Plate),
        s("Neon Overpass", (Stack, 67., 0.), (Vowel, 63., 12.), [2570., 27., 19.], [10., 600., 60., 344.], Color::Choir, Gesture::Vibrato, Room::Echo),
        s("Phantom Relay", (Alloy, 40., 0.), (Air, 70., 7.), [5320., 14., 33.], [15., 640., 71., 397.], Color::Breath, Gesture::Sweep, Room::Orbit),
        s("Hollow Freight", (Hollow, 96., 0.), (Core, 21., -12.), [1550., 30., 22.], [3., 510., 81., 229.], Color::Pulse, Gesture::Stutter, Room::Close),
        s("Vortex Mouth", (Vowel, 95., 0.), (Shards, 55., 12.), [3410., 34., 37.], [8., 270., 45., 286.], Color::Choir, Gesture::Flutter, Room::Chamber),
        s("Desert Motor", (Reed, 29., 0.), (Alloy, 82., 0.), [2190., 20., 41.], [12., 570., 67., 269.], Color::Steel, Gesture::Drift, Room::Plate),
        s("Clutch Drop", (Stack, 30., -12.), (Core, 35., 0.), [715., 18., 22.], [1.4, 662., 6., 303.], Color::Grit, Gesture::Drop, Room::Close),
    ],
    [
        // Lead
        s("Halcyon Anthem", (Core, 87., 0.), (Stack, 72., 12.), [10200., 12., 31.], [21., 693., 81., 538.], Color::Warm, Gesture::Vibrato, Room::Hall),
        s("Iron Comet", (Alloy, 54., 0.), (Core, 94., -12.), [6880., 31., 34.], [7., 475., 78., 265.], Color::Steel, Gesture::Touch, Room::Echo),
        s("Solar Laurel", (Stack, 54., 0.), (Air, 66., 12.), [9370., 17., 47.], [37., 800., 86., 695.], Color::Breath, Gesture::Bloom, Room::Orbit),
        s("Obsidian Cantor", (Vowel, 47., 0.), (Reed, 82., 7.), [5620., 27., 25.], [46., 570., 80., 525.], Color::Choir, Gesture::Vibrato, Room::Hall),
        s("Neon Sutra", (Hollow, 70., 0.), (Air, 37., 12.), [6410., 16., 21.], [13., 480., 83., 348.], Color::Pulse, Gesture::Vibrato, Room::Echo),
        s("Chrome Rapture", (Alloy, 80., 0.), (Shards, 33., 19.), [8250., 19., 29.], [18., 640., 76., 562.], Color::Crystal, Gesture::Sweep, Room::Orbit),
        s("Citadel Horn", (Core, 54., 0.), (Reed, 63., 0.), [2960., 18., 46.], [58., 490., 82., 554.], Color::Warm, Gesture::Bloom, Room::Hall),
        s("Boreal Needle", (Hollow, 28., 0.), (Core, 37., 0.), [4380., 23., 20.], [5., 493., 87., 325.], Color::Clear, Gesture::Vibrato, Room::Plate),
        s("Polar Beacon", (Air, 84., 0.), (Vowel, 26., 12.), [11550., 10., 24.], [28., 940., 71., 840.], Color::Breath, Gesture::Sweep, Room::Hall),
        s("Delta Lance", (Core, 97., 0.), (Shards, 31., 7.), [7450., 37., 22.], [6., 368., 76., 208.], Color::Grit, Gesture::Stutter, Room::Echo),
        s("Phoenix Spiral", (Stack, 91., 0.), (Alloy, 91., 12.), [9910., 23., 53.], [18., 671., 80., 780.], Color::Steel, Gesture::Flutter, Room::Orbit),
        s("Amber Ribbon", (Reed, 21., 0.), (Hollow, 66., -12.), [3150., 13., 27.], [41., 612., 86., 556.], Color::Warm, Gesture::Vibrato, Room::Chamber),
        s("Perihelion", (Core, 62., 0.), (Stack, 16., 19.), [7840., 22., 22.], [33., 785., 65., 726.], Color::Clear, Gesture::Bloom, Room::Cloud),
        s("Rift Siren", (Vowel, 97., 0.), (Shards, 82., 12.), [5960., 42., 41.], [22., 593., 60., 508.], Color::Grit, Gesture::Rise, Room::Echo),
        s("Starbridge Solo", (Hollow, 57., 0.), (Reed, 47., -12.), [4880., 15., 36.], [11., 753., 86., 475.], Color::Pulse, Gesture::Touch, Room::Plate),
        s("Griffin Wing", (Stack, 84., 0.), (Core, 68., 0.), [6720., 25., 52.], [19., 520., 88., 394.], Color::Acid, Gesture::Strike, Room::Chamber),
        s("Comet Tail Lead", (Air, 63., 0.), (Core, 47., 7.), [10830., 9., 30.], [8., 745., 65., 884.], Color::Crystal, Gesture::Pulse, Room::Orbit),
        s("Feral Laser", (Reed, 84., 0.), (Alloy, 15., 12.), [4480., 41., 16.], [3., 312., 59., 170.], Color::Acid, Gesture::Flutter, Room::Booth),
        s("Crimson Monorail", (Shards, 19., 0.), (Stack, 81., 0.), [7360., 36., 32.], [12., 417., 73., 312.], Color::Steel, Gesture::Vibrato, Room::Echo),
        s("Dawn Banner", (Core, 94., 0.), (Vowel, 34., 12.), [5620., 13., 32.], [65., 709., 87., 915.], Color::Choir, Gesture::Bloom, Room::Cloud),
        s("Opal Compass", (Air, 38., 0.), (Hollow, 51., 24.), [12400., 14., 18.], [16., 679., 75., 778.], Color::Breath, Gesture::Drift, Room::Chamber),
        s("Thunder Loom", (Shards, 72., 0.), (Reed, 26., -12.), [5840., 21., 39.], [14., 445., 76., 259.], Color::Grit, Gesture::Pulse, Room::Plate),
        s("Glass Jet", (Alloy, 33., 0.), (Air, 91., 12.), [8860., 23., 25.], [24., 541., 72., 592.], Color::Crystal, Gesture::Vibrato, Room::Hall),
        s("Kingfisher Hook", (Reed, 74., 0.), (Core, 21., 12.), [3690., 29., 20.], [5., 384., 71., 309.], Color::Clear, Gesture::Strike, Room::Echo),
    ],
    [
        // Keys
        s("Orchid Felt", (Hollow, 9., 0.), (Core, 29., 12.), [1980., 10., 13.], [5., 1110., 26., 530.], Color::Warm, Gesture::Strike, Room::Chamber),
        s("Arcade Glass", (Air, 80., 0.), (Alloy, 29., 19.), [8900., 16., 27.], [3., 682., 21., 591.], Color::Crystal, Gesture::Strike, Room::Echo),
        s("Frosted Tines", (Core, 20., 0.), (Alloy, 19., 12.), [4950., 18., 34.], [4., 924., 43., 540.], Color::Crystal, Gesture::Strike, Room::Plate),
        s("Circuit Organ", (Reed, 35., 0.), (Hollow, 74., 19.), [6360., 15., 42.], [9., 1100., 94., 231.], Color::Pulse, Gesture::Touch, Room::Booth),
        s("Lacquer FM Keys", (Core, 9., 0.), (Alloy, 67., 24.), [5400., 20., 18.], [2., 790., 25., 433.], Color::Grit, Gesture::Strike, Room::Plate),
        s("Cedar Chimes", (Hollow, 39., 0.), (Vowel, 72., 19.), [4780., 22., 19.], [6., 965., 17., 723.], Color::Warm, Gesture::Touch, Room::Hall),
        s("Quiet Console", (Core, 13., 0.), (Hollow, 17., 12.), [2390., 8., 13.], [7., 1190., 36., 418.], Color::Clear, Gesture::Touch, Room::Close),
        s("Crystal Carillon", (Alloy, 72., 0.), (Air, 69., 24.), [13100., 14., 28.], [2., 1070., 24., 923.], Color::Crystal, Gesture::Drift, Room::Hall),
        s("Basalt Hammer", (Stack, 31., 0.), (Alloy, 12., 12.), [3370., 28., 23.], [2.5, 686., 28., 521.], Color::Steel, Gesture::Strike, Room::Booth),
        s("Stillwater Tines", (Hollow, 20., 0.), (Air, 26., 12.), [3880., 10., 24.], [10., 1460., 34., 987.], Color::Breath, Gesture::Drift, Room::Cloud),
        s("Saffron Organ", (Reed, 61., 0.), (Core, 75., -12.), [5080., 19., 30.], [27., 1120., 91., 341.], Color::Warm, Gesture::Flutter, Room::Chamber),
        s("Pewter Dulcimer", (Reed, 22., 0.), (Alloy, 73., 19.), [6220., 18., 24.], [3., 555., 8., 482.], Color::Steel, Gesture::Touch, Room::Echo),
        s("Tideglass EP", (Vowel, 18., 0.), (Core, 26., 12.), [3800., 16., 31.], [7., 1300., 52., 720.], Color::Choir, Gesture::Drift, Room::Plate),
        s("Aster Marimba", (Hollow, 8., 0.), (Air, 82., 19.), [5200., 13., 10.], [1.8, 360., 4., 404.], Color::Clear, Gesture::Strike, Room::Chamber),
        s("Silver Arcade", (Core, 68., 0.), (Reed, 46., 12.), [7220., 24., 39.], [2., 555., 68., 368.], Color::Pulse, Gesture::Stutter, Room::Booth),
        s("Chapel Manual", (Vowel, 52., 0.), (Reed, 19., 24.), [5780., 21., 25.], [37., 1490., 91., 780.], Color::Choir, Gesture::Bloom, Room::Hall),
        s("Nightline Rhodes", (Core, 24., 0.), (Shards, 74., 12.), [3150., 14., 24.], [6., 842., 46., 647.], Color::Warm, Gesture::Vibrato, Room::Plate),
        s("Copper Harp", (Alloy, 17., 0.), (Hollow, 30., 12.), [5740., 11., 25.], [2., 879., 7., 649.], Color::Crystal, Gesture::Strike, Room::Hall),
        s("Phosphor Keys", (Air, 77., 0.), (Stack, 64., 0.), [8970., 12., 37.], [29., 1230., 53., 742.], Color::Breath, Gesture::Bloom, Room::Orbit),
        s("Clay Mallet", (Core, 5., 0.), (Reed, 31., 24.), [4280., 29., 22.], [1.2, 279., 1., 285.], Color::Warm, Gesture::Strike, Room::Booth),
        s("Mirrored Bell Keys", (Alloy, 93., 0.), (Shards, 90., 19.), [11200., 18., 21.], [4., 1275., 31., 1080.], Color::Steel, Gesture::Flutter, Room::Cloud),
        s("Mercury Clav", (Vowel, 35., 0.), (Stack, 12., 0.), [3760., 47., 28.], [2.5, 401., 24., 206.], Color::Acid, Gesture::Strike, Room::Close),
        s("Rosewood Duo", (Reed, 15., 0.), (Core, 39., -12.), [2760., 14., 22.], [5., 1140., 45., 555.], Color::Warm, Gesture::Touch, Room::Chamber),
        s("Halo Celeste", (Air, 35., 0.), (Alloy, 58., 12.), [9400., 10., 23.], [10., 1280., 24., 888.], Color::Crystal, Gesture::Drift, Room::Hall),
    ],
    [
        // Pluck
        s("Celestial Koto", (Reed, 20., 0.), (Alloy, 35., 12.), [5320., 17., 27.], [2., 310., 2., 377.], Color::Warm, Gesture::Strike, Room::Echo),
        s("Pixel Staccato", (Hollow, 68., 0.), (Core, 31., 12.), [7880., 15., 24.], [1.5, 153., 2., 177.], Color::Pulse, Gesture::Stutter, Room::Booth),
        s("Jade Raindrop", (Core, 12., 0.), (Air, 74., 19.), [3590., 24., 12.], [3., 422., 1., 471.], Color::Crystal, Gesture::Strike, Room::Hall),
        s("Gossamer String", (Hollow, 38., 0.), (Reed, 7., 12.), [4540., 15., 16.], [5., 608., 4., 635.], Color::Breath, Gesture::Touch, Room::Chamber),
        s("Spring Ratchet", (Shards, 45., 0.), (Alloy, 84., 7.), [5580., 33., 29.], [2., 164., 0., 206.], Color::Steel, Gesture::Flutter, Room::Plate),
        s("Voltage Pizz", (Stack, 48., 0.), (Core, 19., 0.), [1960., 33., 40.], [2.6, 219., 5., 260.], Color::Acid, Gesture::Strike, Room::Close),
        s("Copper Shoal", (Alloy, 7., 0.), (Reed, 27., 19.), [6120., 15., 25.], [1.9, 464., 3., 619.], Color::Crystal, Gesture::Touch, Room::Echo),
        s("Tension Filament", (Vowel, 80., 0.), (Shards, 34., -12.), [3240., 42., 36.], [4., 201., 6., 284.], Color::Grit, Gesture::Pulse, Room::Plate),
        s("Blue Nylon", (Hollow, 21., 0.), (Air, 15., 12.), [2840., 12., 13.], [4.4, 530., 4., 580.], Color::Clear, Gesture::Touch, Room::Chamber),
        s("Silt Arp", (Reed, 90., 0.), (Stack, 69., 0.), [4180., 35., 20.], [1.8, 205., 5., 280.], Color::Acid, Gesture::Stutter, Room::Echo),
        s("Sapphire Antenna", (Air, 65., 0.), (Vowel, 39., 24.), [10300., 11., 14.], [5., 475., 2., 990.], Color::Breath, Gesture::Drift, Room::Orbit),
        s("Orbit Hammer", (Alloy, 66., 0.), (Core, 22., -12.), [5040., 12., 27.], [2., 291., 0., 290.], Color::Steel, Gesture::Drop, Room::Chamber),
        s("Horizon Plectrum", (Stack, 32., 0.), (Hollow, 48., 12.), [5740., 18., 37.], [2.2, 552., 5., 508.], Color::Warm, Gesture::Strike, Room::Hall),
        s("Laser Point", (Core, 91., 0.), (Shards, 79., 12.), [5840., 39., 18.], [1.5, 196., 1., 226.], Color::Grit, Gesture::Stutter, Room::Booth),
        s("Cherry Spring", (Vowel, 18., 0.), (Hollow, 69., 7.), [3920., 31., 23.], [3.8, 360., 7., 408.], Color::Choir, Gesture::Pulse, Room::Echo),
        s("Mirror Drizzle", (Air, 83., 0.), (Alloy, 59., 19.), [9150., 18., 21.], [4., 630., 5., 860.], Color::Crystal, Gesture::Sweep, Room::Cloud),
        s("Rust Harpsichord", (Reed, 46., 0.), (Stack, 78., 12.), [6420., 23., 33.], [1.3, 252., 1., 219.], Color::Pulse, Gesture::Strike, Room::Booth),
        s("Cliff Pebbles", (Core, 7., 0.), (Shards, 11., 24.), [4780., 14., 17.], [1.4, 177., 0., 271.], Color::Clear, Gesture::Drop, Room::Plate),
        s("Alien Mandolin", (Vowel, 60., 0.), (Reed, 79., 12.), [6500., 26., 40.], [3.3, 529., 8., 549.], Color::Choir, Gesture::Flutter, Room::Orbit),
        s("Stone Pipa", (Reed, 16., 0.), (Shards, 82., 12.), [3470., 23., 28.], [5., 599., 4., 612.], Color::Warm, Gesture::Sweep, Room::Chamber),
        s("Hologram Peg", (Hollow, 83., 0.), (Stack, 24., 19.), [6220., 26., 23.], [2.1, 339., 6., 365.], Color::Pulse, Gesture::Pulse, Room::Echo),
        s("Cut Ice", (Alloy, 79., 0.), (Air, 46., 24.), [12400., 19., 16.], [1.8, 433., 2., 730.], Color::Crystal, Gesture::Strike, Room::Hall),
        s("Crown Dulcimer", (Hollow, 46., 0.), (Vowel, 13., 12.), [4970., 16., 22.], [3.2, 473., 4., 574.], Color::Breath, Gesture::Touch, Room::Chamber),
        s("Rubber Splice", (Core, 47., 0.), (Reed, 89., -12.), [2860., 49., 25.], [2.2, 266., 3., 267.], Color::Acid, Gesture::Strike, Room::Close),
    ],
    [
        // Pad
        s("Cathedral Halo", (Vowel, 35., 0.), (Air, 76., 12.), [6170., 19., 43.], [630., 1760., 87., 2760.], Color::Choir, Gesture::Bloom, Room::Cloud),
        s("Endless Fjord", (Hollow, 19., 0.), (Air, 28., 7.), [3990., 12., 38.], [870., 2110., 90., 3180.], Color::Breath, Gesture::Drift, Room::Hall),
        s("Obsidian Choir", (Vowel, 81., 0.), (Reed, 51., -12.), [3230., 27., 32.], [545., 1610., 83., 2075.], Color::Choir, Gesture::Sweep, Room::Hall),
        s("Brass Horizon", (Core, 45., 0.), (Stack, 63., 12.), [5580., 22., 36.], [345., 1510., 89., 1560.], Color::Warm, Gesture::Bloom, Room::Hall),
        s("Verdigris Film", (Reed, 67., 0.), (Alloy, 27., 0.), [2980., 26., 42.], [470., 1980., 85., 2310.], Color::Steel, Gesture::Vibrato, Room::Chamber),
        s("Moonstone Choirglass", (Alloy, 31., 0.), (Vowel, 77., 12.), [8290., 14., 29.], [740., 2300., 91., 3210.], Color::Crystal, Gesture::Drift, Room::Orbit),
        s("Ember Aurora", (Stack, 84., 0.), (Core, 62., -12.), [5240., 15., 31.], [360., 1580., 80., 1970.], Color::Warm, Gesture::Pulse, Room::Hall),
        s("Midsummer Hush", (Hollow, 7., 0.), (Vowel, 14., 0.), [1810., 13., 24.], [780., 1750., 89., 2460.], Color::Clear, Gesture::Drift, Room::Chamber),
        s("Astral Canopy", (Air, 90., 0.), (Stack, 40., 12.), [10900., 8., 35.], [650., 2470., 89., 3580.], Color::Breath, Gesture::Sweep, Room::Cloud),
        s("Crystalline Dunes", (Alloy, 55., 0.), (Hollow, 58., 19.), [6560., 24., 27.], [410., 1770., 78., 2380.], Color::Crystal, Gesture::Flutter, Room::Orbit),
        s("Opaline Vesper", (Vowel, 22., 0.), (Air, 49., 7.), [4550., 18., 36.], [970., 2100., 92., 3030.], Color::Choir, Gesture::Bloom, Room::Cloud),
        s("Tarnished Cinema", (Shards, 76., 0.), (Stack, 57., -12.), [2810., 34., 48.], [660., 1500., 91., 2640.], Color::Grit, Gesture::Drift, Room::Hall),
        s("Breathing Velvet", (Core, 31., 0.), (Hollow, 53., 0.), [2330., 19., 37.], [380., 1460., 87., 2180.], Color::Warm, Gesture::Bloom, Room::Plate),
        s("Dawn Static", (Air, 88., 0.), (Shards, 20., 12.), [7990., 20., 21.], [1000., 2690., 80., 4030.], Color::Breath, Gesture::Flutter, Room::Cloud),
        s("Heat Mirage Strings", (Reed, 25., 0.), (Stack, 75., 12.), [5740., 17., 49.], [570., 1410., 91., 2050.], Color::Pulse, Gesture::Vibrato, Room::Hall),
        s("Antarctic Bellfield", (Alloy, 84., 0.), (Air, 91., 24.), [9450., 14., 21.], [395., 2470., 69., 3290.], Color::Crystal, Gesture::Drift, Room::Hall),
        s("The Slow Crossing", (Hollow, 49., 0.), (Core, 10., -12.), [1910., 14., 47.], [1340., 2750., 85., 3690.], Color::Warm, Gesture::Sweep, Room::Cloud),
        s("Violet Causeway", (Stack, 86., 0.), (Vowel, 55., 7.), [7210., 24., 39.], [350., 1650., 82., 2300.], Color::Choir, Gesture::Pulse, Room::Orbit),
        s("Copper Cloudbank", (Reed, 87., 0.), (Alloy, 62., -12.), [3780., 29., 33.], [690., 1740., 76., 2900.], Color::Steel, Gesture::Rise, Room::Hall),
        s("Tidal Cord", (Core, 27., 0.), (Air, 36., 0.), [3180., 8., 52.], [1200., 2430., 89., 3790.], Color::Breath, Gesture::Drift, Room::Cloud),
        s("Lantern Over Snow", (Hollow, 42., 0.), (Vowel, 19., 19.), [4180., 17., 31.], [475., 1760., 74., 2320.], Color::Clear, Gesture::Bloom, Room::Chamber),
        s("Cerulean Tapestry", (Air, 31., 0.), (Alloy, 28., 12.), [8450., 16., 39.], [710., 2000., 90., 2920.], Color::Crystal, Gesture::Sweep, Room::Orbit),
        s("Hollow Cathedral", (Vowel, 67., 0.), (Shards, 49., 0.), [3620., 31., 28.], [850., 1880., 87., 3420.], Color::Choir, Gesture::Flutter, Room::Hall),
        s("Citadel at Rest", (Stack, 37., 0.), (Core, 54., -12.), [2860., 18., 37.], [420., 1900., 93., 2370.], Color::Warm, Gesture::Bloom, Room::Hall),
    ],
    [
        // Motion
        s("Orbit Clock", (Stack, 72., 0.), (Hollow, 46., 12.), [6440., 19., 32.], [12., 611., 83., 416.], Color::Pulse, Gesture::Pulse, Room::Orbit),
        s("Glass Chain Drive", (Alloy, 22., 0.), (Air, 83., 7.), [8630., 26., 26.], [28., 940., 71., 596.], Color::Crystal, Gesture::Stutter, Room::Echo),
        s("Ritual Step", (Reed, 85., 0.), (Vowel, 61., -12.), [3690., 39., 41.], [4., 423., 68., 320.], Color::Acid, Gesture::Stutter, Room::Booth),
        s("Waltz of Sparks", (Air, 70., 0.), (Shards, 35., 19.), [8970., 14., 22.], [30., 624., 67., 760.], Color::Breath, Gesture::Flutter, Room::Hall),
        s("Serrated Sequencer", (Shards, 87., 0.), (Stack, 19., -12.), [4410., 28., 35.], [5., 447., 80., 216.], Color::Grit, Gesture::Stutter, Room::Plate),
        s("Processional Wave", (Vowel, 72., 0.), (Reed, 23., 12.), [5880., 22., 27.], [110., 790., 70., 734.], Color::Choir, Gesture::Sweep, Room::Hall),
        s("Aurora Gate", (Core, 78., 0.), (Air, 40., 12.), [7110., 11., 38.], [22., 740., 83., 421.], Color::Clear, Gesture::Pulse, Room::Orbit),
        s("Quake Sequence", (Alloy, 61., 0.), (Core, 23., -12.), [2460., 35., 33.], [4., 381., 74., 256.], Color::Steel, Gesture::Pulse, Room::Booth),
        s("Switchyard", (Core, 94., 0.), (Hollow, 54., 0.), [5090., 38., 36.], [6., 365., 81., 192.], Color::Pulse, Gesture::Stutter, Room::Echo),
        s("Magnet Tides", (Shards, 31., 0.), (Vowel, 32., 0.), [4510., 23., 43.], [69., 860., 82., 606.], Color::Steel, Gesture::Sweep, Room::Chamber),
        s("Prismatic Clockwork", (Alloy, 75., 0.), (Hollow, 13., 19.), [10730., 13., 25.], [9., 640., 66., 820.], Color::Crystal, Gesture::Pulse, Room::Echo),
        s("Propulsion Choir", (Vowel, 91., 0.), (Stack, 81., -12.), [3610., 27., 46.], [53., 628., 86., 353.], Color::Choir, Gesture::Stutter, Room::Orbit),
        s("Silica Scan", (Air, 92., 0.), (Reed, 67., 12.), [7820., 21., 21.], [21., 967., 75., 951.], Color::Breath, Gesture::Flutter, Room::Orbit),
        s("Shiver Motor", (Reed, 86., 0.), (Hollow, 75., -12.), [3180., 46., 28.], [5.2, 372., 81., 229.], Color::Acid, Gesture::Pulse, Room::Booth),
        s("Ceremony of Glass", (Alloy, 41., 0.), (Vowel, 24., 7.), [6220., 17., 38.], [159., 965., 67., 878.], Color::Crystal, Gesture::Bloom, Room::Hall),
        s("Carbon Tremor", (Stack, 62., 0.), (Shards, 52., 12.), [5830., 28., 24.], [16., 555., 83., 477.], Color::Grit, Gesture::Flutter, Room::Plate),
        s("Night Bus Pulse", (Hollow, 66., 0.), (Core, 32., 12.), [2950., 11., 35.], [15., 780., 77., 377.], Color::Warm, Gesture::Pulse, Room::Chamber),
        s("Blue Relay", (Air, 57., 0.), (Alloy, 35., 19.), [8250., 16., 30.], [25., 792., 63., 693.], Color::Crystal, Gesture::Stutter, Room::Echo),
        s("Gyroscope", (Shards, 19., 0.), (Reed, 41., 7.), [5650., 29., 38.], [38., 663., 70., 593.], Color::Steel, Gesture::Drift, Room::Orbit),
        s("Chorus Engine", (Vowel, 33., 0.), (Hollow, 72., 12.), [4900., 23., 47.], [69., 719., 78., 732.], Color::Choir, Gesture::Pulse, Room::Hall),
        s("Burner Matrix", (Core, 89., 0.), (Alloy, 48., 0.), [3030., 51., 36.], [3.4, 469., 74., 320.], Color::Acid, Gesture::Stutter, Room::Plate),
        s("Winter Telegraph", (Reed, 31., 0.), (Air, 84., 24.), [6930., 13., 21.], [31., 830., 52., 972.], Color::Breath, Gesture::Sweep, Room::Cloud),
        s("Deep Radar", (Hollow, 29., 0.), (Vowel, 63., -12.), [2120., 26., 37.], [13., 670., 72., 426.], Color::Pulse, Gesture::Flutter, Room::Echo),
        s("Helix March", (Stack, 43., 0.), (Core, 67., 12.), [6090., 17., 41.], [17., 561., 83., 461.], Color::Warm, Gesture::Pulse, Room::Hall),
    ],
    [
        // Texture
        s("Ice Under Radio", (Air, 87., 0.), (Shards, 40., 12.), [10700., 13., 35.], [620., 2000., 77., 2870.], Color::Breath, Gesture::Flutter, Room::Cloud),
        s("Sunken Transmitter", (Reed, 61., 0.), (Alloy, 70., -12.), [3180., 32., 27.], [430., 2320., 72., 2950.], Color::Steel, Gesture::Drift, Room::Chamber),
        s("Vocal Fossil", (Vowel, 91., 0.), (Hollow, 40., 19.), [5390., 31., 26.], [745., 2030., 85., 3400.], Color::Choir, Gesture::Sweep, Room::Hall),
        s("Blind Observatory", (Shards, 18., 0.), (Air, 90., 24.), [8470., 19., 36.], [910., 2340., 69., 3160.], Color::Crystal, Gesture::Rise, Room::Orbit),
        s("Ash Under Ice", (Alloy, 25., 0.), (Reed, 27., -12.), [2270., 27., 35.], [385., 2040., 80., 2290.], Color::Grit, Gesture::Drift, Room::Hall),
        s("Prismatic Rain", (Air, 65., 0.), (Alloy, 84., 19.), [13100., 11., 22.], [590., 2600., 74., 4010.], Color::Crystal, Gesture::Pulse, Room::Cloud),
        s("Signal in the Dunes", (Hollow, 87., 0.), (Air, 23., 7.), [5120., 18., 30.], [520., 1770., 83., 2860.], Color::Breath, Gesture::Vibrato, Room::Echo),
        s("Eclipse Murmur", (Vowel, 66., 0.), (Stack, 32., -12.), [2690., 24., 29.], [980., 1900., 88., 3730.], Color::Choir, Gesture::Bloom, Room::Cloud),
        s("Scattered Prism", (Shards, 63., 0.), (Alloy, 64., 12.), [7910., 23., 40.], [450., 1960., 81., 2580.], Color::Steel, Gesture::Flutter, Room::Orbit),
        s("Whale Receiver", (Core, 14., 0.), (Vowel, 27., -12.), [2250., 16., 33.], [1120., 2480., 83., 3730.], Color::Warm, Gesture::Rise, Room::Cloud),
        s("An Empty Station", (Air, 50., 0.), (Hollow, 42., 12.), [6030., 9., 20.], [810., 2710., 76., 4120.], Color::Breath, Gesture::Drift, Room::Hall),
        s("Lunar Grating", (Reed, 95., 0.), (Alloy, 26., 19.), [4210., 32., 27.], [516., 1940., 83., 2570.], Color::Pulse, Gesture::Stutter, Room::Echo),
        s("Cinder Dust", (Stack, 91., 0.), (Shards, 38., 0.), [3600., 38., 45.], [470., 1700., 66., 2330.], Color::Grit, Gesture::Sweep, Room::Chamber),
        s("Heavenly Circuit Break", (Alloy, 94., 0.), (Air, 36., 24.), [12100., 16., 30.], [740., 2580., 68., 3570.], Color::Crystal, Gesture::Flutter, Room::Cloud),
        s("Ghost Harmonics", (Vowel, 29., 0.), (Reed, 71., 19.), [5570., 22., 36.], [651., 1930., 82., 3020.], Color::Choir, Gesture::Drift, Room::Hall),
        s("Tectonic Film", (Stack, 19., -12.), (Shards, 52., 0.), [1790., 29., 27.], [840., 2330., 90., 3680.], Color::Steel, Gesture::Pulse, Room::Hall),
        s("Threaded Halos", (Hollow, 46., 0.), (Air, 78., 12.), [7550., 14., 42.], [660., 2050., 81., 3380.], Color::Clear, Gesture::Bloom, Room::Cloud),
        s("Rust and Halite", (Reed, 78., 0.), (Shards, 71., 7.), [4880., 34., 29.], [416., 1700., 72., 2660.], Color::Acid, Gesture::Sweep, Room::Chamber),
        s("Porcelain Scintilla", (Alloy, 69., 0.), (Hollow, 21., 24.), [9310., 13., 21.], [692., 2130., 68., 3190.], Color::Crystal, Gesture::Drift, Room::Orbit),
        s("Granite Choir", (Vowel, 85., 0.), (Core, 55., -12.), [2840., 20., 41.], [895., 2130., 91., 3690.], Color::Choir, Gesture::Bloom, Room::Hall),
        s("Morning Capacitors", (Air, 69., 0.), (Stack, 62., 7.), [10950., 17., 28.], [790., 2030., 83., 3290.], Color::Breath, Gesture::Pulse, Room::Cloud),
        s("Kelp Forest Radio", (Hollow, 78., 0.), (Vowel, 43., 0.), [2440., 26., 29.], [746., 2250., 89., 3050.], Color::Pulse, Gesture::Flutter, Room::Echo),
        s("Carbon Flurries", (Shards, 64., 0.), (Alloy, 46., 12.), [8210., 31., 25.], [476., 1920., 65., 2870.], Color::Steel, Gesture::Stutter, Room::Orbit),
        s("Light Through Fog", (Air, 22., 0.), (Core, 64., 12.), [6570., 9., 41.], [1250., 2780., 86., 4300.], Color::Breath, Gesture::Sweep, Room::Cloud),
    ],
    [
        // Synth FX
        s("Iron Gate Impact", (Core, 57., -12.), (Alloy, 80., 7.), [5570., 29., 33.], [1., 260., 0., 670.], Color::Steel, Gesture::Drop, Room::Hall),
        s("Event Horizon Riser", (Shards, 55., 0.), (Air, 92., 12.), [6700., 21., 32.], [960., 840., 82., 1490.], Color::Breath, Gesture::Rise, Room::Cloud),
        s("Concrete Kick", (Core, 1., -12.), (Core, 39., 0.), [1540., 6., 8.], [1., 232., 0., 240.], Color::Clear, Gesture::Drop, Room::Close),
        s("Tidal Sweep", (Air, 95., 0.), (Vowel, 18., 7.), [9510., 18., 24.], [720., 1090., 45., 1710.], Color::Breath, Gesture::Sweep, Room::Orbit),
        s("Molten Latch", (Reed, 38., 0.), (Shards, 83., 19.), [4750., 41., 27.], [2., 197., 3., 286.], Color::Grit, Gesture::Flutter, Room::Echo),
        s("Ice Bell Fall", (Alloy, 81., 0.), (Air, 41., 24.), [10570., 15., 26.], [4., 658., 0., 1320.], Color::Crystal, Gesture::Drop, Room::Hall),
        s("Breaker Low Hit", (Hollow, 13., -12.), (Core, 68., 0.), [2490., 16., 38.], [2., 477., 0., 690.], Color::Warm, Gesture::Drop, Room::Chamber),
        s("Stratosphere Stinger", (Stack, 51., 0.), (Vowel, 64., 12.), [7850., 20., 28.], [28., 553., 8., 1530.], Color::Choir, Gesture::Rise, Room::Hall),
        s("Short Circuit Snare", (Shards, 95., 0.), (Alloy, 77., 19.), [8860., 35., 27.], [1., 103., 0., 228.], Color::Steel, Gesture::Strike, Room::Plate),
        s("Fissure Sweep", (Vowel, 84., 0.), (Reed, 20., -12.), [3850., 44., 33.], [78., 737., 28., 790.], Color::Acid, Gesture::Sweep, Room::Echo),
        s("Pressure Door", (Stack, 49., -12.), (Alloy, 22., 7.), [4100., 26., 31.], [1.2, 315., 0., 800.], Color::Grit, Gesture::Drop, Room::Hall),
        s("Satellite Chirp", (Hollow, 52., 0.), (Air, 27., 24.), [6680., 16., 36.], [3.7, 293., 3., 570.], Color::Pulse, Gesture::Flutter, Room::Echo),
        s("Plasma Ribbon", (Shards, 27., 0.), (Vowel, 66., 12.), [8180., 23., 33.], [460., 630., 72., 1550.], Color::Steel, Gesture::Rise, Room::Orbit),
        s("Kiln Pop", (Core, 32., 0.), (Reed, 86., 12.), [3590., 19., 24.], [1.3, 92., 0., 125.], Color::Warm, Gesture::Drop, Room::Close),
        s("Solar Noise Tail", (Air, 85., 0.), (Alloy, 68., 7.), [13200., 22., 37.], [71., 1250., 21., 2250.], Color::Breath, Gesture::Sweep, Room::Cloud),
        s("Vacuum Ping", (Alloy, 38., 0.), (Hollow, 62., 19.), [5410., 27., 28.], [2., 270., 2., 420.], Color::Crystal, Gesture::Strike, Room::Echo),
        s("Vox Downlifter", (Vowel, 98., 0.), (Reed, 28., -12.), [4480., 35., 23.], [143., 650., 14., 883.], Color::Choir, Gesture::Drop, Room::Hall),
        s("Magnet Flechette", (Reed, 79., 0.), (Shards, 75., 12.), [7010., 32., 24.], [3., 161., 1., 289.], Color::Acid, Gesture::Stutter, Room::Booth),
        s("Bright Atmospheric Hit", (Stack, 78., 0.), (Air, 79., 12.), [9070., 17., 35.], [4., 788., 0., 1760.], Color::Crystal, Gesture::Strike, Room::Cloud),
        s("Power-Down Siren", (Core, 89., 0.), (Vowel, 59., 7.), [5100., 27., 27.], [34., 581., 29., 720.], Color::Pulse, Gesture::Drop, Room::Echo),
        s("The Last Beacon", (Air, 65., 0.), (Hollow, 23., 19.), [9770., 10., 19.], [375., 912., 55., 1720.], Color::Breath, Gesture::Rise, Room::Hall),
        s("Pressure Wave", (Hollow, 7., -12.), (Core, 13., 0.), [980., 11., 24.], [2., 634., 3., 570.], Color::Clear, Gesture::Drop, Room::Close),
        s("Terminal Arc", (Shards, 84., 0.), (Alloy, 49., 7.), [6910., 42., 33.], [1.8, 274., 0., 395.], Color::Grit, Gesture::Flutter, Room::Plate),
        s("Minute to Daybreak", (Vowel, 54., 0.), (Air, 56., 12.), [6220., 16., 41.], [1140., 1110., 84., 2750.], Color::Choir, Gesture::Rise, Room::Cloud),
    ],
];
