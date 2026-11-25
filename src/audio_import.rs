use super::*;

impl App {
    /// Import into the visible workspace as one successful project edit. A
    /// failed decode or copy must not leave a new empty track in the session.
    pub(super) fn import_audio_path(&mut self, path: &Path) {
        self.import_audio_path_at(path, self.ui.selected_track, self.position());
    }

    pub(super) fn import_audio_path_at(&mut self, path: &Path, target: Option<Uuid>, start: f64) {
        let ideas_workspace = self.ui.is_ideas_workspace();
        let selected = target.filter(|id| {
            self.ui.project.find_track(*id).is_some_and(|track| {
                if ideas_workspace {
                    track.kind == TrackKind::Idea
                } else {
                    track.kind != TrackKind::Midi
                }
            })
        });
        let mut candidate = self.ui.project.clone();
        let track = selected.unwrap_or_else(|| {
            candidate.add_track(if ideas_workspace {
                TrackKind::Idea
            } else {
                TrackKind::Audio
            })
        });
        match candidate.import_audio(path, track, start, &self.directory) {
            Ok(clip) => {
                self.stop_idea_preview(true);
                self.ui.checkpoint();
                self.ui.project = candidate;
                self.ui.select_clip(clip);
                self.ui.reveal_selected_track();
                self.ui.project_changed();
                self.sync_needed = true;
                self.message = "Audio imported into project assets".into();
            }
            Err(error) => self.message = error,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{offline_app, undo_project_for_test};

    fn write_humming(path: &Path) -> Vec<u8> {
        let mut writer = hound::WavWriter::create(
            path,
            hound::WavSpec {
                channels: 2,
                sample_rate: 44_100,
                bits_per_sample: 24,
                sample_format: hound::SampleFormat::Int,
            },
        )
        .unwrap();
        for index in 0..44_100 {
            let sample = ((std::f32::consts::TAU * 293.664_76 * index as f32 / 44_100.0).sin()
                * 0.25
                * 8_388_607.0) as i32;
            writer.write_sample(sample).unwrap();
            writer.write_sample(sample).unwrap();
        }
        writer.finalize().unwrap();
        std::fs::read(path).unwrap()
    }

    fn project_bytes(app: &App) -> Vec<u8> {
        serde_json::to_vec(&app.ui.project).unwrap()
    }

    #[test]
    fn mp3_import_is_gapless_and_reopens_as_a_portable_audio_clip() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("riff.MP3");
        let encoded = include_bytes!("../assets/test/tone-330hz-250ms.mp3");
        std::fs::write(&source, encoded).unwrap();
        let mut app = offline_app(directory.path());
        let track = app.ui.project.add_track(TrackKind::Audio);
        app.import_audio_path_at(&source, Some(track), 4.0);
        let clip = &app.ui.project.find_track(track).unwrap().clips[0];
        assert_eq!(clip.start_beat, 4.0);
        let ClipContent::Audio { path, .. } = &clip.content else { panic!("Expected decoded audio") };
        assert!(path.ends_with(".wav"));
        let wave = model::load_wave(app.directory.join(path)).unwrap();
        assert_eq!(wave.sample_rate, 44_100);
        assert_eq!(wave.samples.len(), 11_025);
        assert!(wave.samples.iter().any(|sample| sample[0].abs() > 0.08));
        let portable = tempfile::tempdir().unwrap();
        let file = portable.path().join("demo.noctave.json");
        let copied = app.ui.project.save_as(&file, &app.directory).unwrap();
        let ClipContent::Audio { path: copied_path, .. } = &copied.find_track(track).unwrap().clips[0].content else { panic!("Expected copied WAV") };
        assert_eq!(wave.samples, model::load_wave(portable.path().join(copied_path)).unwrap().samples);
        assert_eq!(std::fs::read(source).unwrap(), encoded);
    }

    #[test]
    fn context_import_uses_clicked_track_and_beat() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("riff.wav");
        write_humming(&source);
        let mut app = offline_app(directory.path());
        let target = app.ui.project.add_track(TrackKind::Audio);
        let other = app.ui.project.add_track(TrackKind::Audio);
        app.ui.select_track(other);
        app.import_audio_path_at(&source, Some(target), 12.0);
        assert_eq!(app.ui.project.find_track(target).unwrap().clips[0].start_beat, 12.0);
        assert!(app.ui.project.find_track(other).unwrap().clips.is_empty());
        assert!(app.ui.undo());
        assert!(app.ui.project.find_track(target).unwrap().clips.is_empty());
    }

    #[test]
    fn imported_humming_stays_on_selected_idea_and_can_be_analyzed() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("humming.wav");
        let original_source = write_humming(&source);
        let mut app = offline_app(directory.path());
        let hidden_audio = app.ui.project.add_track(TrackKind::Audio);
        let midi = app.ui.project.add_track(TrackKind::Midi);
        let original_midi = Clip::midi(
            "Edited melody",
            4.0,
            2.0,
            vec![Note {
                pitch: 69,
                start_beat: 0.2,
                length_beats: 0.7,
                velocity: 0.4,
                string_position: None,
            }],
        );
        app.ui
            .project
            .find_track_mut(midi)
            .unwrap()
            .clips
            .push(original_midi.clone());
        let idea = app.ui.project.add_track(TrackKind::Idea);
        app.ui.project.find_track_mut(idea).unwrap().role = Some("Humming / vocal melody".into());
        app.ui.prepare_audio_recording(idea);
        let before = project_bytes(&app);

        app.import_audio_path(&source);

        assert!(app.ui.is_ideas_workspace());
        assert_eq!(app.ui.selected_track, Some(idea));
        assert_eq!(app.ui.project.tracks.len(), 3);
        let clip = app.ui.project.find_track(idea).unwrap().clips[0].clone();
        assert_eq!(app.ui.selected_clip_id(), Some(clip.id));
        assert_eq!(clip.start_beat, 0.0);
        assert!((clip.length_beats - 2.0).abs() < 1e-10);
        assert!(
            app.ui
                .project
                .find_track(hidden_audio)
                .unwrap()
                .clips
                .is_empty()
        );
        assert_eq!(
            serde_json::to_vec(&app.ui.project.find_track(midi).unwrap().clips[0]).unwrap(),
            serde_json::to_vec(&original_midi).unwrap()
        );
        let ClipContent::Audio { path, .. } = &clip.content else {
            panic!("Import must retain the audio source")
        };
        assert_eq!(
            std::fs::read(Project::resolve_audio_path(path, directory.path())).unwrap(),
            original_source
        );
        assert_eq!(std::fs::read(&source).unwrap(), original_source);
        assert!(app.ui.dirty && app.sync_needed);

        // Undo restores the complete pre-import session in one gesture. Import
        // again so the same real PCM fixture also covers Analyze take.
        undo_project_for_test(&mut app);
        assert_eq!(project_bytes(&app), before);
        app.ui.prepare_audio_recording(idea);
        app.import_audio_path(&source);
        let imported = app.ui.selected_clip_id().unwrap();
        app.analyze_idea(idea);
        let deadline = Instant::now() + Duration::from_secs(3);
        while app.analysis_jobs.pending() && Instant::now() < deadline {
            app.events();
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(!app.analysis_jobs.pending(), "{}", app.message);
        let analysis = valid_idea_analysis(&app.ui.project, imported).expect(&app.message);
        assert!(!analysis.raw_notes.is_empty());
        assert!(analysis.raw_notes.iter().all(|note| note.pitch == 62));
        assert_eq!(analysis.role, "Humming / vocal melody");
        assert_eq!(std::fs::read(&source).unwrap(), original_source);
        app.ui.project.validate().unwrap();
    }

    #[test]
    fn ideas_import_creates_a_visible_layer_for_hidden_or_stale_selection() {
        for (selected_kind, stale) in [
            (Some(TrackKind::Audio), false),
            (Some(TrackKind::Midi), false),
            (None, false),
            (None, true),
        ] {
            let directory = tempfile::tempdir().unwrap();
            let source = directory.path().join("humming.wav");
            write_humming(&source);
            let mut app = offline_app(directory.path());
            let context = app.ui.project.add_track(TrackKind::Idea);
            app.ui.prepare_audio_recording(context);
            let selected = selected_kind.map(|kind| app.ui.project.add_track(kind));
            app.ui.selected_track = selected.or_else(|| stale.then(Uuid::new_v4));
            let before = project_bytes(&app);
            let track_count = app.ui.project.tracks.len();

            app.import_audio_path(&source);

            let target = app.ui.selected_track.unwrap();
            assert!(app.ui.is_ideas_workspace());
            assert_eq!(app.ui.project.tracks.len(), track_count + 1);
            assert_eq!(
                app.ui.project.find_track(target).unwrap().kind,
                TrackKind::Idea
            );
            assert!(app.ui.project.find_track(context).unwrap().clips.is_empty());
            if let Some(selected) = selected {
                assert!(
                    app.ui
                        .project
                        .find_track(selected)
                        .unwrap()
                        .clips
                        .is_empty()
                );
            }
            assert_eq!(app.ui.project.find_track(target).unwrap().clips.len(), 1);
            assert_eq!(
                app.ui.selected_clip_id(),
                Some(app.ui.project.find_track(target).unwrap().clips[0].id)
            );
            undo_project_for_test(&mut app);
            assert_eq!(project_bytes(&app), before);
        }
    }

    #[test]
    fn arrange_import_retains_audio_target_or_creates_audio_for_midi_selection() {
        for selected_kind in [TrackKind::Audio, TrackKind::Midi, TrackKind::Idea] {
            let directory = tempfile::tempdir().unwrap();
            let source = directory.path().join("humming.wav");
            write_humming(&source);
            let mut app = offline_app(directory.path());
            let selected = app.ui.project.add_track(selected_kind);
            app.ui.select_track(selected);

            app.import_audio_path(&source);

            let target = app.ui.selected_track.unwrap();
            assert_eq!(
                app.ui.is_ideas_workspace(),
                selected_kind == TrackKind::Idea
            );
            assert_eq!(
                app.ui.project.find_track(target).unwrap().kind,
                if selected_kind == TrackKind::Idea {
                    TrackKind::Idea
                } else {
                    TrackKind::Audio
                }
            );
            assert_eq!(target == selected, selected_kind != TrackKind::Midi);
            assert_eq!(
                app.ui.project.tracks.len(),
                if selected_kind != TrackKind::Midi {
                    1
                } else {
                    2
                }
            );
            assert_eq!(app.ui.project.find_track(target).unwrap().clips.len(), 1);
        }
    }

    #[test]
    fn failed_import_preserves_project_selection_dirty_state_and_undo() {
        let directory = tempfile::tempdir().unwrap();
        let bad_source = directory.path().join("not-a-wave.wav");
        std::fs::write(&bad_source, b"broken WAV").unwrap();
        let original_source = std::fs::read(&bad_source).unwrap();
        let mut app = offline_app(directory.path());
        let context = app.ui.project.add_track(TrackKind::Idea);
        app.ui.prepare_audio_recording(context);
        let hidden = app.ui.project.add_track(TrackKind::Audio);
        app.ui.select_track(hidden);
        // One legitimate prior edit verifies that failure does not steal Undo.
        let before_edit = project_bytes(&app);
        app.ui.checkpoint();
        app.ui.project.name = "Prior edit".into();
        app.ui.project_changed();
        let before_failure = project_bytes(&app);
        app.sync_needed = false;

        app.import_audio_path(&bad_source);

        assert!(app.message.starts_with("Cannot read WAV"));
        assert_eq!(project_bytes(&app), before_failure);
        assert_eq!(app.ui.selected_track, Some(hidden));
        assert_eq!(app.ui.selected_clip_id(), None);
        assert!(app.ui.is_ideas_workspace());
        assert!(app.ui.dirty);
        assert!(!app.sync_needed);
        assert!(!directory.path().join("assets/audio").exists());
        assert_eq!(std::fs::read(&bad_source).unwrap(), original_source);
        undo_project_for_test(&mut app);
        assert_eq!(project_bytes(&app), before_edit);

        // The same failed import on a clean session must remain clean, too.
        let mut clean = offline_app(directory.path());
        let clean_before = project_bytes(&clean);
        clean.import_audio_path(&bad_source);
        assert_eq!(project_bytes(&clean), clean_before);
        assert!(!clean.ui.dirty && !clean.sync_needed);
    }

    #[test]
    fn empty_wave_and_asset_copy_failure_do_not_create_tracks_or_undo() {
        let directory = tempfile::tempdir().unwrap();
        let empty = directory.path().join("empty.wav");
        hound::WavWriter::create(
            &empty,
            hound::WavSpec {
                channels: 1,
                sample_rate: 8_000,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            },
        )
        .unwrap()
        .finalize()
        .unwrap();
        let mut app = offline_app(directory.path());
        let before = project_bytes(&app);

        app.import_audio_path(&empty);

        assert_eq!(app.message, "WAV source contains no audio frames");
        assert_eq!(project_bytes(&app), before);
        assert!(!app.ui.dirty && !app.sync_needed);
        let source = directory.path().join("humming.wav");
        let original = write_humming(&source);
        std::fs::write(
            directory.path().join("assets"),
            b"A file blocks the asset directory",
        )
        .unwrap();

        app.import_audio_path(&source);

        assert!(
            app.message
                .starts_with("Cannot create audio assets directory")
        );
        assert_eq!(project_bytes(&app), before);
        assert_eq!(app.ui.selected_track, None);
        assert_eq!(app.ui.selected_clip_id(), None);
        assert!(!app.ui.dirty && !app.sync_needed);
        assert_eq!(std::fs::read(&source).unwrap(), original);
        undo_project_for_test(&mut app);
        assert_eq!(project_bytes(&app), before);
    }
}
