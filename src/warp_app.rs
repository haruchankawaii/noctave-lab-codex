use super::*;
use noctave_lab::audio_warp::{PreparedWarp, WarpRequest};

impl App {
    pub(super) fn fit_audio_tempo(&mut self, clip: Uuid, target_beats: f64) {
        if self.mix_busy() || self.mix_jobs.pending() {
            self.ui.tempo_fit_message =
                "Finish recording or the active render before fitting audio".into();
            return;
        }
        let fit = match WarpRequest::new(&self.ui.project, clip, target_beats) {
            Ok(fit) => fit,
            Err(error) => {
                self.ui.tempo_fit_message = error;
                return;
            }
        };
        let (request, cancelled) = self.tempo_fit_jobs.start();
        self.ui.tempo_fit_pending = true;
        self.ui.tempo_fit_message.clear();
        let directory = self.directory.clone();
        let (tx, rx) = mpsc::channel();
        self.jobs.push(rx);
        std::thread::spawn(move || {
            let result = fit.prepare(&directory, &cancelled);
            let _ = tx.send(JobResult::TempoFitReady {
                request,
                directory,
                result,
            });
        });
    }

    pub(super) fn cancel_audio_tempo_fit(&mut self) {
        self.tempo_fit_jobs.cancel();
        self.ui.tempo_fit_pending = false;
    }

    pub(super) fn finish_audio_tempo_fit(
        &mut self,
        request: Uuid,
        directory: &Path,
        result: Result<PreparedWarp, String>,
    ) {
        if !self.tempo_fit_jobs.finish(request) || !self.ui.tempo_fit_pending {
            return;
        }
        self.ui.tempo_fit_pending = false;
        if directory != self.directory || self.composition_recording() || self.closing {
            self.ui.tempo_fit_message = "The session changed. Fit the current clip again.".into();
            return;
        }
        let mut candidate = self.ui.project.clone();
        match result.and_then(|warp| warp.apply(&mut candidate)) {
            Ok(()) => {
                self.stop_idea_preview(true);
                self.ui.checkpoint();
                self.ui.project = candidate;
                self.ui.project_changed();
                self.sync_needed = true;
                self.ui.tempo_fit_dialog = None;
                self.message =
                    "Audio fitted to the target beats. Undo restores the previous clip.".into();
            }
            Err(error) => self.ui.tempo_fit_message = error,
        }
    }
}
