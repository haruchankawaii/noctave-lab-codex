use super::*;
pub const COUNT: usize = 480;
pub const SELECTORS: [usize; 2] = [0, 1];
pub fn is_selection(i: usize) -> bool {
    i < 2
}
/// CC1 and CC11 retain their Forge 1.0 host assignments when Live is off.
pub fn mapping(p: &Patch, ch: u8, cc: u8) -> Option<usize> {
    if ch >= 16 {
        return None;
    }
    if p.ix(MIDI) == 0 {
        return match cc {
            1 => Some(98),
            11 => Some(91),
            _ => None,
        };
    }
    if p.ix(CHANNEL) != 0 && p.ix(CHANNEL) != ch as usize + 1 {
        return None;
    }
    Some(match cc {
        1 => 98,
        7 => VOLUME,
        11 => 91,
        20 => 1,
        21 => DROP,
        22 => HOWL,
        23 => BOOST,
        24..=27 => SKIP + (cc - 24) as usize,
        28 => 14,
        29 => 8,
        80..=83 => SWITCH + (cc - 80) as usize,
        _ => return None,
    })
}
pub fn foot_control(p: &mut Patch, ch: u8, cc: u8, value: u8) -> bool {
    if p.ix(MIDI) == 0 || value > 127 {
        return false;
    }
    let Some(id) = mapping(p, ch, cc) else {
        return false;
    };
    let before = *p;
    set_parameter(p, id, value as f32 / 127.) && *p != before
}
pub fn options(i: usize) -> &'static [&'static str] {
    match i {
        1 => &["A", "B", "C", "D"],
        13 => &["Live 2x", "Studio 4x", "Ultra 8x"],
        14 | 39 | 83 | 92 | 96 | NAM | SKIP..=135 | MIDI | BOOST | SWITCH..=143 => &["Off", "On"],
        DROP => &[
            "Original", "-1 st", "-2 st", "-3 st", "-4 st", "-5 st", "-6 st", "-7 st", "-8 st",
            "-9 st", "-10 st", "-11 st", "-12 st",
        ],
        PICK => &[
            "Original",
            "Bright single",
            "Glass neck",
            "Vintage P90",
            "Warm humbucker",
            "Hot bridge",
            "Active ceramic",
        ],
        OVERTONE => &[
            "Fundamental",
            "Octave",
            "Fifth + octave",
            "Two octaves",
            "Fifth harmonic",
        ],
        DOUBLE => &["Classic", "Double track", "Wide split", "Quad track"],
        IR_A | IR_B => &[
            "Stock cab",
            "Green 57 I",
            "Green 57 II",
            "Green 57 III",
            "Green 606 I",
            "Green 57 IV",
            "Green 606 II",
            "Custom IR",
        ],
        NAM_CAB => &["Auto", "Through cab", "Direct"],
        CHANNEL => &[
            "Omni", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14",
            "15", "16",
        ],
        15 | 16 => &[
            "Ivory Twin",
            "Crystal State",
            "Velvet Jazz",
            "California Glass",
            "Royal Chime",
            "Honeycomb",
            "Amber Drive",
            "Sunset Deluxe",
            "British Crown",
            "Silver Jubilee",
            "Red Velvet",
            "Golden Era",
            "Scarlet Lead",
            "Solar Flare",
            "Iron Cathedral",
            "Black Summit",
            "Redline 51",
            "Rectified Titan",
            "Obsidian",
            "Architect",
            "Monolith",
            "Abyssal",
            "Funeral Sun",
            "White Noise",
        ],
        20 | 21 => &[
            "Vintage 30 I",
            "DV-77 II",
            "Rockdriver III",
            "Kaiju Tamer",
            "Iceburn",
            "Vertical",
            "Joe",
            "Big Bubba",
            "Devils",
            "October",
            "Wumbo",
            "World Collider",
            "Cannibal Choir",
            "Cathode Ray",
            "Impaler Jim",
            "Practice 1x8",
            "Tweed 1x10",
            "Open 1x12",
            "Boutique 1x12",
            "British 2x12",
            "American 2x12",
            "Modern 2x12",
            "Classic 4x12",
            "Vintage 4x12",
            "Modern 4x12",
            "Oversize 4x12",
            "Deep 4x12",
            "Dark 1x15",
            "Radio",
            "Glass 2x10",
            "Studio 1x12",
            "Direct",
        ],
        22 | 23 => &[
            "Dynamic 57",
            "Dynamic 606",
            "Dynamic 421",
            "Dynamic 7",
            "Ribbon 121",
            "Ribbon 160",
            "Ribbon 44",
            "Condenser 87",
            "Pencil 84",
            "Tube 47",
            "Room pair",
            "Flat",
        ],
        38 => &["6L6", "EL34", "EL84", "KT88", "6V6"],
        57..=60 => &[
            "Empty",
            "Gate",
            "Adaptive gate",
            "Compressor",
            "Sustain",
            "Limiter",
            "Expander",
            "Green drive",
            "Transparent drive",
            "Blues drive",
            "Treble boost",
            "Tight boost",
            "Clean boost",
            "Classic distortion",
            "Modern distortion",
            "Hard clip",
            "Metal drive",
            "Rat drive",
            "Amp breakup",
            "Vintage fuzz",
            "Big fuzz",
            "Octave fuzz",
            "Gated fuzz",
            "Silicon fuzz",
            "Velcro fuzz",
            "Chorus",
            "Ensemble",
            "Flanger",
            "Phaser",
            "Tremolo",
            "Vibrato",
            "Octaver",
            "Harmonizer",
            "Detune",
            "Pitch shift",
            "Whammy",
            "Micro pitch",
            "Wah",
            "Auto wah",
            "Envelope filter",
            "Graphic contour",
            "Parametric peak",
            "Resonant filter",
            "Bitcrusher",
            "Ring modulator",
            "Reverse",
            "Glitch",
            "Stutter",
            "Tape degradation",
        ],
        66 => &[
            "Off", "Chorus", "Ensemble", "Flanger", "Phaser", "Tremolo", "Vibrato",
        ],
        69 => &[
            "Off",
            "Analog",
            "Digital",
            "Tape echo",
            "Ping pong",
            "Dual delay",
            "Reverse",
            "Diffusion",
            "Multi tap",
        ],
        73 => &[
            "Off",
            "Studio room",
            "Hall",
            "Cathedral",
            "Plate",
            "Spring",
            "Shimmer",
            "Reverse",
            "Infinite bloom",
            "Dark chamber",
            "Cloud",
        ],
        77 => &[
            "Off",
            "Granular",
            "Freeze",
            "Sustain bed",
            "Swell",
            "Slow attack",
            "Spectral blur",
            "Drone",
            "Tape warble",
            "Vinyl",
            "Lo-fi radio",
            "Feedback",
            "Harmonic shimmer",
        ],
        79 => &[
            "Off",
            "Dynamic EQ",
            "Multiband",
            "Stereo imager",
            "Tape saturation",
            "Transient shaper",
            "Limiter",
        ],
        89 => &["Free", "1/8", "1/8 dotted", "1/4", "1/2"],
        _ => &[],
    }
}
pub struct Program {
    pub name: &'static str,
    pub genre: &'static str,
    pub patch: Patch,
}
pub fn factory() -> &'static [Program] {
    static LIB: std::sync::OnceLock<Vec<Program>> = std::sync::OnceLock::new();
    LIB.get_or_init(|| {
        let mut bank = Vec::with_capacity(COUNT);
        for (g, line) in include_str!("programs.txt").lines().enumerate() {
            let mut parts = line.split('|');
            let genre = parts.next().unwrap();
            for (j, name) in parts.enumerate() {
                bank.push(Program {
                    name,
                    genre,
                    patch: voice(g, j),
                })
            }
        }
        assert_eq!(bank.len(), COUNT);
        bank
    })
}
pub fn set_parameter(p: &mut Patch, i: usize, x: f32) -> bool {
    if (SWITCH..N).contains(&i) {
        if x >= 0.5 && x <= 1. && p.0[MIDI] >= 0.5 {
            return set_parameter(p, 1, (i - SWITCH) as f32 / 3.);
        }
        return (0.0..=1.0).contains(&x);
    }
    if !p.set_normalized(i, x) {
        return false;
    }
    if i < 2 {
        let globals = [p.0[10], p.0[13], p.0[14], p.0[90]];
        let mut next = factory()[p.ix(0)].patch;
        if i == 1 {
            match p.ix(i) {
                1 => {
                    next.0[2] *= 0.55;
                    next.0[41] = 0.38;
                    next.0[17] = 0.45;
                    next.0[8] *= 0.55;
                }
                2 => {
                    next.put(57, 11.);
                    next.0[6] = 0.9;
                    next.0[2] = (next.0[2] + 0.13).min(1.);
                    next.0[8] *= 0.35;
                }
                3 => {
                    next.put(69, 4.);
                    next.0[72] = 0.36;
                    next.0[29] = 0.69;
                    next.0[8] = 0.64;
                    next.0[54] = 0.54;
                }
                _ => {}
            }
            next.0[1] = x;
        }
        for (k, v) in [10, 13, 14, 90].into_iter().zip(globals) {
            next.0[k] = v
        }
        // Guitar, retuning and controller setup belong to the player.
        for k in [DROP, PICK, PICK_POS, PICK_LOAD, MIDI, CHANNEL, VOLUME] {
            if i == 1 || p.0[MIDI] >= 0.5 || k == DROP || k == CHANNEL || k == MIDI {
                next.0[k] = p.0[k];
            }
        }
        if i == 1 {
            next.0[MATCH..SKIP].copy_from_slice(&p.0[MATCH..SKIP]);
        }
        *p = next;
    }
    true
}
// Amp family, alternate head, cabinet, drive, tightness, ambience, signature pedal, modulation, delay and room.
const RIGS: [[usize; 12]; 24] = [
    [0, 1, 3, 17, 24, 35, 39, 3, 1, 2, 1, 0],
    [2, 7, 0, 27, 32, 20, 23, 3, 0, 0, 4, 4],
    [5, 6, 7, 16, 43, 34, 21, 9, 5, 3, 5, 0],
    [3, 1, 4, 20, 22, 75, 12, 39, 4, 0, 1, 0],
    [7, 0, 2, 18, 27, 43, 36, 3, 1, 5, 4, 0],
    [0, 4, 5, 29, 31, 60, 18, 3, 0, 2, 5, 0],
    [3, 7, 4, 30, 26, 52, 35, 8, 2, 4, 4, 0],
    [4, 10, 5, 19, 41, 41, 42, 8, 1, 3, 5, 0],
    [1, 4, 7, 20, 25, 72, 38, 3, 2, 4, 2, 0],
    [9, 4, 13, 21, 48, 65, 23, 12, 1, 2, 4, 0],
    [8, 11, 9, 23, 54, 45, 21, 9, 0, 1, 5, 0],
    [10, 9, 8, 22, 57, 57, 24, 17, 3, 3, 4, 0],
    [9, 10, 16, 22, 53, 68, 16, 7, 0, 0, 1, 0],
    [11, 15, 12, 0, 62, 55, 22, 10, 0, 1, 2, 0],
    [13, 12, 4, 3, 52, 59, 39, 8, 4, 5, 2, 0],
    [15, 9, 18, 6, 65, 68, 16, 7, 0, 2, 4, 0],
    [16, 17, 18, 0, 58, 86, 9, 11, 0, 0, 1, 0],
    [19, 20, 16, 2, 51, 93, 7, 11, 0, 0, 1, 0],
    [21, 20, 17, 12, 61, 88, 11, 11, 0, 0, 9, 0],
    [22, 23, 17, 27, 79, 26, 38, 20, 3, 1, 9, 0],
    [23, 4, 10, 19, 58, 31, 74, 20, 1, 7, 7, 0],
    [14, 4, 7, 21, 43, 40, 66, 8, 5, 4, 2, 0],
    [1, 3, 0, 17, 25, 34, 83, 4, 2, 5, 6, 4],
    [5, 2, 23, 28, 38, 29, 57, 48, 6, 6, 9, 10],
];
// Twenty playing roles per genre. Alternative signal paths, not versions of one patch.
// amp choice, gain delta, extra pedal, modulation, delay, reverb, width, blend, EQ tilt
const ROLES: [[i32; 9]; 20] = [
    [0, 0, 0, -1, -1, -1, 57, 18, 0],
    [1, -9, 3, 0, 0, 1, 36, 0, 7],
    [2, 9, 12, 0, 1, 4, 59, 27, 4],
    [0, -15, 25, 0, 4, 2, 83, 39, 9],
    [1, 7, 10, 5, 3, 5, 46, 0, -4],
    [2, -4, 8, 2, 5, 3, 76, 14, 5],
    [0, 12, 4, 0, 2, 4, 52, 9, -5],
    [1, -10, 38, 4, 0, 1, 39, 28, 13],
    [2, 4, 40, 0, 0, 9, 64, 8, -11],
    [0, -8, 36, 1, 8, 6, 94, 34, 11],
    [2, 10, 7, 0, 0, 1, 34, 0, 6],
    [1, -6, 28, 0, 3, 2, 65, 22, -9],
    [0, 3, 33, 0, 4, 4, 85, 16, 6],
    [1, 12, 18, 0, 1, 5, 41, 10, -8],
    [2, -11, 29, 1, 6, 7, 88, 44, -4],
    [0, 6, 31, 0, 0, 9, 55, 19, -13],
    [2, -8, 27, 0, 7, 10, 78, 30, 5],
    [1, 1, 41, 3, 2, 3, 68, 13, 3],
    [0, -14, 32, 2, 5, 8, 92, 41, 0],
    [2, 8, 5, 0, 0, 1, 43, 0, 12],
];
fn voice(g: usize, j: usize) -> Patch {
    let [
        a,
        b,
        c,
        cab,
        gain,
        tight,
        space,
        pedal,
        modu,
        delay,
        room,
        creative,
    ] = RIGS[g];
    let [choice, delta, extra, m, d, r, width, blend, tilt] = ROLES[j];
    let amp = [a, b, c][choice as usize];
    let heavy = (15..20).contains(&g);
    let lush = (20..23).contains(&g);
    let mut p = Patch::neutral();
    let mut put = |i, x| p.put(i, x as f32);
    let box_id = if j == 0 {
        cab
    } else if heavy || (amp >= 8 && j % 2 == 0) {
        (cab + j * 7 + g) % 15
    } else {
        15 + (cab + j * 3 + g) % 16
    };
    let pick = |v: i32, base: usize| if v < 0 { base as i32 } else { v };
    let drive = (gain as i32 + delta).clamp(10, 94);
    let mood = space as i32;
    let vals = [
        (20 * g + j) as i32,
        0,
        drive,
        54 - tilt,
        55 + tilt,
        48 + tilt,
        tight as i32,
        width,
        (mood + if j == 18 { 18 } else { 0 }).min(98),
        -5,
        0,
        if heavy { -60 } else { -78 },
        if heavy { 62 } else { 215 },
        1,
        0,
        amp as i32,
        if amp == b { a } else { b } as i32,
        blend,
        -blend,
        blend * 2,
        box_id as i32,
        if heavy {
            (g + j + 4) % 15
        } else {
            17 + (g + j) % 11
        } as i32,
        (j % 10) as i32,
        ((j + 4) % 11) as i32,
        38 - tilt,
        61 + tilt,
        18,
        38,
        50 - tilt,
        if heavy { 44 } else { 54 },
        51 + tilt,
        48 + tilt,
        55,
        51,
        if heavy { 17 } else { 56 },
        48 + tilt,
        58,
        36,
        (amp % 5) as i32,
        (j == 7) as i32,
        62,
        if heavy { 3 } else { 8 },
        50 - tilt,
        32,
        28,
        if heavy { 48 } else { 15 },
        if heavy { 43 } else { 0 },
        26,
        18,
        13,
        if heavy { 41 } else { 21 },
        20,
        19,
        20,
        if j == 6 { 58 } else { 13 },
        10,
        if width > 60 { 32 } else { 0 },
        pedal as i32,
        if extra == pedal as i32 { 0 } else { extra },
        0,
        0,
        if heavy { 27 } else { 39 },
        27,
        42,
        47,
        if extra >= 25 { 1 } else { 4 },
        pick(m, modu),
        1,
        32,
        pick(d, delay),
        [
            337, 98, 116, 432, 147, 285, 394, 214, 183, 478, 92, 306, 355, 162, 513, 243, 368, 274,
            596, 77,
        ][j],
        if lush { 58 } else { 29 },
        if lush { 49 } else { 28 },
        pick(r, room),
        if lush { 78 } else { 38 },
        47 - tilt,
        if lush { 66 } else { 39 },
        if g == 23 {
            1 + (j % 12) as i32
        } else {
            creative as i32
        },
        38,
        1 + (j % 6) as i32,
        27,
        if heavy { 61 } else { 74 },
        if heavy { 8900 } else { 12600 },
        0,
        9,
        drive / 2,
        26,
        29,
        0,
        0,
        120,
        100,
        0,
        51 + tilt,
        44,
        34,
        (g == 20 && j % 2 == 0) as i32,
        12,
        0,
    ];
    assert_eq!(vals.len(), LEGACY);
    for (i, x) in vals.into_iter().enumerate() {
        put(i, x)
    }
    const TRIMS: [f32; 480] = include!("trim.rs");
    p.put(9, -5. + TRIMS[20 * g + j]);
    // Voicing notes: narrow dynamic mid boost for rhythm, roomier spaced pairs on the clean banks.
    let (distance, second, character, wet, feel, mod_rate) = [
        (0.31, 7, 25, 0.11, 0.52, 0.54),
        (0.57, 6, 3, 0.18, 0.16, 0.19),
        (0.21, 4, 5, 0.17, 0.42, 0.44),
        (0.09, 8, 40, 0.19, 0.82, 0.86),
        (0.47, 4, 26, 0.27, 0.24, 0.27),
        (0.13, 2, 10, 0.17, 0.68, 0.77),
        (0.24, 7, 36, 0.23, 0.45, 0.37),
        (0.65, 5, 48, 0.21, 0.28, 0.32),
        (0.17, 1, 25, 0.22, 0.71, 0.63),
        (0.18, 0, 12, 0.12, 0.62, 0.55),
        (0.37, 4, 18, 0.12, 0.31, 0.2),
        (0.28, 2, 28, 0.11, 0.37, 0.31),
        (0.1, 0, 8, 0.17, 0.69, 0.44),
        (0.2, 3, 5, 0.11, 0.51, 0.48),
        (0.32, 9, 33, 0.23, 0.58, 0.14),
        (0.19, 2, 7, 0.11, 0.55, 0.3),
        (0.1, 1, 2, 0.22, 0.78, 0.17),
        (0.08, 0, 40, 0.13, 0.8, 0.21),
        (0.15, 3, 6, 0.14, 0.66, 0.31),
        (0.46, 6, 19, 0.09, 0.18, 0.16),
        (0.64, 4, 26, 0.24, 0.19, 0.24),
        (0.73, 10, 25, 0.21, 0.35, 0.52),
        (0.87, 10, 36, 0.29, 0.23, 0.33),
        (0.61, 5, 30, 0.18, 0.39, 0.72),
    ][g];
    p.0[44] = feel;
    p.0[95] = mod_rate;
    p.0[26] = distance;
    p.put(23, second as f32);
    if extra != character && pedal != character as usize {
        p.put(59, character as f32);
        p.0[63] = wet;
    }
    p.0[86] = if heavy { 0.19 } else { 0.38 + 0.28 * distance };
    let placement = [
        0.19, 0.32, 0.57, 0.72, 0.86, 0.41, 0.54, 0.25, 0.61, 0.78, 0.13, 0.38, 0.64, 0.31, 0.9,
        0.43, 0.85, 0.53, 0.95, 0.09,
    ][j];
    p.0[88] = placement * distance;
    p.0[24] = placement * 0.8;
    p.0[68] = (p.0[68] + distance * 0.31).min(1.);
    p.0[72] = (p.0[72] + distance * 0.21).min(1.);
    if matches!(g, 4 | 6 | 8) {
        p.0[56] += 0.11;
    }
    // Black Ice gets a detuned return above the tight rhythm path.
    if g == 18 && j == 6 {
        p.put(60, 33.);
        p.put(64, 34.);
        p.put(65, 3.);
        p.put(69, 5.);
        p.put(72, 31.);
        p.put(8, 29.);
        p.put(9, p.v(9) - 0.6);
    }
    p.0[67] = PARAMS[67].normalized([0.34, 0.69, 1.2, 2.8, 4.5][j % 5]);
    // Individual arrangements for roles with similar dry attacks. These are
    // part of the patch so their controls remain editable and automatable.
    let voicing: &[(usize, f32)] = match 20 * g + j + 1 {
        11 => &[(66, 2.), (68, 42.), (67, 0.37), (56, 21.)], // White Tile, wide glints
        40 => &[
            (20, 16.),
            (69, 1.),
            (70, 92.),
            (72, 51.),
            (8, 47.),
            (71, 9.),
        ], // Session Cat
        182 => &[
            (66, 1.),
            (68, 48.),
            (67, 0.64),
            (69, 2.),
            (70, 168.),
            (72, 31.),
            (8, 44.),
        ],
        198 => &[(20, 8.), (66, 4.), (68, 38.), (67, 0.72)],
        66 => &[(58, 39.), (62, 34.), (65, 2.), (68, 15.)], // Envelope accents on the funk upstroke
        107 => &[
            (20, 19.),
            (69, 3.),
            (70, 135.),
            (71, 16.),
            (72, 51.),
            (8, 58.),
        ],
        71 => &[(58, 38.), (62, 23.), (95, 54.), (65, 2.)],
        116 => &[(20, 17.), (66, 5.), (67, 3.9), (68, 47.), (28, 57.)],
        91 => &[(69, 3.), (70, 252.), (72, 48.), (8, 62.), (75, 72.)],
        102 => &[
            (69, 2.),
            (70, 86.),
            (71, 6.),
            (72, 59.),
            (8, 55.),
            (48, 12.),
        ],
        180 => &[(66, 2.), (68, 47.), (67, 0.22), (56, 26.)],
        242 => &[
            (15, 4.),
            (16, 10.),
            (17, 29.),
            (20, 19.),
            (66, 1.),
            (68, 41.),
            (67, 0.41),
        ],
        343 => &[
            (66, 3.),
            (67, 0.19),
            (68, 24.),
            (20, 12.),
            (21, 2.),
            (17, 35.),
            (28, 43.),
            (29, 59.),
            (44, 85.),
        ],
        366 => &[
            (20, 6.),
            (69, 1.),
            (70, 352.),
            (72, 49.),
            (8, 51.),
            (71, 33.),
        ],
        355 => &[(20, 1.), (66, 3.), (67, 0.19), (68, 31.)],
        362 => &[(20, 8.), (21, 4.), (17, 39.), (33, 77.), (24, 59.)],
        _ => &[],
    };
    for &(id, value) in voicing {
        p.put(id, value);
    }
    // Sculpt the response of a new recall. A serialized 1.0 program keeps
    // the old voice and neutral 1.1 settings until deliberately reselected.
    let (palm, ring, touch, hold) = match g {
        16 => (47., 16., 32., 19.),
        17 => (72., 24., 47., 13.),
        18 => (82., 14., 37., 25.),
        19 => (19., 14., 12., 48.),
        20 => (0., 27., 12., 56.),
        21 => (0., 23., 22., 50.),
        22 => (0., 32., 9., 72.),
        _ => (0., 0., 0., 0.),
    };
    for (i, x) in [(PALM, palm), (CHIME, ring), (TOUCH, touch), (HOLD, hold)] {
        p.put(i, x)
    }
    match g {
        17 | 18 => {
            p.put(
                DOUBLE,
                if g == 18 && matches!(j, 0 | 2 | 8 | 14) {
                    3.
                } else {
                    1.
                },
            );
            p.put(GAP, if g == 17 { 9.5 } else { 15. });
            p.put(DRIFT, if g == 17 { 1.4 } else { 3.2 });
            p.put(TIMING, if g == 17 { 8. } else { 20. });
            p.put(
                56,
                if matches!(j, 0 | 5 | 8 | 10 | 13 | 16 | 18) {
                    29.
                } else {
                    13.
                },
            );
            if matches!(j, 1 | 7 | 11 | 17) {
                p.put(IR_B, if g == 17 { 1. } else { 4. });
            }
        }
        20..=22 => {
            p.put(DOUBLE, if g == 20 { 3. } else { 1. });
            p.put(GAP, if g == 20 { 26. } else { 19. });
            p.put(DRIFT, if g == 20 { 9. } else { 4. });
            p.put(
                56,
                if matches!(j, 0 | 2 | 3 | 9 | 12 | 16) {
                    47.
                } else {
                    23.
                },
            );
            if matches!(j, 0 | 2 | 5 | 9 | 14 | 16) {
                p.put(IR_A, [3., 5., 2.][g - 20]);
            }
            if (g, j) == (20, 9) || (g, j) == (21, 19) {
                p.put(HOWL, 24.);
                p.put(BLOOM, 1200.);
                p.put(OVERTONE, 2.);
            }
        }
        2 | 7 | 10 | 13 if matches!(j, 2 | 6 | 8 | 13 | 18) => p.put(
            IR_A,
            match g {
                2 => 6.,
                7 => 4.,
                10 => 5.,
                _ => 1.,
            },
        ),
        _ => {}
    }
    p
}
