use super::*;
use noctave_lab::reference_audition::{ReferenceAudition, ReferenceSide};
use noctave_lab::ui::ReferenceComparison;

impl App {
    pub(super) fn compare_reference(&mut self, for_master: bool) {
        if let Some(comparison) = self.ui.reference_comparison
            && comparison.for_master == for_master
        {
            if let Some((side, level)) = comparison.playing
                && let Some(preview) = self.idea_preview
                && let Some(engine) = &self.engine
            {
                let side = side.other();
                engine.select_reference_side(preview.request, side);
                self.ui.reference_comparison = Some(ReferenceComparison {
                    playing: Some((side, level)),
                    ..comparison
                });
            }
            return;
        }
        if self.mix_busy() || self.mix_jobs.pending() || self.ui.reference_pending_flag {
            self.ui.reference_message_text =
                "Finish recording or the active render before comparing a reference".into();
            return;
        }
        if self.engine.is_none() {
            self.ui.reference_message_text = "Open Audio settings to hear the comparison".into();
            return;
        }
        if self.comparison_reference(for_master).is_none() {
            return;
        }
        self.stop_idea_preview(true);
        self.cache_activity();
        self.sync();
        let (request, _) = self.reference_jobs.start();
        self.ui.reference_comparison = Some(ReferenceComparison {
            for_master,
            playing: None,
        });
        let project = &self.ui.project;
        let has_plugins = project.tracks.iter().any(|track| {
            track.plugin.is_some()
                || track
                    .effects
                    .iter()
                    .any(|fx| fx.kind() == noctave_lab::effects::EffectKind::Vst3)
        }) || project.routing.buses.iter().any(|bus| {
            bus.effects
                .iter()
                .any(|fx| fx.kind() == noctave_lab::effects::EffectKind::Vst3)
        }) || project
            .master_effects
            .iter()
            .any(|fx| fx.kind() == noctave_lab::effects::EffectKind::Vst3);
        if has_plugins {
            self.snapshot = Some(SnapshotAction::ReferenceComparison(request));
            self.engine.as_ref().unwrap().request_states();
        } else {
            self.prepare_reference_comparison(request);
        }
    }

    fn comparison_reference(&self, for_master: bool) -> Option<&mix_assistant::ReferenceProfile> {
        if for_master {
            self.ui.project.master_settings.reference.as_ref()
        } else {
            self.ui.project.auto_mix_settings.reference.as_ref()
        }
    }

    pub(super) fn prepare_reference_comparison(&mut self, request: Uuid) {
        let Some((active, cancelled)) = &self.reference_jobs.active else {
            return;
        };
        if *active != request {
            return;
        }
        let Some(comparison) = self.ui.reference_comparison else {
            return;
        };
        let Some(reference) = self.comparison_reference(comparison.for_master).cloned() else {
            self.stop_idea_preview(true);
            return;
        };
        let Some(engine) = &self.engine else {
            self.stop_idea_preview(true);
            return;
        };
        let project = self.ui.project.clone();
        let range = project.loop_region.unwrap_or_else(|| {
            if comparison.for_master {
                [
                    project.master_settings.start_beat,
                    project.master_settings.end_beat(),
                ]
            } else {
                [
                    project.mix_settings.start_beat,
                    project.mix_settings.end_beat(),
                ]
            }
        });
        let rate = engine.settings.sample_rate;
        let directory = self.directory.clone();
        let cancelled = Arc::clone(cancelled);
        let (tx, rx) = mpsc::channel();
        self.jobs.push(rx);
        std::thread::spawn(move || {
            let result = ReferenceAudition::prepare(
                &project, &directory, &reference, range, rate, &cancelled,
            );
            let _ = tx.send(JobResult::ReferenceReady { request, result });
        });
    }

    pub(super) fn finish_reference_comparison(
        &mut self,
        request: Uuid,
        result: Result<ReferenceAudition, String>,
    ) {
        if !self.reference_jobs.finish(request) {
            return;
        }
        let Some(comparison) = self.ui.reference_comparison.take() else {
            return;
        };
        let audio = match result {
            Ok(audio) if !self.composition_recording() => audio,
            Ok(_) => return,
            Err(error) => {
                self.ui.reference_message_text = error;
                return;
            }
        };
        let Some(engine) = &self.engine else { return };
        let position = engine.status().position_beats;
        let playing = engine.status().playing;
        let level = audio.loudness_lufs;
        self.reset_live_notes();
        let engine = self.engine.as_ref().unwrap();
        engine.pause();
        match engine.preview_samples(request, audio.playback) {
            Ok(()) => {
                self.idea_preview = Some(IdeaPreviewSession {
                    request,
                    source: self.ui.project.id,
                    mode: IdeaPreviewMode::Interpreted,
                    position,
                    playing,
                    harmony: false,
                    bass: false,
                    rhythm: false,
                    mix: false,
                    auto_mix: false,
                    master: false,
                });
                self.ui.reference_comparison = Some(ReferenceComparison {
                    playing: Some((ReferenceSide::Mix, level)),
                    ..comparison
                });
                self.sync_needed = false;
            }
            Err(error) => {
                engine.seek(position);
                if playing {
                    engine.play();
                }
                self.ui.reference_message_text = error;
            }
        }
    }
}
