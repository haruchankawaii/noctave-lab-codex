use super::*;
use noctave_lab::audio_warp::{PreparedWarp, WarpMarker, WarpRequest};

impl App {
    pub(super) fn fit_audio_tempo(
        &mut self,
        clip: Uuid,
        target_beats: f64,
        markers: Vec<WarpMarker>,
    ) {
        if self.mix_busy() || self.mix_jobs.pending() {
            self.ui.tempo_fit_message =
                "Finish recording or the active render before fitting audio".into();
            return;
        }
        let fit = match WarpRequest::with_markers(&self.ui.project, clip, target_beats, markers) {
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

    pub(super) fn snap_warp_marker(&mut self, clip: Uuid, marker: usize) {
        let Some(draft) = self
            .ui
            .tempo_fit_dialog
            .as_mut()
            .filter(|draft| draft.clip == clip && draft.snap_request.is_none())
        else {
            return;
        };
        let Some(point) = draft.markers.get(marker) else {
            return;
        };
        let seconds = point.source_seconds;
        let request = Uuid::new_v4();
        draft.snap_request = Some(request);
        self.ui.tempo_fit_message.clear();
        let project = self.ui.project.clone();
        let directory = self.directory.clone();
        let (tx, rx) = mpsc::channel();
        self.jobs.push(rx);
        std::thread::spawn(move || {
            let result = noctave_lab::audio_warp::snap_marker(&project, &directory, clip, seconds);
            let _ = tx.send(JobResult::WarpSnap {
                request,
                marker,
                result,
            });
        });
    }

    pub(super) fn finish_warp_snap(
        &mut self,
        request: Uuid,
        marker: usize,
        result: Result<f64, String>,
    ) {
        let Some(draft) = self
            .ui
            .tempo_fit_dialog
            .as_mut()
            .filter(|draft| draft.snap_request == Some(request))
        else {
            return;
        };
        draft.snap_request = None;
        match result {
            Ok(seconds) if marker < draft.markers.len() => {
                draft.markers[marker].source_seconds = seconds;
                self.ui.tempo_fit_message = format!("Marker snapped to {seconds:.3} s");
            }
            Ok(_) => {}
            Err(error) => self.ui.tempo_fit_message = error,
        }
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
