//! Render the DI comparison reel using the public engine. No external guitar files.
use noctave_forge::*;
use std::{
    fmt::Write,
    path::{Path, PathBuf},
};

const RATE: u32 = 48000;
fn write(path: &Path, frames: &[[f32; 2]]) {
    let mut wav = hound::WavWriter::create(
        path,
        hound::WavSpec {
            sample_rate: RATE,
            bits_per_sample: 24,
            channels: 2,
            sample_format: hound::SampleFormat::Int,
        },
    )
    .unwrap();
    for &v in frames.iter().flatten() {
        assert!(v.is_finite() && v.abs() < 1.);
        wav.write_sample((v * 8388607.).round() as i32).unwrap();
    }
    wav.finalize().unwrap();
}
fn render(take: usize, p: Patch, files: &Assets, tail: f32) -> Vec<[f32; 2]> {
    let mut rig = Engine::new(RATE as f32);
    rig.set_assets(files).unwrap();
    rig.set_patch(p);
    rig.reset();
    let mut input = dry_take(take, RATE);
    input.resize(input.len() + (tail * RATE as f32) as usize, [0.; 2]);
    rig.process(&mut input);
    if tail > 0. {
        let fade = (RATE as f32 * (tail * 0.48).min(0.48)) as usize;
        for (k, x) in input.iter_mut().rev().take(fade).enumerate() {
            let t = 0.5 - 0.5 * (std::f32::consts::PI * k as f32 / fade as f32).cos();
            *x = x.map(|v| v * t)
        }
    }
    input
}
fn main() {
    let dest = PathBuf::from(std::env::args_os().nth(1).expect("output folder"));
    let clips = dest.join("Clips");
    std::fs::create_dir_all(&clips).unwrap();
    let mut reel = Vec::new();
    let mut notes = String::from(
        "# Noctave Forge 1.1 — Guitar DI\n\nAll audio comes from six DI phrases built into Forge. Each excerpt has a static monitoring trim for comparison and a short end fade. The dry excerpts go straight to the file. No outboard effects or mastering.\n\n| Start | Clip | Guitar DI | Preset | Monitor trim |\n|---|---|---|---|---|\n",
    );
    let mut index = 0;
    let mut emit = |name: &str,
                    take: usize,
                    id: Option<usize>,
                    capture: Capture,
                    params: &[(usize, f32)],
                    tail: f32| {
        index += 1;
        let mut frames = if let Some(id) = id {
            let mut p = factory()[id].patch;
            if capture != Capture::None {
                p.put(NAM, 1.);
                p.put(17, 0.);
                p.put(41, 0.)
            }
            for &(id, plain) in params {
                p.put(id, plain);
            }
            render(
                take,
                p,
                &Assets {
                    capture,
                    ..Default::default()
                },
                tail,
            )
        } else {
            dry_take(take, RATE)
        };
        let rms = (frames.iter().flatten().map(|v| v * v).sum::<f32>() / (frames.len() * 2) as f32)
            .sqrt();
        let peak = frames.iter().flatten().map(|x| x.abs()).fold(0., f32::max);
        assert!(peak > 0.001 && rms > 1e-5);
        let gain = (0.087 / rms).min(0.86 / peak);
        frames.iter_mut().flatten().for_each(|v| *v *= gain);
        let start = reel.len() as f64 / RATE as f64;
        let label = if let Some(id) = id {
            factory()[id].name
        } else {
            "Dry"
        };
        writeln!(
            notes,
            "| {:02}:{:04.1} | {index:02} · {name} | {} | {label} | {:+.1} dB |",
            (start / 60.).floor() as i32,
            start % 60.,
            TAKES[take],
            20. * gain.log10()
        )
        .unwrap();
        let path = clips.join(format!("{index:02} - {name}.wav"));
        write(&path, &frames);
        println!(
            "{index:02} {name} | raw RMS {:.2} | peak {:.2}",
            20. * rms.log10(),
            20. * peak.log10()
        );
        reel.extend_from_slice(&frames);
        reel.resize(reel.len() + RATE as usize / 5, [0.; 2]);
    };
    emit("Strat DI", 0, None, Capture::None, &[], 0.);
    emit("Morning Glass", 0, Some(0), Capture::None, &[], 0.8);
    emit(
        "RiffSmith Clean",
        0,
        Some(0),
        Capture::Clean,
        &[(8, 12.)],
        0.8,
    );
    emit(
        "RiffSmith Driven",
        0,
        Some(0),
        Capture::Driven,
        &[(8, 12.)],
        0.8,
    );
    emit("Palm mute DI", 3, None, Capture::None, &[], 0.);
    emit("Binary Fracture", 3, Some(340), Capture::None, &[], 0.65);
    emit(
        "Abyss Walker - Down five",
        3,
        Some(360),
        Capture::None,
        &[(DROP, 5.)],
        0.9,
    );
    emit("Open chords DI", 4, None, Capture::None, &[], 0.);
    emit(
        "British Fire - Greenback",
        4,
        Some(202),
        Capture::None,
        &[],
        1.,
    );
    emit(
        "Lavender Static - Quad",
        4,
        Some(400),
        Capture::None,
        &[],
        2.5,
    );
    emit("Natural harmonics DI", 5, None, Capture::None, &[], 0.);
    emit("Heavens Gate", 5, Some(440), Capture::None, &[], 3.);
    emit(
        "Bright single",
        1,
        Some(60),
        Capture::None,
        &[(PICK, 1.), (PICK_POS, 22.), (PICK_LOAD, 30.)],
        0.65,
    );
    emit(
        "Warm humbucker",
        1,
        Some(60),
        Capture::None,
        &[(PICK, 4.), (PICK_POS, 66.), (PICK_LOAD, 65.)],
        0.65,
    );
    emit(
        "Octave feedback",
        2,
        Some(420),
        Capture::None,
        &[(HOWL, 57.), (OVERTONE, 1.), (BLOOM, 350.)],
        2.8,
    );
    write(&dest.join("Forge 1.1 - Guitar DI.wav"), &reel);
    notes.push_str("\n## Credits\n\nSee [recording credits and licences](IR-SOURCES.md) for GuitarJam, EG-IPT, Guitar-TECHS, Jester Dyne and RiffSmith. The three arranged DI phrases and their rendered excerpts retain the applicable CC BY 4.0 recording credits. Concert pitch, articulation and recorded notes are described in that file.\n");
    std::fs::write(dest.join("Tracklist.md"), notes).unwrap();
}
