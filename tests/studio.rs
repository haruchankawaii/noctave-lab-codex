use noctave_lab::{
    audio::Renderer,
    effects::{AudioEffect, EffectKind},
    model::{Clip, Note, Project, TrackKind},
    synth::{NativeInstrument, SynthPreset},
};
use std::{fs, time::Instant};
fn session(count: usize) -> Project {
    let mut project = Project::new();
    for i in 0..count {
        let id = project.add_track(TrackKind::Midi);
        let track = project.find_track_mut(id).unwrap();
        track.native_instrument = Some(NativeInstrument::Synth(SynthPreset::ALL[0].settings()));
        track.effects.push(AudioEffect::new(EffectKind::Gain));
        track.gain = 0.1;
        track.clips.push(Clip::midi(
            "Studio check",
            0.,
            8.,
            vec![Note {
                pitch: 48 + (i % 24) as u8,
                start_beat: 0.,
                length_beats: 2.,
                velocity: 0.65,
                string_position: None,
            }],
        ));
    }
    project
}
#[test]
fn stress_sessions() {
    let root = tempfile::tempdir().unwrap();
    for count in [14, 32, 64] {
        let path = root.path().join(format!("{count}.noctave.json"));
        session(count).save(&path).unwrap();
        let start = Instant::now();
        let project = Project::load(&path).unwrap();
        assert_eq!(project.tracks.len(), count);
        let mut renderer = Renderer::new(project, root.path(), 48000).unwrap();
        let open = start.elapsed();
        renderer.play();
        let mut out = [[0.; 2]; 128];
        let mut peak = 0f32;
        let mut times = Vec::new();
        for _ in 0..375 {
            let start = Instant::now();
            renderer.render(&[], &mut out).unwrap();
            times.push(start.elapsed().as_micros());
            for &s in out.as_flattened() {
                assert!(s.is_finite());
                peak = peak.max(s.abs());
            }
        }
        assert!(peak > 0.00001);
        times.sort_unstable();
        println!(
            "{count} tracks, load {open:?}, 375 blocks x 128 frames, p95 {} us, max {} us, peak {peak}",
            times[356], times[374]
        );
    }
}
#[test]
fn recover_previous_autosave_when_latest_is_invalid() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("take.noctave.json");
    let mut p = session(2);
    p.name = "saved".into();
    p.save(&path).unwrap();
    p.name = "one".into();
    p.save_recovery(&path).unwrap();
    p.name = "two".into();
    p.save_recovery(&path).unwrap();
    fs::write(Project::recovery_path(&path), b"{").unwrap();
    assert_eq!(Project::load(&path).unwrap().name, "saved");
    fs::write(&path, b"{").unwrap();
    assert_eq!(Project::load_with_recovery(&path).unwrap().0.name, "one");
}
