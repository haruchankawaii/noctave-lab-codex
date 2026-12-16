//! Original factory voicings, saved as ordinary editable effect settings.
use super::{CabType, EffectKind, EffectPreset, EffectSettings, EqFilter, PitchQuality};

fn preset(
    name: &'static str,
    genre: &'static str,
    description: &'static str,
    settings: EffectSettings,
) -> EffectPreset {
    EffectPreset {
        name,
        genre,
        description,
        settings,
    }
}

pub(super) fn factory(kind: EffectKind) -> Vec<EffectPreset> {
    use EffectSettings as S;
    match kind {
        EffectKind::Forge => noctave_forge::factory().iter().step_by(20).map(|p| {
            preset(p.name, p.genre, "Open Forge to browse all guitar rigs", S::Forge { patch: Box::new(p.patch), files: Box::default() })
        }).collect(),
        EffectKind::Vst3 => Vec::new(),
        EffectKind::StereoWidth => vec![
            preset(
                "Mono",
                "Utility",
                "Preserve the mid channel and remove the side channel.",
                S::StereoWidth { width: 0.0 },
            ),
            preset(
                "Controlled",
                "Mastering",
                "Reduce side level without changing the mono sum.",
                S::StereoWidth { width: 0.8 },
            ),
            preset(
                "Original",
                "Utility",
                "Keep the original stereo image.",
                S::StereoWidth { width: 1.0 },
            ),
        ],
        EffectKind::GuitarAmpCab => vec![
            preset(
                "Warm Studio Combo",
                "Post rock",
                "Class-AB 1x12 open studio combo with smooth midrange bloom and gentle top roll-off.",
                S::GuitarAmpCab {
                    cabinet: CabType::Combo1x12,
                    gain_db: 11.0,
                    bass_db: 0.5,
                    mid_db: 1.5,
                    treble_db: 1.0,
                    presence_db: 1.5,
                    cab_darken: 0.35,
                    output_db: -2.0,
                    mix: 1.0,
                },
            ),
            preset(
                "High-Gain Stack",
                "Modern metal",
                "Saturated multi-stage preamp into a tight 4x12 closed-back cabinet.",
                S::GuitarAmpCab {
                    cabinet: CabType::Stack4x12,
                    gain_db: 28.0,
                    bass_db: 1.5,
                    mid_db: -2.0,
                    treble_db: 3.0,
                    presence_db: 3.5,
                    cab_darken: 0.28,
                    output_db: -7.5,
                    mix: 1.0,
                },
            ),
            preset(
                "Tight Precision Cab",
                "Djent",
                "Controlled low end and percussive upper-mid bark through a damped 4x12 enclosure.",
                S::GuitarAmpCab {
                    cabinet: CabType::Stack4x12,
                    gain_db: 24.0,
                    bass_db: -2.5,
                    mid_db: 2.5,
                    treble_db: 3.5,
                    presence_db: 4.5,
                    cab_darken: 0.22,
                    output_db: -6.5,
                    mix: 1.0,
                },
            ),
            preset(
                "Wide Wash Clean",
                "Shoegaze",
                "Lush vintage 1x15 headroom voicing designed to take dense reverb and fuzz ahead of the cab.",
                S::GuitarAmpCab {
                    cabinet: CabType::Vintage1x15,
                    gain_db: 7.5,
                    bass_db: 2.0,
                    mid_db: -1.0,
                    treble_db: 1.5,
                    presence_db: 0.5,
                    cab_darken: 0.52,
                    output_db: -1.0,
                    mix: 1.0,
                },
            ),
            preset(
                "British Open Crunch",
                "Rock / Indie",
                "Punchy 2x12 open-back breakup with articulate chord separation.",
                S::GuitarAmpCab {
                    cabinet: CabType::Open2x12,
                    gain_db: 18.0,
                    bass_db: 0.0,
                    mid_db: 2.0,
                    treble_db: 2.0,
                    presence_db: 2.5,
                    cab_darken: 0.30,
                    output_db: -4.5,
                    mix: 1.0,
                },
            ),
        ],
        EffectKind::PitchShift => vec![
            preset(
                "Clear Octave",
                "Guitar / full octave",
                "One octave down, fully wet. Preserve the tone envelope and protect pick attacks; place after denoise and before drive.",
                S::PitchShift {
                    quality: PitchQuality::Live,
                    semitones: -12.0,
                    cents: 0.0,
                    tone_preserve: 0.7,
                    transient_protect: 0.85,
                    output_db: 0.0,
                    mix: 1.0,
                },
            ),
            preset(
                "Drop Tune",
                "Modern metal / Djent",
                "Two semitones down with protected picking and a restrained tone correction, before the high-gain rack.",
                S::PitchShift {
                    quality: PitchQuality::Live,
                    semitones: -2.0,
                    cents: 0.0,
                    tone_preserve: 0.45,
                    transient_protect: 0.95,
                    output_db: 0.0,
                    mix: 1.0,
                },
            ),
            preset(
                "Baritone",
                "Alternative / low tuning",
                "Five semitones down while retaining more of the source tone envelope. Play clean into this effect, then add drive.",
                S::PitchShift {
                    quality: PitchQuality::Live,
                    semitones: -5.0,
                    cents: 0.0,
                    tone_preserve: 0.6,
                    transient_protect: 0.85,
                    output_db: 0.0,
                    mix: 1.0,
                },
            ),
            preset(
                "Sub Octave",
                "Experimental / bass layer",
                "Two octaves down for a deep separate layer. Very low fundamentals and dense chords can lose definition; compare with Clear Octave.",
                S::PitchShift {
                    quality: PitchQuality::Live,
                    semitones: -24.0,
                    cents: 0.0,
                    tone_preserve: 0.8,
                    transient_protect: 0.8,
                    output_db: -3.0,
                    mix: 1.0,
                },
            ),
            preset(
                "Shoegaze Fifth",
                "Shoegaze",
                "Seven semitones down for a lower harmony layer, fully wet so the original notes do not leak into this layer.",
                S::PitchShift {
                    quality: PitchQuality::Live,
                    semitones: -7.0,
                    cents: 0.0,
                    tone_preserve: 0.65,
                    transient_protect: 0.65,
                    output_db: -2.0,
                    mix: 1.0,
                },
            ),
            preset(
                "Octave Layer",
                "Post rock",
                "An explicit half dry, half lower-octave blend for layered chords. Clear Octave uses fully wet pitch instead.",
                S::PitchShift {
                    quality: PitchQuality::Live,
                    semitones: -12.0,
                    cents: 0.0,
                    tone_preserve: 0.7,
                    transient_protect: 0.75,
                    output_db: -3.0,
                    mix: 0.5,
                },
            ),
        ],
        EffectKind::GuitarDenoise => vec![
            preset(
                "Clean Shoegaze",
                "Shoegaze",
                "Conservative hiss reduction and narrow 50 Hz hum control before drive. Keep long layers and pick detail; choose 60 Hz manually if needed.",
                S::GuitarDenoise {
                    noise_floor_db: -70.0,
                    reduction_db: 14.0,
                    sensitivity: 1.0,
                    transient_protect: 0.9,
                    release_ms: 180.0,
                    hum_hz: 50.0,
                    mix: 1.0,
                },
            ),
            preset(
                "Tight High Gain",
                "Modern metal",
                "Stronger spectral reduction before high gain, with pick protection and narrow 50 Hz hum control. Adjust Noise floor to the input.",
                S::GuitarDenoise {
                    noise_floor_db: -65.0,
                    reduction_db: 20.0,
                    sensitivity: 1.25,
                    transient_protect: 0.85,
                    release_ms: 90.0,
                    hum_hz: 50.0,
                    mix: 1.0,
                },
            ),
            preset(
                "Djent Detail",
                "Djent",
                "Fast recovery and strong pick protection for articulate high gain. Use before distortion and review quiet notes.",
                S::GuitarDenoise {
                    noise_floor_db: -67.0,
                    reduction_db: 18.0,
                    sensitivity: 1.2,
                    transient_protect: 0.95,
                    release_ms: 70.0,
                    hum_hz: 50.0,
                    mix: 1.0,
                },
            ),
            preset(
                "Post Rock Sustain",
                "Post rock",
                "Gentle spectral cleaning with a long release; hum is off to preserve delicate layered tones.",
                S::GuitarDenoise {
                    noise_floor_db: -76.0,
                    reduction_db: 12.0,
                    sensitivity: 0.9,
                    transient_protect: 0.85,
                    release_ms: 260.0,
                    hum_hz: 0.0,
                    mix: 1.0,
                },
            ),
            preset(
                "Gentle Clean",
                "Clean / alternative",
                "Light hiss reduction for clean playing. Start here for quiet harmonics and sustain; raise the floor only when needed.",
                S::GuitarDenoise {
                    noise_floor_db: -80.0,
                    reduction_db: 10.0,
                    sensitivity: 0.8,
                    transient_protect: 0.9,
                    release_ms: 220.0,
                    hum_hz: 0.0,
                    mix: 1.0,
                },
            ),
            preset(
                "Strong Hiss",
                "Noisy high gain",
                "Stronger broadband cleaning before gain. A high Noise floor can remove quiet guitar detail; compare at equal level.",
                S::GuitarDenoise {
                    noise_floor_db: -60.0,
                    reduction_db: 24.0,
                    sensitivity: 1.5,
                    transient_protect: 0.7,
                    release_ms: 140.0,
                    hum_hz: 0.0,
                    mix: 1.0,
                },
            ),
        ],
        EffectKind::GuitarFocus => vec![
            preset(
                "Pick Detail",
                "Clean / alternative",
                "Clear the low mids and lift pick definition while leaving the clean guitar dynamics intact.",
                S::GuitarFocus {
                    low_cut_hz: 62.0,
                    body_hz: 295.0,
                    body_db: -2.5,
                    definition: 0.78,
                    input_trim_db: -2.0,
                    mix: 0.85,
                },
            ),
            preset(
                "Shoegaze Separation",
                "Shoegaze",
                "Keep the wall texture while controlling low-mid buildup before drive. Follow with Glass Wall distortion.",
                S::GuitarFocus {
                    low_cut_hz: 75.0,
                    body_hz: 340.0,
                    body_db: -4.0,
                    definition: 0.45,
                    input_trim_db: -6.0,
                    mix: 1.0,
                },
            ),
            preset(
                "Tight Foundation",
                "Modern metal",
                "Control bass and low mids before clipping; leave room for pick attack.",
                S::GuitarFocus {
                    low_cut_hz: 95.0,
                    body_hz: 280.0,
                    body_db: -4.5,
                    definition: 0.65,
                    input_trim_db: -5.0,
                    mix: 1.0,
                },
            ),
            preset(
                "Pick Separation",
                "Djent",
                "Lean pre-drive body with forward upper mids. Adjust trim to the actual pickup level.",
                S::GuitarFocus {
                    low_cut_hz: 110.0,
                    body_hz: 260.0,
                    body_db: -5.0,
                    definition: 0.75,
                    input_trim_db: -5.0,
                    mix: 1.0,
                },
            ),
            preset(
                "Open Layers",
                "Post rock",
                "Gentle body cleanup and definition for layered guitars.",
                S::GuitarFocus {
                    low_cut_hz: 65.0,
                    body_hz: 380.0,
                    body_db: -2.5,
                    definition: 0.35,
                    input_trim_db: -3.0,
                    mix: 1.0,
                },
            ),
            preset(
                "Clean Chime",
                "Clean / alternative",
                "Shape existing detail with modest upper mids; no distortion or pickup-price emulation.",
                S::GuitarFocus {
                    low_cut_hz: 55.0,
                    body_hz: 350.0,
                    body_db: -1.5,
                    definition: 0.30,
                    input_trim_db: 0.0,
                    mix: 1.0,
                },
            ),
            preset(
                "Warm Definition",
                "J-rock / alternative",
                "Retain body while reducing low-mid congestion before crunch.",
                S::GuitarFocus {
                    low_cut_hz: 70.0,
                    body_hz: 300.0,
                    body_db: -3.0,
                    definition: 0.55,
                    input_trim_db: -4.0,
                    mix: 1.0,
                },
            ),
        ],
        EffectKind::Distortion => vec![
            preset(
                "Parallel Crunch",
                "Indie / alternative",
                "Blend mid-gain grit with the clean attack for chords and arpeggios.",
                S::Distortion {
                    drive_db: 16.0,
                    tightness: 0.38,
                    tone_hz: 5250.0,
                    presence: 0.28,
                    gate_db: -80.0,
                    output_db: -6.0,
                    mix: 0.55,
                },
            ),
            preset(
                "Tight Attack",
                "Modern metal",
                "Trim low frequencies before clipping and retain some clean attack. Start here for defined rhythm parts.",
                S::Distortion {
                    drive_db: 27.0,
                    tightness: 0.88,
                    tone_hz: 6400.0,
                    presence: 0.58,
                    gate_db: -65.0,
                    output_db: -8.0,
                    mix: 0.88,
                },
            ),
            preset(
                "Glass Wall",
                "Shoegaze",
                "Clearer wall texture with less drive and a more open tone. Pair with Guitar Focus Shoegaze Separation before this effect.",
                S::Distortion {
                    drive_db: 24.0,
                    tightness: 0.35,
                    tone_hz: 7800.0,
                    presence: 0.42,
                    gate_db: -80.0,
                    output_db: -7.0,
                    mix: 0.90,
                },
            ),
            preset(
                "Iron Precision",
                "Modern metal",
                "Tight low end, dense gain and controlled pick attack. Start here for rhythm guitars.",
                S::Distortion {
                    drive_db: 34.0,
                    tightness: 0.82,
                    tone_hz: 6200.0,
                    presence: 0.42,
                    gate_db: -52.0,
                    output_db: -9.0,
                    mix: 1.0,
                },
            ),
            preset(
                "Polyrhythm",
                "Djent",
                "Maximum bass tightening and a firm gate for percussive low-tuned riffs.",
                S::Distortion {
                    drive_db: 31.0,
                    tightness: 0.98,
                    tone_hz: 7200.0,
                    presence: 0.65,
                    gate_db: -46.0,
                    output_db: -9.0,
                    mix: 1.0,
                },
            ),
            preset(
                "Wall of Light",
                "Shoegaze",
                "Broad, dark saturation without gating sustained textures. Try reverb before this pedal.",
                S::Distortion {
                    drive_db: 36.0,
                    tightness: 0.18,
                    tone_hz: 3900.0,
                    presence: 0.20,
                    gate_db: -80.0,
                    output_db: -10.0,
                    mix: 0.92,
                },
            ),
            preset(
                "Crescendo",
                "Post rock",
                "Open, blended drive with enough top end for layered climaxes.",
                S::Distortion {
                    drive_db: 20.0,
                    tightness: 0.40,
                    tone_hz: 7500.0,
                    presence: 0.25,
                    gate_db: -80.0,
                    output_db: -5.0,
                    mix: 0.72,
                },
            ),
            preset(
                "Obsidian",
                "Doom / sludge",
                "Loose bass, heavy clipping and a dark voice for slow, sustained riffs.",
                S::Distortion {
                    drive_db: 40.0,
                    tightness: 0.08,
                    tone_hz: 2800.0,
                    presence: 0.10,
                    gate_db: -80.0,
                    output_db: -10.0,
                    mix: 1.0,
                },
            ),
            preset(
                "Neon Rhythm",
                "J-rock / alternative",
                "Focused crunch with forward attack for fast chords and melodic rhythm parts.",
                S::Distortion {
                    drive_db: 25.0,
                    tightness: 0.52,
                    tone_hz: 6800.0,
                    presence: 0.45,
                    gate_db: -64.0,
                    output_db: -7.0,
                    mix: 0.95,
                },
            ),
        ],
        EffectKind::Overdrive => vec![
            preset(
                "Tight Boost",
                "Modern metal",
                "Low-gain, bright mid push. Place before Distortion to focus low-tuned guitars.",
                S::Overdrive {
                    drive_db: 9.0,
                    tone_hz: 10000.0,
                    bite: 0.92,
                    output_db: -1.0,
                    mix: 1.0,
                },
            ),
            preset(
                "Pick Architect",
                "Djent",
                "Lean drive and maximum bite for articulate accents before a high-gain stage.",
                S::Overdrive {
                    drive_db: 6.0,
                    tone_hz: 11000.0,
                    bite: 1.0,
                    output_db: 2.0,
                    mix: 1.0,
                },
            ),
            preset(
                "Velvet Bloom",
                "Shoegaze",
                "Soft, darker clipping that blooms into chorus and long reverbs.",
                S::Overdrive {
                    drive_db: 24.0,
                    tone_hz: 3600.0,
                    bite: 0.25,
                    output_db: -6.0,
                    mix: 0.90,
                },
            ),
            preset(
                "Horizon",
                "Post rock",
                "Gentle breakup blended with dry attack for delay-led arpeggios.",
                S::Overdrive {
                    drive_db: 10.0,
                    tone_hz: 8800.0,
                    bite: 0.38,
                    output_db: -3.0,
                    mix: 0.85,
                },
            ),
            preset(
                "Amber Touch",
                "Blues / soul",
                "Warm asymmetric breakup and rounded highs for expressive lead phrases.",
                S::Overdrive {
                    drive_db: 14.0,
                    tone_hz: 5600.0,
                    bite: 0.50,
                    output_db: -4.0,
                    mix: 1.0,
                },
            ),
            preset(
                "City Lights",
                "J-rock / indie",
                "Bright, medium drive with clear chord attack and singing mids.",
                S::Overdrive {
                    drive_db: 18.0,
                    tone_hz: 7800.0,
                    bite: 0.65,
                    output_db: -5.0,
                    mix: 1.0,
                },
            ),
        ],
        EffectKind::Fuzz => vec![
            preset(
                "Black Alloy",
                "Modern metal",
                "Firm fuzz with restrained sag and a focused top end for alternate heavy layers.",
                S::Fuzz {
                    drive_db: 29.0,
                    tone_hz: 5200.0,
                    bias: -0.10,
                    sag: 0.15,
                    output_db: -9.0,
                    mix: 1.0,
                },
            ),
            preset(
                "Fractal Teeth",
                "Djent",
                "Almost symmetrical, low-sag fuzz for sharp, broken-up rhythmic accents.",
                S::Fuzz {
                    drive_db: 22.0,
                    tone_hz: 6500.0,
                    bias: 0.0,
                    sag: 0.03,
                    output_db: -8.0,
                    mix: 0.90,
                },
            ),
            preset(
                "Velvet Avalanche",
                "Shoegaze",
                "Dense, biased fuzz with soft envelope sag. Feed it into long reverb for a wall of sound.",
                S::Fuzz {
                    drive_db: 38.0,
                    tone_hz: 4000.0,
                    bias: 0.20,
                    sag: 0.65,
                    output_db: -10.0,
                    mix: 1.0,
                },
            ),
            preset(
                "Slow Sunrise",
                "Post rock",
                "Moderate fuzz and preserved dry attack for a gradual crescendo.",
                S::Fuzz {
                    drive_db: 20.0,
                    tone_hz: 5800.0,
                    bias: 0.08,
                    sag: 0.28,
                    output_db: -7.0,
                    mix: 0.85,
                },
            ),
            preset(
                "Wool Mountain",
                "Doom / stoner",
                "Deeply saturated, dark fuzz with pronounced sag and a loose feel.",
                S::Fuzz {
                    drive_db: 42.0,
                    tone_hz: 2400.0,
                    bias: 0.25,
                    sag: 0.80,
                    output_db: -11.0,
                    mix: 1.0,
                },
            ),
            preset(
                "Broken Speaker",
                "Garage / noise",
                "Off-centre bias and brighter harmonics for splattery, ragged textures.",
                S::Fuzz {
                    drive_db: 26.0,
                    tone_hz: 7600.0,
                    bias: -0.38,
                    sag: 0.48,
                    output_db: -9.0,
                    mix: 1.0,
                },
            ),
        ],
        EffectKind::SuperThin => vec![
            preset(
                "Steel Filament",
                "Modern metal",
                "Remove bass weight from a doubled texture while preserving the main heavy rhythm track.",
                S::SuperThin {
                    low_cut_hz: 700.0,
                    high_cut_hz: 8500.0,
                    focus_hz: 2200.0,
                    resonance: 0.90,
                    edge: 0.30,
                    output_db: 0.0,
                    mix: 1.0,
                },
            ),
            preset(
                "Needle Pick",
                "Djent",
                "Narrow, bright pick transients for a separate rhythmic accent layer.",
                S::SuperThin {
                    low_cut_hz: 1350.0,
                    high_cut_hz: 10000.0,
                    focus_hz: 3200.0,
                    resonance: 1.60,
                    edge: 0.38,
                    output_db: -2.0,
                    mix: 1.0,
                },
            ),
            preset(
                "Glass Thread",
                "Shoegaze",
                "Airy upper-mid shimmer with almost no body. Follow with chorus and reverb.",
                S::SuperThin {
                    low_cut_hz: 2200.0,
                    high_cut_hz: 10000.0,
                    focus_hz: 4800.0,
                    resonance: 2.0,
                    edge: 0.20,
                    output_db: -3.0,
                    mix: 1.0,
                },
            ),
            preset(
                "Distant Wire",
                "Post rock",
                "A delicate band-limited guitar for distant delay trails and sparse arpeggios.",
                S::SuperThin {
                    low_cut_hz: 1500.0,
                    high_cut_hz: 6400.0,
                    focus_hz: 3000.0,
                    resonance: 1.20,
                    edge: 0.12,
                    output_db: -1.0,
                    mix: 1.0,
                },
            ),
            preset(
                "Pocket Radio",
                "Lo-fi / indie",
                "An extremely narrow, gritty voice for telephone-like guitar interludes.",
                S::SuperThin {
                    low_cut_hz: 2500.0,
                    high_cut_hz: 4500.0,
                    focus_hz: 3300.0,
                    resonance: 2.20,
                    edge: 0.55,
                    output_db: -4.0,
                    mix: 1.0,
                },
            ),
            preset(
                "Chrome Sliver",
                "Industrial / experimental",
                "Severe bass removal, resonant high mids and a sharp nonlinear edge.",
                S::SuperThin {
                    low_cut_hz: 3400.0,
                    high_cut_hz: 11500.0,
                    focus_hz: 6200.0,
                    resonance: 3.0,
                    edge: 0.75,
                    output_db: -6.0,
                    mix: 1.0,
                },
            ),
        ],
        EffectKind::Spectrum => vec![preset("Flat analyzer", "Mixing", "Measure without modifying audio. Auto Correct writes editable EQ bands.", S::new(kind))],
        EffectKind::DynamicEq => [
            ("Vocal de-ess",6800.,1.7,-32.,-6.,0.6,75.),
            ("Cymbal splash",9400.,1.2,-27.,-4.,1.5,120.),
            ("Harsh edge",3150.,2.4,-26.,-4.,4.,110.),
            ("Boxy room",420.,2.,-29.,-3.,12.,180.),
            ("Kick bloom",82.,1.5,-24.,-5.,22.,130.),
            ("Bass control",135.,1.2,-25.,-4.,30.,240.),
            ("Vocal presence",2300.,0.9,-34.,2.,9.,110.),
            ("Snare attack",4900.,1.4,-26.,3.,0.7,48.),
        ].into_iter().map(|(n,frequency_hz,q,threshold_db,range_db,attack_ms,release_ms)|
            preset(n,"Mixing","Level-dependent bell with stereo linked detection.",S::DynamicEq{frequency_hz,q,threshold_db,range_db,attack_ms,release_ms,listen:false})).collect(),
        EffectKind::BusCompressor => [
            ("Gentle glue",-18.,2.,25.,140.,85.,0.,1.,true),
            ("Drum parallel",-27.,8.,12.,85.,60.,6.,0.35,false),
            ("Vocal level",-22.,3.,8.,130.,115.,2.,0.85,true),
            ("Piano sustain",-24.,2.5,32.,260.,90.,2.,0.72,true),
            ("Bass peak",-14.,4.,3.,115.,0.,0.,1.,false),
            ("Sidechain pump",-26.,6.,1.5,210.,0.,0.,0.8,false),
            ("Soft master",-14.,1.5,40.,300.,110.,0.,1.,true),
        ].into_iter().map(|(n,threshold_db,ratio,attack_ms,release_ms,detector_hp,makeup_db,mix,rms)|
            preset(n,"Mixing","Stereo compression with a filtered detector and parallel blend.",S::BusCompressor{threshold_db,ratio,attack_ms,release_ms,detector_hp,makeup_db,mix,rms})).collect(),
        EffectKind::Eq => {
            let mut rhythm = S::new(kind);
            if let S::Eq { bands } = &mut rhythm {
                bands[0].enabled = true;
                bands[0].frequency_hz = 85.0;
                bands[2].gain_db = -3.0;
                bands[2].frequency_hz = 300.0;
                bands[4].gain_db = 2.0;
                bands[4].frequency_hz = 1800.0;
                bands[7].enabled = true;
                bands[7].frequency_hz = 9000.0;
            }
            let mut air = S::new(kind);
            if let S::Eq { bands } = &mut air {
                bands[0].enabled = true;
                bands[0].frequency_hz = 120.0;
                bands[2].gain_db = -2.0;
                bands[6].gain_db = 3.0;
                bands[6].frequency_hz = 8000.0;
                bands[6].filter = EqFilter::HighShelf;
            }
            vec![
                preset(
                    "Rhythm Clarity",
                    "Modern metal",
                    "Remove rumble and low-mid mud; retain focused guitar attack.",
                    rhythm,
                ),
                preset(
                    "Open Skyline",
                    "Post rock",
                    "A little upper air and less low-mid density for layered parts.",
                    air,
                ),
            ]
        }
        EffectKind::Reverb => vec![
            preset(
                "Bright Arpeggio Hall",
                "Shoegaze / post rock",
                "Bright stereo hall with a clear gap for the initial pick and a tail that leaves space for the next chord.",
                S::Reverb {
                    mix: 0.37,
                    size: 0.79,
                    damping: 0.19,
                    predelay_ms: 48.0,
                    decay_seconds: Some(3.4),
                },
            ),
            preset(
                "Long Bloom",
                "Shoegaze",
                "A long, damped wash that swells after the attack and links sustained chords.",
                S::Reverb {
                    mix: 0.67,
                    size: 0.96,
                    damping: 0.56,
                    predelay_ms: 62.0,
                    decay_seconds: Some(9.0),
                },
            ),
            preset(
                "Cloud Cathedral",
                "Shoegaze",
                "Large, dark space for sustained textures.",
                S::Reverb {
                    mix: 0.55,
                    size: 0.92,
                    damping: 0.62,
                    predelay_ms: 28.0,
                    decay_seconds: None,
                },
            ),
            preset(
                "Wide Horizon",
                "Post rock",
                "Spacious tails with predelay to retain the original pick attack.",
                S::Reverb {
                    mix: 0.38,
                    size: 0.78,
                    damping: 0.38,
                    predelay_ms: 45.0,
                    decay_seconds: None,
                },
            ),
        ],
        EffectKind::Delay => vec![
            preset(
                "Soft Repeats",
                "Shoegaze / post rock",
                "Warm repeats that darken on each pass so the original guitar stays in front.",
                S::Delay {
                    time_ms: 370.0,
                    feedback: 0.51,
                    mix: 0.32,
                    repeats_low_pass_hz: Some(3300.0),
                },
            ),
            preset(
                "Short Studio Echo",
                "Indie / alternative",
                "A short, quiet slap with little feedback to fill out a clean guitar.",
                S::Delay {
                    time_ms: 105.0,
                    feedback: 0.13,
                    mix: 0.20,
                    repeats_low_pass_hz: Some(5200.0),
                },
            ),
            preset(
                "Cascading Lines",
                "Post rock",
                "Long repeats for overlapping arpeggios. Time is in milliseconds.",
                S::Delay {
                    time_ms: 480.0,
                    feedback: 0.56,
                    mix: 0.36,
                    repeats_low_pass_hz: None,
                },
            ),
            preset(
                "Haze Echo",
                "Shoegaze",
                "Dense repeats behind the original guitar.",
                S::Delay {
                    time_ms: 360.0,
                    feedback: 0.68,
                    mix: 0.45,
                    repeats_low_pass_hz: None,
                },
            ),
        ],
        EffectKind::Chorus => vec![
            preset(
                "Slow Double",
                "Clean / shoegaze",
                "A slow stereo double with shallow pitch movement that leaves arpeggios defined.",
                S::Chorus {
                    rate_hz: 0.19,
                    depth_ms: 3.8,
                    mix: 0.35,
                },
            ),
            preset(
                "Silver Drift",
                "Shoegaze",
                "Slow, deep pitch motion for a wider-feeling sustained guitar.",
                S::Chorus {
                    rate_hz: 0.32,
                    depth_ms: 6.0,
                    mix: 0.55,
                },
            ),
            preset(
                "Clean Tide",
                "Post rock",
                "Subtle movement beneath bright, clean arpeggios.",
                S::Chorus {
                    rate_hz: 0.65,
                    depth_ms: 2.5,
                    mix: 0.28,
                },
            ),
        ],
        EffectKind::Compressor => vec![
            preset(
                "Pick Control",
                "Modern metal",
                "Moderate compression with enough attack time for the pick transient.",
                S::Compressor {
                    threshold_db: -16.0,
                    ratio: 3.0,
                    attack_ms: 15.0,
                    release_ms: 90.0,
                    knee_db: 4.0,
                    makeup_db: 2.0,
                },
            ),
            preset(
                "Sustain Bed",
                "Post rock",
                "Gentler knee and a longer release for even clean layers.",
                S::Compressor {
                    threshold_db: -24.0,
                    ratio: 3.5,
                    attack_ms: 25.0,
                    release_ms: 280.0,
                    knee_db: 9.0,
                    makeup_db: 4.0,
                },
            ),
        ],
        EffectKind::Saturation => vec![
            preset(
                "Warm Tape",
                "Indie / alternative",
                "A little soft harmonic density with most of the dry signal intact.",
                S::Saturation {
                    drive_db: 5.0,
                    mix: 0.32,
                },
            ),
            preset(
                "Dense Layer",
                "Shoegaze",
                "More harmonic weight for a separate texture layer.",
                S::Saturation {
                    drive_db: 15.0,
                    mix: 0.72,
                },
            ),
        ],
        EffectKind::Limiter => vec![
            preset(
                "Peak Guard",
                "Utility",
                "A conservative sample-peak ceiling for a guitar bus.",
                S::Limiter {
                    ceiling_db: -1.0,
                    release_ms: 100.0,
                    true_peak: false,
                },
            ),
            preset(
                "Soft Landing",
                "Post rock",
                "Extra output headroom and a slower recovery for large layered crescendos.",
                S::Limiter {
                    ceiling_db: -3.0,
                    release_ms: 220.0,
                    true_peak: false,
                },
            ),
            preset(
                "True-Peak 4x",
                "Mastering",
                "4x BS.1770-5 oversampled intersample true-peak ceiling at -1.0 dBTP.",
                S::Limiter {
                    ceiling_db: -1.0,
                    release_ms: 120.0,
                    true_peak: true,
                },
            ),
        ],
        EffectKind::Gain => vec![
            preset(
                "Layer Headroom",
                "Utility",
                "Lower a dense layer by 6 dB before it reaches the master.",
                S::Gain { gain_db: -6.0 },
            ),
            preset(
                "Quiet Detail",
                "Utility",
                "Raise a quiet texture by 3 dB; watch downstream peak levels.",
                S::Gain { gain_db: 3.0 },
            ),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effects::{AudioEffect, validate_chain};

    #[test]
    fn old_reverb_and_delay_settings_keep_their_serialized_values() {
        for legacy in [
            r#"{"type":"Reverb","mix":0.25,"size":0.5,"damping":0.5,"predelay_ms":15.0}"#,
            r#"{"type":"Delay","time_ms":300.0,"feedback":0.35,"mix":0.25}"#,
        ] {
            let settings: EffectSettings = serde_json::from_str(legacy).unwrap();
            let legacy: serde_json::Value = serde_json::from_str(legacy).unwrap();
            let saved: serde_json::Value =
                serde_json::from_str(&serde_json::to_string(&settings).unwrap()).unwrap();
            assert_eq!(saved, legacy);
            assert_eq!(settings, EffectSettings::new(settings.kind()));
        }
    }

    #[test]
    fn every_factory_preset_is_valid_unique_and_round_trips() {
        for kind in EffectKind::ALL {
            let presets = factory(kind);
            assert!(!presets.is_empty());
            let mut names = std::collections::HashSet::new();
            for entry in presets {
                assert!(names.insert(entry.name));
                assert_eq!(entry.settings.kind(), kind);
                entry.settings.validate().unwrap();
                let mut effect = AudioEffect::new(kind);
                effect.enabled = false;
                let id = effect.id;
                effect.settings = entry.settings;
                let encoded = serde_json::to_string(&effect).unwrap();
                let decoded: AudioEffect = serde_json::from_str(&encoded).unwrap();
                assert_eq!(decoded, effect);
                assert_eq!(decoded.id, id);
                assert!(!decoded.enabled);
                validate_chain(&[decoded]).unwrap();
            }
        }
    }

    #[test]
    fn guitar_presets_cover_the_requested_genres_with_distinct_voicings() {
        for kind in [
            EffectKind::Distortion,
            EffectKind::Overdrive,
            EffectKind::Fuzz,
            EffectKind::SuperThin,
            EffectKind::GuitarAmpCab,
        ] {
            let presets = factory(kind);
            for genre in ["Modern metal", "Djent", "Shoegaze", "Post rock"] {
                assert!(
                    presets.iter().any(|p| p.genre == genre),
                    "{kind:?}: {genre}"
                );
            }
            for (index, entry) in presets.iter().enumerate() {
                assert!(
                    presets[..index]
                        .iter()
                        .all(|other| other.settings != entry.settings)
                );
            }
        }
    }

    #[test]
    fn guitar_parameters_reject_nonfinite_and_crossed_filter_edges() {
        let mut settings = EffectSettings::new(EffectKind::Distortion);
        if let EffectSettings::Distortion { drive_db, .. } = &mut settings {
            *drive_db = f32::NAN;
        }
        assert!(settings.validate().is_err());
        let mut settings = EffectSettings::new(EffectKind::SuperThin);
        if let EffectSettings::SuperThin {
            low_cut_hz,
            high_cut_hz,
            ..
        } = &mut settings
        {
            *low_cut_hz = *high_cut_hz;
        }
        assert!(settings.validate().is_err());
    }
}
