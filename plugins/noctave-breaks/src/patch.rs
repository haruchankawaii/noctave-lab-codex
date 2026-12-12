use crate::parameter::Parameter;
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
Clock: Parameter::discrete("Clock",&["Host","Sliced","Original"]);
Speed: Parameter::discrete("Speed",&["Half","Normal","Double"]);
Order: Parameter::discrete("Order",&["Straight","Flip","Chop","Ratchet","Backspin","Fracture"]);
Bar: Parameter::discrete("Start bar",&["1","2","3","4"]);
Gate: Parameter::continuous("Gate","%",10.,100.);
Tune: Parameter::continuous("Tune","st",-12.,12.);
Swing: Parameter::continuous("Swing","%",0.,70.);
Repeat: Parameter::discrete("Repeat",&["Off","x2","x3","x4","x8"]);
    Tone: Parameter::continuous("Tone","%",-100.,100.);
    Drive: Parameter::continuous("Drive","%",0.,100.);
    Width: Parameter::continuous("Stereo width","%",0.,150.);
    Room: Parameter::continuous("Room","%",0.,80.);
    Bend: Parameter::continuous("Pitch Bend","%",-100.,100.);
    Wheel: Parameter::continuous("Echo","%",0.,100.);
    Expression: Parameter::continuous("Expression","%",0.,100.);
Hit: Parameter::discrete("Audition",&["Off","Slice 1","Slice 2","Slice 3","Slice 4","Slice 5","Slice 6","Slice 7","Slice 8","Slice 9","Slice 10","Slice 11","Slice 12","Slice 13","Slice 14","Slice 15","Slice 16","Loop"]);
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
    pub bpm: f64,
    pub bars: usize,
    pub pads: [usize; 16],
    pub values: [f32; EDITABLE_END - 1],
}
const fn scene(
    name: &'static str,
    category: &'static str,
    bpm: f64,
    bars: usize,
    pads: [usize; 16],
) -> Preset {
    Preset {
        name,
        category,
        bpm,
        bars,
        pads,
        values: [-4., 0., 1., 0., 0., 100., 0., 0., 0., 0., 0., 100., 0.],
    }
}
include!("loops.rs");
