use crate::parameter::Parameter;
pub const SOURCE_COUNT: usize = 256;
pub const ELECTRONIC: usize = 36;
pub const LIVE_KITS: usize = 12;
const BEND_CENTER: f32 = 8192. / 16383.;
macro_rules! parameters {
    ($($id:ident: $parameter:expr);+ $(;)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        #[repr(usize)]
        pub enum P { $($id,)+ Count }
        pub const PARAMS: [Parameter; P::Count as usize] = [$($parameter),+];
    };
}

parameters! {
    Program: Parameter::program(PRESETS.len());
    Output: Parameter::continuous("Output", "dB", -36., 4.);
    Kick: Parameter::continuous("Kick","%",0.,150.);
    Snare: Parameter::continuous("Snare and clap","%",0.,150.);
    Hats: Parameter::continuous("Hats","%",0.,150.);
    Perc: Parameter::continuous("Percussion","%",0.,150.);
    Sub: Parameter::continuous("Sub","%",0.,150.);
    Tune: Parameter::continuous("Drum tune","st",-12.,12.);
    Length: Parameter::continuous("Decay","%",0.,100.);
    Velocity: Parameter::continuous("Velocity","%",0.,100.);
    Human: Parameter::continuous("Humanize","%",0.,100.);
    Tone: Parameter::continuous("Tone","%",-100.,100.);
    Drive: Parameter::continuous("Drive","%",0.,100.);
    Width: Parameter::continuous("Stereo width","%",0.,150.);
    Room: Parameter::continuous("Room","%",0.,80.);
    Bend: Parameter::continuous("Pitch Bend","%",-100.,100.);
    Wheel: Parameter::continuous("Echo","%",0.,100.);
    Expression: Parameter::continuous("Expression","%",0.,100.);
    Hit: Parameter::discrete("Audition", &["Off", "Kick","Rim","Snare","Clap","Ghost","Low tom","Closed hat","Mid tom","Snap","High tom","Open hat","Shaker","Roll","Crash","Accent","Ride"]);
}

pub const EDITABLE_END: usize = P::Bend as usize;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Patch(pub [f32; PARAMS.len()]);

impl Patch {
    pub fn from_program(index: usize) -> Self {
        let index = index.min(PRESETS.len() - 1);
        let mut values = [0.; PARAMS.len()];
        values[0] = PARAMS[0].normalized(index as f32);
        values[P::Bend as usize] = BEND_CENTER;
        values[P::Expression as usize] = 1.;
        for (id, plain) in (1..EDITABLE_END).zip(PRESETS[index].values) {
            values[id] = PARAMS[id].normalized(plain);
        }
        Self(values)
    }

    pub fn unit(self, id: P) -> f32 {
        self.0[id as usize]
    }

    pub fn plain(self, id: P) -> f32 {
        PARAMS[id as usize].plain(self.unit(id))
    }

    pub fn apply(&mut self, id: usize, value: f32) -> bool {
        let Some(parameter) = PARAMS.get(id).filter(|_| value.is_finite()) else {
            return false;
        };
        let value = value.clamp(0., 1.);
        if id == P::Program as usize {
            let mut program = Self::from_program(parameter.plain(value) as usize);
            program.0[EDITABLE_END..].copy_from_slice(&self.0[EDITABLE_END..]);
            *self = program;
        } else {
            self.0[id] = value;
        }
        true
    }
}

pub struct Preset {
    pub name: &'static str,
    pub category: &'static str,
    pub sounds: [usize; 6],
    pub values: [f32; EDITABLE_END - 1],
}

const fn kit(
    category: &'static str,
    name: &'static str,
    sounds: [usize; 6],
    controls: [f32; 6],
) -> Preset {
    let [tune, length, tone, drive, room, human] = controls;
    Preset {
        name,
        category,
        sounds,
        values: [
            -5., 100., 100., 95., 90., 98., tune, length, 75., human, tone, drive, 105., room,
        ],
    }
}

// Each recorded program owns 15 sources. MIDI 48 performs a four-hit roll.
const fn recorded(index: usize, category: &'static str, name: &'static str) -> Preset {
    let first = 65 + 15 * index;
    Preset {
        name,
        category,
        sounds: [
            first,
            first + 2,
            first + 3,
            first + 6,
            first + 10,
            first + 13,
        ],
        values: [
            -4., 100., 100., 94., 96., 90., 0., 100., 75., 0., 0., 0., 100., 0.,
        ],
    }
}

// Bank 255 maps program to root and MIDI pad to layer. All kits use the
// same neutral controls, with the sound supplied entirely by their own files.
const fn electronic(category: &'static str, name: &'static str, output: f32) -> Preset {
    Preset {
        name,
        category,
        sounds: [255; 6],
        values: [
            output, 100., 100., 90., 88., 92., 0., 100., 75., 0., 0., 0., 100., 0.,
        ],
    }
}

// Legacy source slots: kick, snare, clap, closed, open, accent.
// Controls: drum pitch, decay, tone, saturation, ambience, variation.
#[rustfmt::skip]
pub const PRESETS:&[Preset]=&[
    electronic("Dubstep", "Rift Cannon", -3.5),
    electronic("Dubstep", "Sub Reactor", -3.3),
    electronic("Dubstep", "Vortex", -7.5),
    electronic("Dubstep", "Bass Quarry", -7.5),
    electronic("Breakcore", "Bit Shredder", -7.6),
    electronic("Breakcore", "Hard Reset", -9.4),
    electronic("Breakcore", "Flash Cut", -4.7),
    electronic("Breakcore", "Zero Buffer", -2.0),
    electronic("Artcore", "Glass Orbit", -5.9),
    electronic("Artcore", "Prism Snow", -5.9),
    electronic("Artcore", "Aurora Run", -5.1),
    electronic("Artcore", "Night Aria", -6.9),
    electronic("R&B", "Velvet Steps", -2.0),
    electronic("R&B", "Silk Room", -5.9),
    electronic("R&B", "Slow Jam", -7.3),
    electronic("R&B", "Blue Satin", -2.3),
    electronic("Lo-Fi", "Dusty Reel", -2.7),
    electronic("Lo-Fi", "Tape Deck", -8.4),
    electronic("Lo-Fi", "Bedroom Wax", -4.3),
    electronic("Lo-Fi", "Side B", -8.3),
    electronic("Drum & Bass", "Neuro Chase", -5.8),
    electronic("Drum & Bass", "Liquid Signal", -4.6),
    electronic("Trap", "Low Rider", -6.6),
    electronic("Trap", "Skyline", -8.3),
    electronic("UK Drill", "Shadow Lane", -2.0),
    electronic("Phonk", "Memphis Run", -9.7),
    electronic("House", "South Beach", -9.1),
    electronic("House", "High Rise", -11.4),
    electronic("Techno", "Chrome Furnace", -4.0),
    electronic("Techno", "Motor Pulse", -5.9),
    electronic("Hardstyle", "Aftershock", -9.1),
    electronic("Hardstyle", "Overload", -8.0),
    electronic("Future Bass", "Supernova", -8.0),
    electronic("UK Garage", "Split Step", -5.1),
    electronic("Boom Bap", "Block Press", -2.0),
    electronic("Electro", "Arcade Drive", -8.6),
    recorded(0, "Live Heavy", "Rust Cathedral"),
    recorded(1, "Live R&B", "Seventies Soul"),
    recorded(2, "Live Dubstep", "Alloy Pressure"),
    recorded(3, "Live Breakcore", "Riot Wire"),
    recorded(4, "Live Artcore", "Silver Stage"),
    recorded(5, "Live Lo-Fi", "Brush Cafe"),
    recorded(6, "Live House", "Open Floor"),
    recorded(7, "Live Garage", "Loose Parts"),
    recorded(8, "Live Drum & Bass", "Dry Session"),
    recorded(9, "Live Industrial", "Marching Steel"),
    recorded(10, "Live Body", "Bare Hands"),
    recorded(11, "Live Percussion", "Flamenco Club"),
    kit("Legacy 1.0", "Neon Circuit", [1, 13, 23, 32, 35, 60], [0., 76., 12., 24., 8., 12.]),
    kit("Legacy 1.0", "Night Transit", [2, 11, 22, 27, 36, 58], [-1., 68., -8., 12., 6., 9.]),
    kit("Legacy 1.0", "Vapor Arc", [5, 19, 24, 29, 38, 57], [2., 79., -9., 15., 19., 22.]),
    kit("Legacy 1.0", "Motor City", [6, 12, 21, 30, 37, 59], [0., 57., 6., 32., 4., 11.]),
    kit("Legacy 1.0", "Static Bloom", [10, 20, 25, 33, 39, 63], [1., 70., 15., 35., 9., 21.]),
    kit("Legacy 1.0", "Velvet Hour", [5, 17, 26, 31, 38, 61], [-2., 78., -27., 8., 11., 40.]),
    kit("Legacy 1.0", "Honeycomb", [9, 11, 25, 27, 37, 57], [-1., 65., -18., 13., 7., 53.]),
    kit("Legacy 1.0", "After Midnight", [2, 16, 23, 28, 35, 61], [-3., 71., -33., 17., 12., 45.]),
    kit("Legacy 1.0", "Satin Glass", [8, 15, 26, 34, 38, 64], [0., 75., -12., 8., 14., 32.]),
    kit("Legacy 1.0", "Soft Focus", [5, 12, 22, 30, 37, 45], [-1., 54., -20., 6., 9., 48.]),
    kit("Legacy 1.0", "Fault Line", [10, 18, 23, 33, 39, 62], [-2., 72., 9., 64., 12., 12.]),
    kit("Legacy 1.0", "Jawbreaker", [4, 13, 21, 32, 35, 58], [-1., 62., 16., 73., 7., 8.]),
    kit("Legacy 1.0", "Half Step", [2, 18, 24, 29, 36, 60], [-3., 81., -4., 41., 19., 17.]),
    kit("Legacy 1.0", "Iron Lung", [1, 12, 25, 30, 37, 62], [1., 58., 11., 53., 6., 19.]),
    kit("Legacy 1.0", "Blackout", [4, 19, 23, 34, 39, 59], [-4., 83., 3., 56., 15., 9.]),
    kit("Legacy 1.0", "Fracture", [3, 13, 22, 32, 37, 63], [3., 45., 15., 46., 4., 47.]),
    kit("Legacy 1.0", "Buffer Crash", [6, 20, 26, 33, 39, 62], [4., 38., 22., 55., 3., 38.]),
    kit("Legacy 1.0", "Splinter", [1, 17, 21, 27, 35, 60], [2., 44., 9., 39., 6., 56.]),
    kit("Legacy 1.0", "Zero Divide", [10, 11, 22, 30, 37, 59], [5., 35., 21., 48., 2., 25.]),
    kit("Legacy 1.0", "Cut Glass", [7, 14, 23, 28, 39, 64], [3., 50., 8., 33., 8., 61.]),
    kit("Legacy 1.0", "Petal Cascade", [1, 20, 23, 32, 39, 57], [2., 68., 12., 14., 17., 33.]),
    kit("Legacy 1.0", "Snow Lantern", [3, 19, 26, 30, 36, 64], [1., 62., 9., 12., 21., 39.]),
    kit("Legacy 1.0", "Celestial Run", [6, 13, 24, 27, 35, 61], [3., 54., 17., 21., 14., 28.]),
    kit("Legacy 1.0", "Blue Sonata", [5, 14, 23, 29, 39, 57], [0., 64., 8., 16., 23., 54.]),
    kit("Legacy 1.0", "Comet Tail", [10, 20, 21, 28, 37, 64], [2., 57., 13., 24., 15., 36.]),
    kit("Legacy 1.0", "Dust Jacket", [7, 16, 25, 31, 38, 61], [-4., 64., -62., 31., 8., 68.]),
    kit("Legacy 1.0", "Rainy Window", [9, 17, 26, 30, 38, 55], [-3., 59., -51., 24., 13., 77.]),
    kit("Legacy 1.0", "Old Tape", [5, 16, 21, 28, 35, 45], [-5., 68., -72., 39., 7., 59.]),
    kit("Legacy 1.0", "Late Checkout", [7, 12, 22, 29, 37, 61], [-2., 55., -45., 22., 10., 71.]),
    kit("Legacy 1.0", "Paper Moon", [9, 14, 25, 31, 36, 57], [-6., 73., -58., 28., 16., 80.]),
    kit("Legacy 1.0", "Poolside", [1, 11, 21, 28, 35, 47], [0., 69., 4., 18., 7., 33.]),
    kit("Legacy 1.0", "Warehouse", [10, 13, 23, 32, 36, 59], [-1., 71., 7., 35., 11., 17.]),
    kit("Legacy 1.0", "Deep Current", [2, 17, 25, 31, 38, 46], [-2., 75., -14., 19., 9., 30.]),
    kit("Legacy 1.0", "Jack Track", [6, 20, 22, 27, 39, 44], [2., 63., 13., 22., 5., 21.]),
    kit("Legacy 1.0", "Sun Terrace", [5, 14, 26, 29, 37, 45], [1., 62., 8., 13., 10., 55.]),
    kit("Legacy 1.0", "Heatwave", [8, 15, 21, 34, 37, 60], [0., 79., 10., 25., 6., 18.]),
    kit("Legacy 1.0", "Purple Mist", [2, 19, 26, 30, 38, 61], [-2., 82., -16., 19., 17., 21.]),
    kit("Legacy 1.0", "Ice Chain", [3, 15, 23, 34, 39, 63], [2., 60., 17., 26., 7., 16.]),
    kit("Legacy 1.0", "Southbound", [8, 17, 22, 27, 35, 47], [-1., 73., 4., 33., 6., 29.]),
    kit("Legacy 1.0", "Night Market", [1, 11, 26, 34, 37, 58], [1., 64., 11., 31., 5., 23.]),
    kit("Legacy 1.0", "Slipstream", [3, 20, 22, 28, 37, 59], [2., 52., 10., 23., 6., 39.]),
    kit("Legacy 1.0", "Liquid Light", [5, 14, 23, 32, 35, 57], [1., 59., 8., 17., 13., 44.]),
    kit("Legacy 1.0", "Neuro Grid", [10, 13, 21, 33, 39, 62], [1., 48., 16., 52., 5., 22.]),
    kit("Legacy 1.0", "Tunnel Vision", [6, 11, 25, 30, 37, 58], [3., 41., 18., 36., 4., 27.]),
    kit("Legacy 1.0", "Jungle Gym", [7, 17, 26, 29, 36, 46], [2., 56., 8., 28., 10., 72.]),
    kit("Legacy 1.0", "Foundry", [4, 12, 25, 33, 36, 59], [-2., 70., 4., 59., 14., 7.]),
    kit("Legacy 1.0", "Concrete", [10, 17, 21, 30, 38, 47], [-3., 74., -8., 44., 9., 12.]),
    kit("Legacy 1.0", "Acid Bath", [6, 20, 22, 32, 39, 60], [1., 56., 24., 49., 6., 19.]),
    kit("Legacy 1.0", "Cold Press", [2, 13, 23, 27, 35, 62], [0., 69., 5., 36., 8., 9.]),
    kit("Legacy 1.0", "Monolith", [4, 18, 24, 29, 38, 58], [-5., 77., -18., 51., 16., 15.]),
    kit("Legacy 1.0", "Sky Garden", [1, 18, 24, 32, 36, 57], [1., 71., 18., 29., 18., 23.]),
    kit("Legacy 1.0", "Overdrive", [10, 19, 23, 34, 39, 60], [0., 68., 7., 43., 16., 17.]),
    kit("Legacy 1.0", "Candy Floss", [5, 20, 26, 27, 37, 63], [3., 61., 16., 23., 14., 34.]),
    kit("Legacy 1.0", "Aurora", [8, 14, 23, 28, 35, 64], [-1., 78., 7., 21., 22., 26.]),
    kit("Legacy 1.0", "Pixel Heart", [3, 13, 21, 30, 39, 61], [2., 57., 19., 22., 12., 30.]),
    kit("Legacy 1.0", "Side Street", [3, 17, 26, 27, 37, 44], [1., 56., 7., 20., 7., 58.]),
    kit("Legacy 1.0", "Two Step", [5, 11, 22, 29, 35, 45], [0., 64., 4., 14., 9., 62.]),
    kit("Legacy 1.0", "Pirate Radio", [7, 20, 21, 28, 39, 47], [-1., 58., -8., 33., 8., 56.]),
    kit("Legacy 1.0", "Broken Clock", [6, 16, 25, 30, 38, 55], [2., 51., -16., 24., 12., 74.]),
    kit("Legacy 1.0", "Last Train", [2, 12, 23, 31, 36, 46], [-2., 72., -11., 26., 13., 44.]),
];
