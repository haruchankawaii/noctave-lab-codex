//! Optional repeatable listening fixtures. Outputs interleaved 48 kHz stereo f32.
use crate::{presets::factory, synth::Engine};
use std::{
    fs::{File, create_dir_all},
    io::{BufWriter, Write},
    path::PathBuf,
};

#[test]
#[ignore = "set PRISM_RENDER to a directory for audio comparison"]
fn render() {
    let dir = PathBuf::from(std::env::var_os("PRISM_RENDER").unwrap());
    create_dir_all(&dir).unwrap();
    let mut e = Engine::new(48000.);
    let all = std::env::var_os("PRISM_AUDIT").is_some();
    let mut report = BufWriter::new(File::create(dir.join("levels.csv")).unwrap());
    writeln!(report, "id,category,rms,peak,mono").unwrap();
    for (id, p) in factory().iter().enumerate() {
        let demo = [
            0, 3, 4, 64, 88, 93, 16, 116, 25, 142, 160, 166, 40, 187, 203, 210, 232, 233,
        ]
        .contains(&id);
        if !demo && !all {
            continue;
        }
        let mut audio =
            demo.then(|| BufWriter::new(File::create(dir.join(format!("{id}.raw"))).unwrap()));
        e.set_patch(p.editions[0]);
        e.reset();
        e.transport(144., (4, 4));
        let mut peak = 0f32;
        let mut power = 0f64;
        let mut mono = 0f64;
        let mut notes = Vec::new();
        for (i, &k) in [0_i16, 0, 7, 0, 12, 10, 7, 10, 3, 3, 10, 3, 15, 14, 10, 7, 0]
            .iter()
            .enumerate()
        {
            let down = i % 4 == 0;
            let head = if i < 8 { 0 } else { 3 };
            let phrase = match p.category {
                0 => vec![33 + k],
                1 | 3 => vec![if p.category == 1 { 69 } else { 57 } + k],
                2 | 4 if i % 8 == 0 => vec![45 + head, 60 + head, 64 + head, 71 + head],
                5 | 6 if i % 8 == 0 => vec![45 + head, 60 + head],
                7 if i == 0 => vec![48],
                _ => vec![],
            };
            if !phrase.is_empty() || i == 16 {
                for pitch in notes.drain(..) {
                    e.note_off(pitch, 0, pitch as i32);
                }
                if i != 16 {
                    for pitch in phrase {
                        notes.push(pitch);
                        e.note_on(
                            pitch,
                            0,
                            pitch as i32,
                            if down {
                                0.93
                            } else if i % 2 == 0 {
                                0.83
                            } else {
                                0.69
                            },
                            0.,
                        );
                    }
                }
            }
            for j in 0..if i == 16 { 96000 } else { 10000 } {
                if j == if i % 2 == 0 { 9400 } else { 6300 } && matches!(p.category, 0 | 1 | 3) {
                    for pitch in notes.drain(..) {
                        e.note_off(pitch, 0, pitch as i32);
                    }
                }
                let [l, r] = e.sample();
                assert!(l.is_finite() && r.is_finite());
                peak = peak.max(l.abs()).max(r.abs());
                if i < 16 {
                    power += ((l * l + r * r) * 0.5) as f64;
                    mono += ((l + r).powi(2) * 0.25) as f64;
                }
                if let Some(w) = audio.as_mut() {
                    w.write_all(&l.to_le_bytes()).unwrap();
                    w.write_all(&r.to_le_bytes()).unwrap();
                }
            }
        }
        writeln!(
            report,
            "{id},{},{:.2},{:.2},{:.2}",
            p.category,
            10. * (power / 160000.).log10(),
            20. * peak.log10(),
            10. * (mono / power).log10()
        )
        .unwrap();
    }
}
