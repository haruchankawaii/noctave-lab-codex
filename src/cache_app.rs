//! Background cache integration. File ownership and hashing stay on workers.
use super::*;

pub(super) struct AutoRender {
    track: Uuid,
    signature: String,
    cancel: Arc<AtomicBool>,
}

#[cfg(test)]
#[path = "cache_app_tests.rs"]
mod tests;

pub(super) struct CacheRuntime {
    pub session: Uuid,
    pub planner: cache::AutoFreezePlanner,
    pub maintenance: bool,
    pub status: String,
    pub open_editors: HashSet<Uuid>,
    pub pending_save: Option<PathBuf>,
    active: Option<AutoRender>,
    epoch: Instant,
    last_poll: Instant,
    last_activity: Instant,
    inspected: bool,
    usage: (u64, usize),
    close_cleanup_started: bool,
    close_cleanup_done: bool,
    retired: Vec<(PathBuf, Uuid, HashSet<PathBuf>)>,
}
impl Default for CacheRuntime {
    fn default() -> Self {
        Self {
            session: Uuid::new_v4(),
            planner: Default::default(),
            maintenance: false,
            status: "Auto-Freeze is opt-in. Original MIDI and instrument state remain editable."
                .into(),
            open_editors: HashSet::new(),
            pending_save: None,
            active: None,
            epoch: Instant::now(),
            last_poll: Instant::now(),
            last_activity: Instant::now(),
            inspected: false,
            usage: (0, 0),
            close_cleanup_started: false,
            close_cleanup_done: false,
            retired: Vec::new(),
        }
    }
}
impl CacheRuntime {
    pub fn now_ms(&self) -> u64 {
        self.epoch.elapsed().as_millis().min(u64::MAX as u128) as u64
    }
    pub fn locked(&self) -> bool {
        self.maintenance || self.pending_save.is_some()
    }
}

pub(super) enum MaintenanceResult {
    Inspected {
        missing: Vec<(Uuid, String)>,
        usage: (u64, usize),
        rejected: usize,
        previous: usize,
    },
    Cleaned(cache::CacheCleanupReport),
    Promoted {
        path: PathBuf,
        project: Uuid,
        updates: Vec<(Uuid, String, cache::OwnedCacheRecord)>,
        usage: (u64, usize),
    },
    Closed,
}
fn usage(store: &cache::CacheStore) -> (u64, usize) {
    (
        store.records().iter().map(|r| r.bytes).sum(),
        store.records().len(),
    )
}

impl App {
    pub(super) fn cache_activity(&mut self) {
        self.cache_runtime.last_activity = Instant::now();
        // Background work never competes with a user action or MIDI input.
        if let Some(active) = &self.cache_runtime.active {
            active.cancel.store(true, Ordering::Relaxed);
        }
    }
    pub(super) fn reset_cache_runtime(&mut self) {
        self.cache_activity();
        let mut next = CacheRuntime {
            retired: std::mem::take(&mut self.cache_runtime.retired),
            ..Default::default()
        };
        // Preserve immutable audio sources from every visited session. Derived
        // session renders may expire only once the application is closing.
        if self.cache_runtime.usage.1 > 0 || !self.freezing.is_empty() {
            next.retired.push((
                self.directory.clone(),
                self.cache_runtime.session,
                self.ui
                    .cache_source_paths_in(&self.directory)
                    .into_iter()
                    .map(|p| {
                        if p.is_absolute() {
                            p
                        } else {
                            self.directory.join(p)
                        }
                    })
                    .collect(),
            ));
        }
        self.cache_runtime = next;
        self.freezing.clear();
    }
    fn cache_busy(&self) -> bool {
        self.composition_recording()
            || self.idea_preview.is_some()
            || self.export_running
            || self.scan_running
            || self.analysis_jobs.pending()
            || self.harmony_jobs.pending()
            || self.bass_jobs.pending()
            || self.mix_jobs.pending()
            || self.auto_mix_jobs.pending()
            || self.master_jobs.pending()
            || self.rhythm_jobs.pending()
            || self.snapshot.is_some()
            || self.cache_runtime.locked()
            || self.audio_restart.is_some()
            || self.close_request.is_some()
            || self.close_prompt
            || self.close_check_pending
            || self.closing
            || !self.live_notes.held.is_empty()
            || self.engine.as_ref().is_some_and(|e| e.status().playing)
    }
    fn auto_track_safe(&self, id: Uuid) -> bool {
        !self.cache_runtime.open_editors.contains(&id)
            && !self.pending_editors.contains_key(&id)
            && self
                .ui
                .project
                .find_track(id)
                .is_some_and(|t| cache::eligible_track(&self.ui.project, t, self.ui.selected_track))
    }
    pub(super) fn tick_cache(&mut self) {
        if let Some(active) = &self.cache_runtime.active {
            let invalid = self.cache_busy()
                && !matches!(self.snapshot, Some(SnapshotAction::AutoFreeze { .. }))
                || !self.auto_track_safe(active.track)
                || self
                    .ui
                    .project
                    .find_track(active.track)
                    .is_none_or(|t| self.ui.project.render_signature(t) != active.signature);
            if invalid {
                active.cancel.store(true, Ordering::Relaxed);
            }
        }
        if self.freezing.is_empty()
            && !self.cache_runtime.maintenance
            && let Some(path) = self.cache_runtime.pending_save.take()
        {
            self.save_now(path);
            return;
        }
        if !self.cache_runtime.inspected && !self.cache_busy() && self.freezing.is_empty() {
            self.inspect_cache();
            return;
        }
        if self.cache_runtime.last_poll.elapsed() < Duration::from_millis(750) {
            return;
        }
        self.cache_runtime.last_poll = Instant::now();
        let now = self.cache_runtime.now_ms();
        self.cache_runtime
            .planner
            .observe(&self.ui.project, self.ui.selected_track, now);
        if self.cache_busy()
            || !self.freezing.is_empty()
            || self.cache_runtime.active.is_some()
            || self.cache_runtime.last_activity.elapsed().as_secs()
                < self.ui.project.cache_settings.idle_seconds as u64
            || self.cache_runtime.usage.0 >= self.ui.project.cache_settings.max_bytes
        {
            return;
        }
        if let Some(id) =
            self.cache_runtime
                .planner
                .next(&self.ui.project, self.ui.selected_track, false, now)
        {
            let signature = self
                .ui
                .project
                .render_signature(self.ui.project.find_track(id).unwrap());
            if !self.auto_track_safe(id) {
                self.cache_runtime.planner.cancelled(id, &signature, now);
                return;
            }
            self.cache_runtime.active = Some(AutoRender {
                track: id,
                signature: signature.clone(),
                cancel: Arc::new(AtomicBool::new(false)),
            });
            if let Some(engine) = &self.engine {
                self.snapshot = Some(SnapshotAction::AutoFreeze {
                    track: id,
                    signature,
                });
                engine.request_states();
            } else {
                self.finish_auto_snapshot(id, &signature);
            }
        }
    }
    pub(super) fn finish_auto_snapshot(&mut self, track: Uuid, signature: &str) {
        let valid = self.cache_runtime.active.as_ref().is_some_and(|a| {
            a.track == track && a.signature == signature && !a.cancel.load(Ordering::Relaxed)
        }) && !self.cache_busy()
            && self.auto_track_safe(track)
            && self
                .ui
                .project
                .find_track(track)
                .is_some_and(|t| self.ui.project.render_signature(t) == signature);
        if valid {
            self.start_cache_render(track, true);
        } else {
            self.cache_runtime
                .planner
                .cancelled(track, signature, self.cache_runtime.now_ms());
            self.cache_runtime.active = None;
        }
    }
    pub(super) fn fail_auto_snapshot(&mut self, track: Uuid, signature: &str, error: &str) {
        if let Some(active) = self.cache_runtime.active.take() {
            active.cancel.store(true, Ordering::Relaxed);
        }
        self.cache_runtime.planner.completed(
            track,
            signature,
            &Err(error.to_owned()),
            self.cache_runtime.now_ms(),
        );
        self.cache_runtime.status =
            format!("State snapshot failed; instrument remains live: {error}");
    }
    pub(super) fn start_cache_render(&mut self, id: Uuid, auto: bool) {
        if !self.freezing.is_empty() || self.cache_runtime.maintenance {
            return;
        }
        let Some(track) = self.ui.project.find_track(id) else {
            return;
        };
        if track.kind != TrackKind::Midi
            || !track.has_instrument()
            || (track.clips.is_empty()
                && !track.external_drum_rack.as_ref().is_some_and(|rack| {
                    rack.enabled
                        && rack.shared_instance
                        && rack.bindings.iter().any(|binding| {
                            noctave_lab::external_drum_rack::owned_pad(
                                &self.ui.project,
                                id,
                                binding,
                            )
                            .is_some_and(|lane| !lane.clips.is_empty())
                        })
                }))
        {
            self.message = "Assign an instrument and create MIDI before freezing this track".into();
            return;
        }
        let signature = self.ui.project.render_signature(track);
        let project_id = self.ui.project.id;
        let mut project = self.ui.project.clone();
        // The cache is before mixer routing; retained buses and detector routes
        // can reference other tracks which are absent from this isolated source.
        project.routing = Default::default();
        let lanes: HashSet<_> = track
            .external_drum_rack
            .as_ref()
            .filter(|rack| rack.enabled && rack.shared_instance)
            .map(|rack| {
                rack.bindings
                    .iter()
                    .filter_map(|binding| {
                        noctave_lab::external_drum_rack::owned_pad(&self.ui.project, id, binding)
                            .map(|lane| lane.id)
                    })
                    .collect()
            })
            .unwrap_or_default();
        project
            .tracks
            .retain(|t| t.id == id || lanes.contains(&t.id));
        project.prune_raw_ideas();
        project.master_gain = 1.0;
        let track = project.find_track_mut(id).unwrap();
        track.render_cache = None;
        track.gain = 1.0;
        track.pan = 0.0;
        track.muted = false;
        track.solo = false;
        let track_name = track.name.clone();
        let dir = self.directory.clone();
        let session = self.cache_runtime.session;
        let storage = if auto {
            project.cache_settings.storage
        } else {
            cache::CacheStorage::Persistent
        };
        let budget = project.cache_settings.max_bytes;
        let rate = self.settings.sample_rate;
        let cancelled = if auto {
            self.cache_runtime.active.as_ref().unwrap().cancel.clone()
        } else {
            Arc::new(AtomicBool::new(false))
        };
        self.render_cancellations
            .retain(|c| Arc::strong_count(c) > 1);
        self.render_cancellations.push(cancelled.clone());
        self.freezing.insert(id);
        self.cache_runtime.planner.mark_rendering(id, &signature);
        self.cache_runtime.status = format!("Rendering {track_name} before track/master effects…");
        self.message = self.cache_runtime.status.clone();
        let (tx, rx) = mpsc::channel();
        self.jobs.push(rx);
        std::thread::spawn(move || {
            let mut record = None;
            let mut used = (0, 0);
            let result = (|| {
                let mut store = cache::CacheStore::open(&dir, session)?;
                used = usage(&store);
                if used.0 >= budget {
                    return Err(
                        "Cache budget reached. Clean unused cache or raise the budget.".into(),
                    );
                }
                if cancelled.load(Ordering::Relaxed) {
                    return Err("Background render cancelled".into());
                }
                let allocation = store.allocate(storage)?;
                let rendered = audio::render_track_cache_with_cancel(
                    &project,
                    &dir,
                    &allocation.path,
                    rate,
                    &cancelled,
                )
                .and_then(|_| model::load_wave(&allocation.path))
                .map(|wave| {
                    project
                        .tempo_timeline()
                        .beat_at_seconds(wave.duration_seconds())
                });
                let length = match rendered {
                    Ok(length) if !cancelled.load(Ordering::Relaxed) => length,
                    other => {
                        store.discard(&allocation)?;
                        return other.and(Err("Background render cancelled".into()));
                    }
                };
                let bytes = std::fs::metadata(&allocation.path)
                    .map_err(|e| e.to_string())?
                    .len();
                if used.0.saturating_add(bytes) > budget {
                    store.discard(&allocation)?;
                    return Err(
                        "Rendered file exceeds the cache budget; original instrument remains live."
                            .into(),
                    );
                }
                match store.register(&allocation, &signature) {
                    Ok(owned) => record = Some(owned),
                    Err(error) => {
                        let _ = store.discard(&allocation);
                        return Err(error);
                    }
                }
                used = usage(&store);
                Ok(length)
            })();
            let _ = tx.send(JobResult::Freeze {
                session,
                project: project_id,
                track: id,
                signature,
                auto,
                cancelled: cancelled.load(Ordering::Relaxed),
                record,
                usage: used,
                result,
            });
        });
    }
    #[allow(clippy::too_many_arguments)]
    pub(super) fn finish_cache_render(
        &mut self,
        session: Uuid,
        project: Uuid,
        track: Uuid,
        signature: String,
        auto: bool,
        cancelled: bool,
        record: Option<cache::OwnedCacheRecord>,
        used: (u64, usize),
        result: Result<f64, String>,
    ) {
        if session != self.cache_runtime.session {
            return;
        }
        self.freezing.remove(&track);
        self.cache_runtime.usage = used;
        if auto {
            self.cache_runtime.active = None;
            if cancelled {
                self.cache_runtime.planner.cancelled(
                    track,
                    &signature,
                    self.cache_runtime.now_ms(),
                );
            } else {
                self.cache_runtime.planner.completed(
                    track,
                    &signature,
                    &result.as_ref().map(|_| ()).map_err(Clone::clone),
                    self.cache_runtime.now_ms(),
                );
            }
        }
        let safe = project == self.ui.project.id
            && !self.closing
            && self.close_request.is_none()
            && self
                .ui
                .project
                .find_track(track)
                .is_some_and(|t| self.ui.project.render_signature(t) == signature)
            && (!auto || !cancelled && self.auto_track_safe(track) && !self.cache_busy());
        match (result, record) {
            (Ok(length_beats), Some(record)) if safe => {
                if !auto {
                    self.ui.checkpoint();
                }
                if let Some(target) = self.ui.project.find_track_mut(track) {
                    target.render_cache = Some(TrackRenderCache {
                        path: record.path.to_string_lossy().into_owned(),
                        signature,
                        length_beats,
                        storage: record.storage,
                    });
                }
                // Auto cache is derived runtime state, not an editorial Undo step.
                if !auto {
                    self.ui.project_changed();
                }
                self.sync_needed = true;
                self.cache_runtime.status =
                    "Cached playback ready; MIDI and instrument state preserved.".into();
                if !auto {
                    self.message = self.cache_runtime.status.clone();
                }
            }
            (Err(error), _) if !cancelled => {
                self.cache_runtime.status = error.clone();
                if !auto {
                    self.message = error;
                }
            }
            _ => {
                self.cache_runtime.status =
                    "Render cancelled or source changed; instrument remains live.".into()
            }
        }
    }
    fn maintenance_worker(
        &mut self,
        task: impl FnOnce() -> Result<MaintenanceResult, String> + Send + 'static,
    ) {
        self.cache_runtime.maintenance = true;
        let session = self.cache_runtime.session;
        let (tx, rx) = mpsc::channel();
        self.jobs.push(rx);
        std::thread::spawn(move || {
            let _ = tx.send(JobResult::CacheMaintenance {
                session,
                result: task(),
            });
        });
    }
    fn inspect_cache(&mut self) {
        self.cache_runtime.inspected = true;
        let dir = self.directory.clone();
        let session = self.cache_runtime.session;
        let refs: Vec<_> = self
            .ui
            .project
            .tracks
            .iter()
            .filter_map(|t| t.render_cache.as_ref().map(|c| (t.id, c.path.clone())))
            .collect();
        self.cache_runtime.status = "Checking generated cache ownership and recovery…".into();
        self.maintenance_worker(move || {
            let store = if dir.join(".noctave-cache").exists() {
                Some(cache::CacheStore::open(&dir, session)?)
            } else {
                None
            };
            let valid: HashSet<_> = store
                .as_ref()
                .map(|s| s.records().iter().map(|r| r.path.clone()).collect())
                .unwrap_or_default();
            let missing = refs
                .into_iter()
                .filter(|(_, p)| {
                    let path = Project::resolve_audio_path(p, &dir);
                    !path.is_file()
                        || store.as_ref().is_some_and(|s| {
                            std::fs::canonicalize(&path)
                                .is_ok_and(|p| p.starts_with(s.root()) && !valid.contains(&p))
                        })
                })
                .collect();
            Ok(MaintenanceResult::Inspected {
                missing,
                usage: store.as_ref().map_or((0, 0), usage),
                rejected: store.as_ref().map_or(0, |s| s.recovery().rejected_records),
                previous: store
                    .as_ref()
                    .map_or(0, |s| s.recovery().previous_sessions.len()),
            })
        });
    }
    pub(super) fn clean_cache(&mut self) {
        if self.cache_busy() || !self.freezing.is_empty() {
            self.message = "Stop playback, recording and renders before cache cleanup".into();
            return;
        }
        let dir = self.directory.clone();
        let session = self.cache_runtime.session;
        let protected = self
            .ui
            .cache_protected_paths_in(&self.directory)
            .into_iter()
            .map(|p| if p.is_absolute() { p } else { dir.join(p) })
            .collect();
        self.cache_runtime.status =
            "Removing verified unused caches; project, Undo/Redo and clipboard stay protected…"
                .into();
        self.maintenance_worker(move || {
            let mut store = cache::CacheStore::open(&dir, session)?;
            store.trim(&protected, 0).map(MaintenanceResult::Cleaned)
        });
    }
    /// Returns true if saving is deferred. A saved session never references an expiring cache.
    pub(super) fn promote_session_caches(&mut self, path: PathBuf) -> bool {
        if !self.freezing.is_empty() {
            self.cache_activity();
            self.cache_runtime.pending_save = Some(path);
            return true;
        }
        let refs: Vec<_> = self
            .ui
            .project
            .tracks
            .iter()
            .filter_map(|t| {
                t.render_cache
                    .as_ref()
                    .filter(|c| {
                        c.storage == cache::CacheStorage::Session
                            && c.signature == self.ui.project.render_signature(t)
                    })
                    .map(|c| (t.id, c.path.clone()))
            })
            .collect();
        if refs.is_empty() {
            return false;
        }
        let dir = self.directory.clone();
        let session = self.cache_runtime.session;
        let project = self.ui.project.id;
        self.cache_runtime.status =
            "Promoting session caches to persistent storage before Save…".into();
        self.maintenance_worker(move || {
            let mut store = cache::CacheStore::open(&dir, session)?;
            let mut updates = Vec::new();
            for (id, original) in refs {
                let owned = store.promote(&Project::resolve_audio_path(&original, &dir))?;
                updates.push((id, original, owned));
            }
            Ok(MaintenanceResult::Promoted {
                path,
                project,
                updates,
                usage: usage(&store),
            })
        });
        true
    }
    pub(super) fn finish_cache_maintenance(
        &mut self,
        session: Uuid,
        result: Result<MaintenanceResult, String>,
    ) {
        if session != self.cache_runtime.session {
            return;
        }
        self.cache_runtime.maintenance = false;
        match result {
            Ok(MaintenanceResult::Inspected {
                missing,
                usage,
                rejected,
                previous,
            }) => {
                for (id, path) in missing {
                    if let Some(t) = self.ui.project.find_track_mut(id)
                        && t.render_cache.as_ref().is_some_and(|c| c.path == path)
                    {
                        t.render_cache = None;
                        self.sync_needed = true;
                    }
                }
                self.cache_runtime.usage = usage;
                self.cache_runtime.status = format!(
                    "Recovery checked. {previous} previous sessions retained; {rejected} invalid records quarantined."
                );
            }
            Ok(MaintenanceResult::Cleaned(report)) => {
                self.cache_runtime.usage = (
                    report.total_bytes,
                    self.cache_runtime
                        .usage
                        .1
                        .saturating_sub(report.removed_paths.len()),
                );
                self.cache_runtime.status = format!(
                    "Removed {} unused files ({:.1} MiB). Referenced caches retained.",
                    report.removed_paths.len(),
                    report.freed_bytes as f64 / 1048576.0
                );
            }
            Ok(MaintenanceResult::Promoted {
                path,
                project,
                updates,
                usage,
            }) => {
                if project != self.ui.project.id {
                    return;
                }
                for (id, original, record) in updates {
                    if let Some(t) = self.ui.project.find_track_mut(id)
                        && let Some(c) = &mut t.render_cache
                        && c.path == original
                        && c.signature == record.signature
                    {
                        c.path = record.path.to_string_lossy().into_owned();
                        c.storage = cache::CacheStorage::Persistent;
                    }
                }
                self.cache_runtime.usage = usage;
                self.save_direct(path);
            }
            Ok(MaintenanceResult::Closed) => self.cache_runtime.close_cleanup_done = true,
            Err(error) => {
                self.cache_runtime.status = error.clone();
                self.message = error.clone();
                if self.close_after_save {
                    self.close_after_save = false;
                    self.close_recovery_error = Some(error);
                    self.after_save = None;
                }
                if self.cache_runtime.close_cleanup_started {
                    self.cache_runtime.close_cleanup_done = true;
                }
            }
        }
    }
    pub(super) fn cache_close_ready(&mut self) -> bool {
        if self.cache_runtime.close_cleanup_done {
            return true;
        }
        if self.cache_runtime.maintenance || !self.freezing.is_empty() {
            return false;
        }
        if self.cache_runtime.usage.1 == 0 && self.cache_runtime.retired.is_empty() {
            self.cache_runtime.close_cleanup_done = true;
            return true;
        }
        if !self.cache_runtime.close_cleanup_started {
            self.cache_runtime.close_cleanup_started = true;
            let dir = self.directory.clone();
            let session = self.cache_runtime.session;
            let mut protected: HashSet<_> = self
                .ui
                .cache_source_paths_in(&self.directory)
                .into_iter()
                .map(|p| if p.is_absolute() { p } else { dir.join(p) })
                .collect();
            let retired = std::mem::take(&mut self.cache_runtime.retired);
            for (_, _, paths) in &retired {
                protected.extend(paths.iter().cloned());
            }
            self.maintenance_worker(move || {
                if dir.join(".noctave-cache").exists() {
                    cache::CacheStore::open(&dir, session)?.cleanup_session(&protected)?;
                }
                for (old_dir, old_session, _) in retired {
                    if old_dir.join(".noctave-cache").exists() {
                        cache::CacheStore::open(&old_dir, old_session)?
                            .cleanup_session(&protected)?;
                    }
                }
                Ok(MaintenanceResult::Closed)
            });
        }
        false
    }
    pub(super) fn cache_status(&self) -> noctave_lab::ui::UiCacheStatus {
        noctave_lab::ui::UiCacheStatus {
            status: self.cache_runtime.status.clone(),
            used_bytes: self.cache_runtime.usage.0,
            file_count: self.cache_runtime.usage.1,
            states: self
                .ui
                .project
                .tracks
                .iter()
                .filter(|t| t.kind == TrackKind::Midi)
                .map(|t| {
                    let state = if self.freezing.contains(&t.id) {
                        "Rendering".into()
                    } else if self.cache_runtime.open_editors.contains(&t.id) {
                        "Live · instrument editor".into()
                    } else if let Some(error) = self.cache_runtime.planner.error(t.id) {
                        format!("Failed · {error}")
                    } else {
                        self.cache_runtime.planner.state(t.id).name().into()
                    };
                    (t.id, state)
                })
                .collect(),
        }
    }
}
