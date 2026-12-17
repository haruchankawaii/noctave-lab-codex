//! Optional release checks. The original binaries are only test inputs and are
//! never bundled with Orchestra.
use noctave_lab::{
    audition,
    plugins::{
        self, PluginInstrument, PluginNoteEvent,
        orchestra::{self, LEGACY, P, PREVIEW, PROGRAMS},
    },
};
use std::path::{Path, PathBuf};

fn bundle() -> PathBuf {
    std::env::var_os("NOCTAVE_ORCHESTRA_BUNDLE")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            Path::new(env!("CARGO_MANIFEST_DIR")).join("dist/Plugins/Noctave Orchestra.vst3")
        })
        .canonicalize()
        .unwrap()
}

fn load(path: &Path, class: &str) -> PluginInstrument {
    let descriptors = plugins::probe_descriptors(path).unwrap();
    assert_eq!(descriptors.len(), 1);
    assert_eq!(descriptors[0].class_id, class);
    PluginInstrument::load(&descriptors[0], 48000., 256).unwrap()
}

fn exercise(h: &mut PluginInstrument, key: u8) -> Vec<f32> {
    let mut samples = Vec::with_capacity(512 * 188);
    for block in 0..188 {
        let (mut l, mut r) = ([0.; 256], [0.; 256]);
        let event = [PluginNoteEvent {
            note: key,
            velocity: if block == 0 { 0.78 } else { 0. },
            on: block == 0,
            offset: 13,
        }];
        h.process(
            &mut l,
            &mut r,
            if block == 0 || block == 149 {
                &event
            } else {
                &[]
            },
            106.,
            block * 256,
            true,
        )
        .unwrap();
        samples.extend(l);
        samples.extend(r);
    }
    assert!(samples.iter().all(|v| v.is_finite() && v.abs() <= 1.));
    samples
}

#[test]
#[ignore = "requires a built Orchestra VST3"]
fn orchestra_factory_through_the_native_host() {
    let mut h = load(&bundle(), orchestra::CLASS);
    let bank = audition::banks()
        .iter()
        .find(|b| b.class == orchestra::CLASS)
        .unwrap();
    assert_eq!(bank.names.len(), PROGRAMS);
    let params = h.parameters().unwrap();
    assert_eq!(params.len(), P::Count as usize);
    assert_eq!(params[0].step_count as usize + 1, PROGRAMS);
    for (i, &key) in PREVIEW.iter().enumerate() {
        h.set_parameter(0, i as f64 / (PROGRAMS - 1) as f64)
            .unwrap();
        let a = exercise(&mut h, key);
        assert!(
            a.iter().any(|x| x.abs() > 0.0005),
            "Silent program {i}: {}",
            bank.names[i]
        );
        let program = &h.parameters().unwrap()[0];
        assert_eq!(program.display, bank.names[i]);
    }
}

#[test]
#[ignore = "requires a built Orchestra VST3 and a desktop session"]
fn orchestra_editor_attach_and_reopen() {
    plugins::smoke_test_editor(&bundle()).unwrap();
}

#[test]
#[ignore = "requires a built Orchestra VST3"]
fn full_mix_keeps_timed_silence_and_every_audible_frame_of_the_tail() {
    use noctave_lab::{
        export::{ExportKind, ExportOptions, ExportSelection, RenderQuality, export_audio},
        model::{Clip, Note, PluginRef, Project, TrackKind},
    };
    use std::sync::atomic::AtomicBool;
    let dir = tempfile::tempdir().unwrap();
    let mut project = Project::new();
    project.bpm = 120.;
    project.add_track(TrackKind::Midi);
    let track = &mut project.tracks[0];
    track.plugin = Some(PluginRef {
        path: bundle().to_string_lossy().into_owned(),
        class_id: orchestra::CLASS.into(),
        name: orchestra::NAME.into(),
        state: vec![],
        // Dry, short harp attack with long gaps between echoes.
        parameters: [
            (P::Program as u32, 408. / 431.),
            (P::Room as u32, 0.),
            (P::Hold as u32, 0.),
            (P::Release as u32, 0.),
            (P::Echo as u32, 0.65),
            (P::Time as u32, 0.85),
        ]
        .into(),
    });
    track.clips.push(Clip::midi(
        "Delayed harp",
        0.,
        2.,
        vec![Note {
            pitch: 64,
            start_beat: 1.5,
            length_beats: 0.25,
            velocity: 0.88,
            string_position: None,
        }],
    ));
    let render = |name: &str, quality, selection| {
        let target = dir.path().join(name);
        let options = ExportOptions {
            sample_rate: 16000,
            quality,
            selection,
            ..Default::default()
        };
        export_audio(
            &project,
            dir.path(),
            &target,
            ExportKind::Mix,
            options,
            &AtomicBool::new(false),
        )
        .unwrap();
        hound::WavReader::open(target)
            .unwrap()
            .into_samples::<i32>()
            .collect::<Result<Vec<_>, _>>()
            .unwrap()
    };
    for quality in [RenderQuality::Draft, RenderQuality::HighQuality] {
        let untrimmed = render(
            "selection.wav",
            quality,
            Some(ExportSelection {
                range: [0., 2.],
                include_tail: true,
            }),
        );
        let mix = render("song.wav", quality, None);
        assert!(untrimmed.len() >= 30 * 32000);
        assert!(mix.len() > 2 * 32000 && mix.len() < 25 * 32000);
        assert!(mix[..22000].iter().all(|&v| v == 0));
        assert!(mix[48000..].iter().any(|v| v.abs() > 100));
        assert_eq!(mix, &untrimmed[..mix.len()]);
        assert!(untrimmed[mix.len()..].iter().all(|&v| v == 0));
    }
}

#[test]
#[ignore = "requires the four retired VST3s in NOCTAVE_LEGACY_ORCHESTRA_PLUGINS"]
fn orchestra_migrates_whole_processor_and_controller_blobs() {
    let old_dir = PathBuf::from(std::env::var_os("NOCTAVE_LEGACY_ORCHESTRA_PLUGINS").unwrap());
    let mut instrument = load(&bundle(), orchestra::CLASS);
    let mut check = load(&bundle(), orchestra::CLASS);
    for section in &LEGACY {
        let mut previous = load(
            &old_dir
                .join(format!("{}.vst3", section.name))
                .canonicalize()
                .unwrap(),
            section.class,
        );
        let mut old = load(
            &old_dir
                .join(format!("{}.vst3", section.name))
                .canonicalize()
                .unwrap(),
            section.class,
        );
        let mut max_diff = 0f32;
        for n in 0..section.count {
            let i = n + section.first;
            previous
                .set_parameter(0, n as f64 / (section.count - 1) as f64)
                .unwrap();
            previous.set_parameter(1, 0.647).unwrap();
            let _ = exercise(&mut previous, PREVIEW[i]);
            let state = previous.save_state().unwrap();
            old.load_state(&state).unwrap();
            let before = exercise(&mut old, PREVIEW[i]);
            instrument.load_state(&state).unwrap();
            let after = exercise(&mut instrument, PREVIEW[i]);
            let fresh = instrument.save_state().unwrap();
            check.load_state(&fresh).unwrap();
            let reloaded = exercise(&mut check, PREVIEW[i]);
            let params = check.parameters().unwrap();
            assert_eq!(
                (params[0].value * (PROGRAMS - 1) as f64).round() as usize,
                i
            );
            assert!((params[1].value - 0.647).abs() < 0.00001);
            assert_eq!(after, reloaded, "save and reopen, program {i}");
            let diff = before
                .iter()
                .zip(&after)
                .fold(0f32, |d, (a, b)| d.max((a - b).abs()));
            max_diff = max_diff.max(diff);
            assert!(
                diff < 0.00001,
                "{} program {n} max sample difference {diff}",
                section.name
            );
        }
        println!(
            "{} / {} rendered programs / max abs difference {max_diff}",
            section.name, section.count
        );
    }
}
