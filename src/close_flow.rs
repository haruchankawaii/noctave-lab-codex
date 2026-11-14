use super::*;

#[derive(Clone, Copy)]
pub(super) enum CloseChoice {
    Save,
    Discard,
    Cancel,
}

impl App {
    pub(super) fn request_close(&mut self) {
        if self.close_prompt
            || self.close_check_pending
            || self.close_request.is_some()
            || self.closing
        {
            return;
        }
        // Commit the take before asking, so Save includes what was recorded.
        self.stop_recording();
        if let Some(engine) = &self.engine {
            engine.stop();
        }
        self.reset_live_notes();
        self.close_recovery_error = None;
        self.close_check_pending = true;
        self.close_check_started = Some(Instant::now());
        self.advance_close();
    }

    /// Snapshot replies and completed WAV writes are consumed before this check,
    /// so native plug-in edits and the last take are included in the Save choice.
    pub(super) fn resolve_close_check(&mut self) {
        if !self.close_check_pending {
            return;
        }
        self.close_check_pending = false;
        self.close_check_started = None;
        if self.ui.dirty {
            self.close_prompt = true;
        } else {
            self.begin_close();
        }
    }

    pub(super) fn choose_close(&mut self, choice: CloseChoice) {
        match choice {
            CloseChoice::Save => {
                if self.snapshot.is_some() {
                    return;
                }
                self.close_after_save = true;
                self.close_recovery_error = None;
                self.request_save(false);
            }
            CloseChoice::Discard => {
                self.close_after_save = false;
                self.snapshot = None;
                self.after_save = None;
                self.begin_close();
            }
            CloseChoice::Cancel => {
                self.close_check_pending = false;
                self.close_check_started = None;
                self.close_prompt = false;
                self.close_after_save = false;
                self.close_recovery_error = None;
                self.message = "Closing cancelled. Session remains open.".into();
            }
        }
    }

    pub(super) fn begin_close(&mut self) {
        self.cancel_separation();
        self.cancel_transcription();
        self.close_check_pending = false;
        self.close_check_started = None;
        self.close_prompt = false;
        self.close_recovery_error = None;
        self.analysis_jobs.cancel();
        self.harmony_jobs.cancel();
        self.bass_jobs.cancel();
        self.mix_jobs.cancel();
        self.auto_mix_jobs.cancel();
        self.master_jobs.cancel();
        self.ui.set_auto_mix_pending(false);
        self.ui.set_mix_pending(false);
        self.rhythm_jobs.cancel();
        self.rhythm_preview_checkpoint = None;
        self.cache_activity();
        self.cache_runtime.pending_save = None;
        for cancelled in &self.render_cancellations {
            cancelled.store(true, Ordering::Relaxed);
        }
        self.stop_recording();
        self.pending_editors.clear();
        self.midi = None;
        self.reset_live_notes();
        if self.sync_needed {
            self.sync();
        }
        self.close_effect_editors();
        let barrier = self.engine.as_ref().map(|engine| {
            engine.stop();
            for track in &self.ui.project.tracks {
                engine.close_editor(track.id);
            }
            engine.barrier()
        });
        self.close_request = Some(CloseRequest {
            started: Instant::now(),
            barrier,
        });
        self.message = "Closing instrument windows…".into();
    }

    pub(super) fn advance_close(&mut self) {
        if self.close_check_pending
            && self
                .close_check_started
                .is_some_and(|started| started.elapsed() >= Duration::from_secs(3))
        {
            self.close_check_pending = false;
            self.close_check_started = None;
            self.close_prompt = true;
            self.close_recovery_error = Some("The audio worker has not replied. You can wait for Save, choose Don't Save, or Cancel closing.".into());
        }
        if self.close_check_pending && self.snapshot.is_none() {
            if self.sync_needed {
                self.sync();
            }
            if let Some(engine) = &self.engine {
                self.snapshot = Some(SnapshotAction::CloseCheck);
                engine.request_states();
            } else {
                self.resolve_close_check();
            }
        }
        if self
            .close_request
            .as_ref()
            .is_some_and(CloseRequest::complete)
        {
            self.events();
            if self.cache_close_ready()
                || self
                    .close_request
                    .as_ref()
                    .is_some_and(|r| r.started.elapsed() >= Duration::from_secs(4))
            {
                self.closing = true;
            }
        }
    }

    pub(super) fn show_close_recovery_error(&mut self, ctx: &egui::Context) {
        if self.close_check_pending {
            let mut cancel = false;
            let modal = egui::Modal::new(egui::Id::new("close-state-check")).show(ctx, |ui| {
                ui.set_width(360.0);
                ui.heading("Checking session changes…");
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Finalizing the take and reading instrument state.");
                });
                cancel = ui.button("Cancel").clicked();
            });
            if cancel || modal.should_close() {
                self.choose_close(CloseChoice::Cancel);
            }
            return;
        }
        if !self.close_prompt {
            return;
        }
        let mut choice = None;
        let saving =
            self.close_after_save && (self.snapshot.is_some() || self.cache_runtime.locked());
        let modal = egui::Modal::new(egui::Id::new("unsaved-close")).show(ctx, |ui| {
            ui.set_width(420.0);
            ui.heading("Save your changes?");
            ui.add_space(8.0);
            ui.label(format!(
                "“{}” has changes that have not been saved.",
                self.ui.project.name
            ));
            ui.label("Save the session before closing DAW.");
            if let Some(error) = &self.close_recovery_error {
                ui.add_space(8.0);
                ui.colored_label(egui::Color32::from_rgb(247, 129, 142), error);
            }
            ui.add_space(16.0);
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        self.snapshot.is_none() && !self.cache_runtime.locked(),
                        egui::Button::new("Save").min_size(egui::vec2(90.0, 32.0)),
                    )
                    .clicked()
                {
                    choice = Some(CloseChoice::Save);
                }
                if ui
                    .add(egui::Button::new("Don't Save").min_size(egui::vec2(110.0, 32.0)))
                    .clicked()
                {
                    choice = Some(CloseChoice::Discard);
                }
                if ui
                    .add(egui::Button::new("Cancel").min_size(egui::vec2(90.0, 32.0)))
                    .clicked()
                {
                    choice = Some(CloseChoice::Cancel);
                }
            });
            if saving {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Saving instrument state and session…");
                });
            }
        });
        if modal.should_close() {
            choice = Some(CloseChoice::Cancel);
        }
        #[cfg(feature = "ui-screenshot")]
        if let Ok(action) = std::env::var("DAW_TEST_CLOSE_CHOICE") {
            choice = match action.as_str() {
                "save" => Some(CloseChoice::Save),
                "dont-save" => Some(CloseChoice::Discard),
                "cancel" => Some(CloseChoice::Cancel),
                _ => choice,
            };
        }
        if let Some(choice) = choice {
            self.choose_close(choice);
        }
    }
}
