//! Idle render planning and a private, manifest-owned cache store.
//!
//! Scheduling is pure and deterministic. Store operations belong on the worker
//! thread. Cleanup removes only allocated artifacts whose bytes match ownership.
use crate::model::{ClipContent, Project, RegionCacheKind, Track, TrackKind};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use uuid::Uuid;

pub const MIN_CACHE_BYTES: u64 = 16 * 1024 * 1024;
pub const MAX_CACHE_BYTES: u64 = 16 * 1024 * 1024 * 1024;
const MANIFEST_VERSION: u32 = 1;
const MAX_MANIFEST_BYTES: u64 = 8 * 1024 * 1024;
const MAX_RECORDS: usize = 20_000;
const RETRY_COOLDOWN_MS: u64 = 30_000;
const CACHE_DIRECTORY: &str = ".noctave-cache";
const MANIFEST_FILE: &str = "manifest.json";
const OWNER_FILE: &str = "owner.json";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CacheStorage {
    Persistent,
    #[default]
    Session,
}

impl CacheStorage {
    pub const ALL: [Self; 2] = [Self::Session, Self::Persistent];

    pub fn name(self) -> &'static str {
        match self {
            Self::Persistent => "Persistent",
            Self::Session => "This session",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CacheGranularity {
    #[default]
    Track,
    Section,
    Clip,
}

impl CacheGranularity {
    pub const ALL: [Self; 3] = [Self::Track, Self::Section, Self::Clip];

    pub fn name(self) -> &'static str {
        match self {
            Self::Track => "Track",
            Self::Section => "Section",
            Self::Clip => "Clip",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CacheSettings {
    pub enabled: bool,
    pub idle_seconds: u32,
    pub max_bytes: u64,
    pub storage: CacheStorage,
    pub skip_selected: bool,
    pub granularity: CacheGranularity,
}

impl Default for CacheSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            idle_seconds: 15,
            max_bytes: 512 * 1024 * 1024,
            storage: CacheStorage::Session,
            skip_selected: true,
            granularity: CacheGranularity::Track,
        }
    }
}

impl CacheSettings {
    pub fn validate(&self) -> Result<(), String> {
        if !(5..=600).contains(&self.idle_seconds) {
            return Err("Auto-Freeze idle time must be between 5 and 600 seconds".into());
        }
        if !(MIN_CACHE_BYTES..=MAX_CACHE_BYTES).contains(&self.max_bytes) {
            return Err("Auto-Freeze budget must be between 16 MiB and 16 GiB".into());
        }
        Ok(())
    }
}

fn track_eligible_base(project: &Project, track: &Track, selected: Option<Uuid>) -> bool {
    project.cache_settings.enabled
        && track.kind == TrackKind::Midi
        && track.has_instrument()
        && !project.routing.has_instrument_outputs(track.id)
        && !track
            .external_drum_rack
            .as_ref()
            .is_some_and(|rack| rack.enabled && !rack.shared_instance)
        && track.auto_freeze_allowed
        && !track.armed
        && !track.monitor
        && (!project.cache_settings.skip_selected || selected != Some(track.id))
}

fn clip_has_playable_midi(clip: &crate::model::Clip) -> bool {
    let ClipContent::Midi { notes } = &clip.content else {
        return false;
    };
    let start = clip.source_offset_beats;
    let end = start + clip.length_beats;
    notes.iter().any(|note| {
        note.velocity > 0.0
            && note.velocity.is_finite()
            && note.start_beat.is_finite()
            && note.length_beats.is_finite()
            && note.length_beats > 0.0
            && (note.start_beat + note.length_beats).min(end) > note.start_beat.max(start)
    })
}

/// Candidate sub-track region (Clip or Section) for incremental background freeze.
#[derive(Clone, Debug, PartialEq)]
pub struct RegionCandidate {
    pub track_id: Uuid,
    pub kind: RegionCacheKind,
    pub region_id: Uuid,
    pub start_beat: f64,
    pub end_beat: f64,
    pub signature: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum AutoFreezeJob {
    Track {
        track_id: Uuid,
        signature: String,
    },
    Region(RegionCandidate),
}

impl AutoFreezeJob {
    pub fn track_id(&self) -> Uuid {
        match self {
            Self::Track { track_id, .. } => *track_id,
            Self::Region(c) => c.track_id,
        }
    }

    pub fn signature(&self) -> &str {
        match self {
            Self::Track { signature, .. } => signature,
            Self::Region(c) => &c.signature,
        }
    }
}

/// Lists all freezeable regions for `track` according to `project.cache_settings.granularity`.
/// When `Section` is chosen but no sections exist yet, gracefully falls back to `Clip`.
pub fn track_region_targets(project: &Project, track: &Track) -> Vec<RegionCandidate> {
    if track.kind != TrackKind::Midi || !track.has_instrument() {
        return Vec::new();
    }
    let use_sections = project.cache_settings.granularity == CacheGranularity::Section
        && !project.sections.is_empty();
    if use_sections {
        let mut sections = project.sections.clone();
        sections.sort_by(|a, b| a.start_beat.total_cmp(&b.start_beat));
        let mut out = Vec::new();
        for sec in sections {
            let sec_start = sec.start_beat.max(0.0);
            let sec_end = sec.start_beat + sec.length_beats;
            let has_notes = if Project::section_midi_clip(track, sec.id, sec_start, sec_end).is_some()
            {
                true
            } else {
                track.external_drum_rack.as_ref().is_some_and(|rack| {
                    rack.enabled
                        && rack.shared_instance
                        && rack.bindings.iter().any(|b| {
                            crate::external_drum_rack::owned_pad(project, track.id, b).is_some_and(
                                |pad| {
                                    Project::section_midi_clip(pad, sec.id, sec_start, sec_end)
                                        .is_some()
                                },
                            )
                        })
                })
            };
            if has_notes {
                let signature = project.region_render_signature(
                    track,
                    RegionCacheKind::Section,
                    sec.id,
                    sec_start,
                    sec_end,
                );
                out.push(RegionCandidate {
                    track_id: track.id,
                    kind: RegionCacheKind::Section,
                    region_id: sec.id,
                    start_beat: sec_start,
                    end_beat: sec_end,
                    signature,
                });
            }
        }
        return out;
    }
    let mut clips: Vec<&crate::model::Clip> =
        track.clips.iter().filter(|c| clip_has_playable_midi(c)).collect();
    clips.sort_by(|a, b| a.start_beat.total_cmp(&b.start_beat).then(a.id.cmp(&b.id)));
    clips
        .into_iter()
        .map(|clip| {
            let signature = project.region_render_signature(
                track,
                RegionCacheKind::Clip,
                clip.id,
                clip.start_beat,
                clip.end_beat(),
            );
            RegionCandidate {
                track_id: track.id,
                kind: RegionCacheKind::Clip,
                region_id: clip.id,
                start_beat: clip.start_beat,
                end_beat: clip.end_beat(),
                signature,
            }
        })
        .collect()
}

pub fn region_is_cached(project: &Project, track: &Track, candidate: &RegionCandidate) -> bool {
    if track
        .render_cache
        .as_ref()
        .is_some_and(|c| c.signature == project.render_signature(track))
    {
        return true;
    }
    track.region_caches.iter().any(|rc| {
        rc.kind == candidate.kind
            && rc.region_id == candidate.region_id
            && rc.signature == candidate.signature
    })
}

/// A native instrument or plugin reference assigns a source. The caller checks
/// runtime availability and live input before dispatching work.
pub fn eligible_track(project: &Project, track: &Track, selected: Option<Uuid>) -> bool {
    track_eligible_base(project, track, selected)
        && !track
            .render_cache
            .as_ref()
            .is_some_and(|cache| cache.signature == project.render_signature(track))
        && track.clips.iter().any(clip_has_playable_midi)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RenderState {
    #[default]
    Live,
    Dirty,
    Waiting,
    Queued,
    Rendering,
    Cached,
    Failed,
}

impl RenderState {
    pub fn name(self) -> &'static str {
        match self {
            Self::Live => "Live",
            Self::Dirty => "Dirty",
            Self::Waiting => "Waiting",
            Self::Queued => "Queued",
            Self::Rendering => "Rendering",
            Self::Cached => "Cached",
            Self::Failed => "Failed",
        }
    }
}

#[derive(Debug)]
struct Observation {
    signature: String,
    stable_since_ms: u64,
    eligible: bool,
    state: RenderState,
    failure: Option<(String, u64)>,
}

#[derive(Debug, Default)]
pub struct AutoFreezePlanner {
    observations: HashMap<Uuid, Observation>,
    pending: Option<Uuid>,
    region_observations: HashMap<(Uuid, Uuid), Observation>,
    pending_job: Option<AutoFreezeJob>,
    region_summaries: HashMap<Uuid, (usize, usize)>,
}

impl AutoFreezePlanner {
    pub fn observe(&mut self, project: &Project, selected: Option<Uuid>, now_ms: u64) {
        self.observations
            .retain(|id, _| project.tracks.iter().any(|track| track.id == *id));
        if project.cache_settings.granularity == CacheGranularity::Track {
            self.region_observations.clear();
            self.region_summaries.clear();
            // Keep the outstanding worker serialized even if its track is removed.
            for track in &project.tracks {
                let signature = project.render_signature(track);
                let observation = self
                    .observations
                    .entry(track.id)
                    .or_insert_with(|| Observation {
                        signature: signature.clone(),
                        stable_since_ms: now_ms,
                        eligible: false,
                        state: RenderState::Live,
                        failure: None,
                    });
                if observation.signature != signature {
                    observation.signature = signature;
                    observation.stable_since_ms = now_ms;
                    observation.failure = None;
                    observation.state = RenderState::Dirty;
                }
                let cached = track
                    .render_cache
                    .as_ref()
                    .is_some_and(|cache| cache.signature == observation.signature);
                let eligible = eligible_track(project, track, selected);
                if eligible && !observation.eligible {
                    observation.stable_since_ms = now_ms;
                }
                observation.eligible = eligible;
                if cached {
                    observation.state = RenderState::Cached;
                } else if self.pending == Some(track.id)
                    && matches!(
                        observation.state,
                        RenderState::Queued | RenderState::Rendering
                    )
                {
                    // Keep the queued/rendering state until the worker reports.
                } else if !eligible {
                    observation.state = if track.render_cache.is_some() {
                        RenderState::Dirty
                    } else {
                        RenderState::Live
                    };
                    // Selection/arming/monitoring changes require a fresh idle
                    // interval after the track becomes safe to render again.
                    observation.stable_since_ms = now_ms;
                } else if observation.failure.is_some() {
                    observation.state = RenderState::Failed;
                } else if track.render_cache.is_some()
                    && now_ms.saturating_sub(observation.stable_since_ms)
                        < u64::from(project.cache_settings.idle_seconds) * 1_000
                {
                    observation.state = RenderState::Dirty;
                } else {
                    observation.state = RenderState::Waiting;
                }
            }
            return;
        }

        let mut active_region_keys = HashSet::new();
        self.region_summaries.clear();
        for track in &project.tracks {
            let track_sig = project.render_signature(track);
            let targets = track_region_targets(project, track);
            let track_safe = track_eligible_base(project, track, selected);
            let mut cached_count = 0usize;
            let mut any_failed: Option<(String, u64)> = None;
            let mut any_queued_or_rendering: Option<RenderState> = None;
            for target in &targets {
                let key = (track.id, target.region_id);
                active_region_keys.insert(key);
                let entry = self
                    .region_observations
                    .entry(key)
                    .or_insert_with(|| Observation {
                        signature: target.signature.clone(),
                        stable_since_ms: now_ms,
                        eligible: false,
                        state: RenderState::Live,
                        failure: None,
                    });
                if entry.signature != target.signature {
                    entry.signature = target.signature.clone();
                    entry.stable_since_ms = now_ms;
                    entry.failure = None;
                    entry.state = RenderState::Dirty;
                }
                let cached = region_is_cached(project, track, target);
                if cached {
                    cached_count += 1;
                }
                let reg_eligible = track_safe && !cached;
                if reg_eligible && !entry.eligible {
                    entry.stable_since_ms = now_ms;
                }
                entry.eligible = reg_eligible;
                let is_pending_this = matches!(
                    &self.pending_job,
                    Some(AutoFreezeJob::Region(cand))
                        if cand.track_id == track.id
                            && cand.region_id == target.region_id
                            && cand.signature == target.signature
                );
                if cached {
                    entry.state = RenderState::Cached;
                } else if is_pending_this
                    && matches!(entry.state, RenderState::Queued | RenderState::Rendering)
                {
                    any_queued_or_rendering = Some(entry.state);
                } else if !reg_eligible {
                    entry.state = if !track.region_caches.is_empty() {
                        RenderState::Dirty
                    } else {
                        RenderState::Live
                    };
                    entry.stable_since_ms = now_ms;
                } else if let Some(failure) = &entry.failure {
                    entry.state = RenderState::Failed;
                    if any_failed.is_none() {
                        any_failed = Some(failure.clone());
                    }
                } else if now_ms.saturating_sub(entry.stable_since_ms)
                    < u64::from(project.cache_settings.idle_seconds) * 1_000
                {
                    entry.state = RenderState::Dirty;
                } else {
                    entry.state = RenderState::Waiting;
                }
            }
            if !targets.is_empty() {
                self.region_summaries
                    .insert(track.id, (cached_count, targets.len()));
            }
            let summary_state = if !targets.is_empty() && cached_count == targets.len() {
                RenderState::Cached
            } else if let Some(state) = any_queued_or_rendering {
                state
            } else if !track_safe || targets.is_empty() {
                if track.render_cache.is_some() || !track.region_caches.is_empty() {
                    RenderState::Dirty
                } else {
                    RenderState::Live
                }
            } else if any_failed.is_some() && cached_count == 0 {
                RenderState::Failed
            } else {
                RenderState::Waiting
            };
            let obs = self
                .observations
                .entry(track.id)
                .or_insert_with(|| Observation {
                    signature: track_sig.clone(),
                    stable_since_ms: now_ms,
                    eligible: track_safe,
                    state: summary_state,
                    failure: any_failed.clone(),
                });
            obs.signature = track_sig;
            obs.eligible = track_safe && cached_count < targets.len();
            obs.state = summary_state;
            obs.failure = any_failed;
        }
        self.region_observations
            .retain(|k, _| active_region_keys.contains(k));
    }

    /// Returns one pending candidate. `busy` covers recording, export,
    /// generation, held notes and the caller's worker availability.
    pub fn next(
        &mut self,
        project: &Project,
        selected: Option<Uuid>,
        busy: bool,
        now_ms: u64,
    ) -> Option<Uuid> {
        self.observe(project, selected, now_ms);
        if busy || self.pending.is_some() || project.cache_settings.validate().is_err() {
            return None;
        }
        let idle_ms = u64::from(project.cache_settings.idle_seconds) * 1_000;
        let candidate = project.tracks.iter().find(|track| {
            eligible_track(project, track, selected)
                && self.observations.get(&track.id).is_some_and(|observation| {
                    observation.failure.is_none()
                        && now_ms.saturating_sub(observation.stable_since_ms) >= idle_ms
                })
        })?;
        self.observations.get_mut(&candidate.id)?.state = RenderState::Queued;
        self.pending = Some(candidate.id);
        Some(candidate.id)
    }

    /// Selects the next Track, Section, or Clip freeze job according to `cache_settings.granularity`.
    pub fn next_job(
        &mut self,
        project: &Project,
        selected: Option<Uuid>,
        busy: bool,
        now_ms: u64,
    ) -> Option<AutoFreezeJob> {
        if project.cache_settings.granularity == CacheGranularity::Track {
            let track_id = self.next(project, selected, busy, now_ms)?;
            let signature = project.render_signature(project.find_track(track_id)?);
            let job = AutoFreezeJob::Track {
                track_id,
                signature,
            };
            self.pending_job = Some(job.clone());
            return Some(job);
        }
        self.observe(project, selected, now_ms);
        if busy
            || self.pending.is_some()
            || self.pending_job.is_some()
            || project.cache_settings.validate().is_err()
        {
            return None;
        }
        let idle_ms = u64::from(project.cache_settings.idle_seconds) * 1_000;
        for track in &project.tracks {
            if !track_eligible_base(project, track, selected) {
                continue;
            }
            for cand in track_region_targets(project, track) {
                if region_is_cached(project, track, &cand) {
                    continue;
                }
                let ready = self
                    .region_observations
                    .get(&(track.id, cand.region_id))
                    .is_some_and(|obs| {
                        obs.failure.is_none()
                            && now_ms.saturating_sub(obs.stable_since_ms) >= idle_ms
                    });
                if ready {
                    if let Some(obs) = self.region_observations.get_mut(&(track.id, cand.region_id))
                    {
                        obs.state = RenderState::Queued;
                    }
                    if let Some(t_obs) = self.observations.get_mut(&track.id) {
                        t_obs.state = RenderState::Queued;
                    }
                    let job = AutoFreezeJob::Region(cand);
                    self.pending = Some(track.id);
                    self.pending_job = Some(job.clone());
                    return Some(job);
                }
            }
        }
        None
    }

    pub fn mark_rendering(&mut self, track: Uuid, signature: &str) {
        if self.pending == Some(track)
            && let Some(observation) = self.observations.get_mut(&track)
            && observation.signature == signature
        {
            observation.state = RenderState::Rendering;
        }
    }

    pub fn mark_rendering_job(&mut self, job: &AutoFreezeJob) {
        match job {
            AutoFreezeJob::Track {
                track_id,
                signature,
            } => self.mark_rendering(*track_id, signature),
            AutoFreezeJob::Region(cand) => {
                if let Some(obs) = self
                    .region_observations
                    .get_mut(&(cand.track_id, cand.region_id))
                    && obs.signature == cand.signature
                {
                    obs.state = RenderState::Rendering;
                }
                if self.pending == Some(cand.track_id)
                    && let Some(t_obs) = self.observations.get_mut(&cand.track_id)
                {
                    t_obs.state = RenderState::Rendering;
                }
            }
        }
    }

    pub fn completed(
        &mut self,
        track: Uuid,
        signature: &str,
        result: &Result<(), String>,
        now_ms: u64,
    ) {
        if self.pending == Some(track) {
            self.pending = None;
            self.pending_job = None;
        }
        if let Some(observation) = self.observations.get_mut(&track)
            && observation.signature == signature
        {
            match result {
                Ok(()) => {
                    observation.failure = None;
                    observation.state = RenderState::Cached;
                }
                Err(error) => {
                    observation.failure = Some((error.clone(), now_ms));
                    observation.state = RenderState::Failed;
                }
            }
        }
    }

    pub fn completed_job(&mut self, job: &AutoFreezeJob, result: &Result<(), String>, now_ms: u64) {
        match job {
            AutoFreezeJob::Track {
                track_id,
                signature,
            } => self.completed(*track_id, signature, result, now_ms),
            AutoFreezeJob::Region(cand) => {
                if self.pending == Some(cand.track_id) {
                    self.pending = None;
                    self.pending_job = None;
                }
                if let Some(obs) = self
                    .region_observations
                    .get_mut(&(cand.track_id, cand.region_id))
                    && obs.signature == cand.signature
                {
                    match result {
                        Ok(()) => {
                            obs.failure = None;
                            obs.state = RenderState::Cached;
                        }
                        Err(error) => {
                            obs.failure = Some((error.clone(), now_ms));
                            obs.state = RenderState::Failed;
                        }
                    }
                }
            }
        }
    }

    /// A canceled safe-work request is not a plugin failure. Wait for a fresh
    /// idle interval before retrying, while keeping later work serialized.
    pub fn cancelled(&mut self, track: Uuid, signature: &str, now_ms: u64) {
        if self.pending == Some(track) {
            self.pending = None;
            self.pending_job = None;
        }
        if let Some(observation) = self.observations.get_mut(&track)
            && observation.signature == signature
        {
            observation.stable_since_ms = now_ms;
            observation.eligible = false;
            observation.state = RenderState::Waiting;
        }
    }

    pub fn cancelled_job(&mut self, job: &AutoFreezeJob, now_ms: u64) {
        match job {
            AutoFreezeJob::Track {
                track_id,
                signature,
            } => self.cancelled(*track_id, signature, now_ms),
            AutoFreezeJob::Region(cand) => {
                if self.pending == Some(cand.track_id) {
                    self.pending = None;
                    self.pending_job = None;
                }
                if let Some(obs) = self
                    .region_observations
                    .get_mut(&(cand.track_id, cand.region_id))
                    && obs.signature == cand.signature
                {
                    obs.stable_since_ms = now_ms;
                    obs.eligible = false;
                    obs.state = RenderState::Waiting;
                }
            }
        }
    }

    /// Failures retry after a source edit or explicit retry following 30 s.
    pub fn retry_failed(&mut self, track: Uuid, now_ms: u64) -> bool {
        let mut retried = false;
        for ((tid, _), obs) in &mut self.region_observations {
            if *tid == track
                && self.pending != Some(track)
                && obs.failure.as_ref().is_some_and(|(_, failed_ms)| {
                    now_ms.saturating_sub(*failed_ms) >= RETRY_COOLDOWN_MS
                })
            {
                obs.failure = None;
                obs.state = RenderState::Waiting;
                retried = true;
            }
        }
        let Some(observation) = self.observations.get_mut(&track) else {
            return retried;
        };
        if self.pending == Some(track)
            || !observation.failure.as_ref().is_some_and(|(_, failed_ms)| {
                now_ms.saturating_sub(*failed_ms) >= RETRY_COOLDOWN_MS
            })
        {
            return retried;
        }
        observation.failure = None;
        observation.state = RenderState::Waiting;
        true
    }

    pub fn region_summary(&self, track: Uuid) -> Option<(usize, usize)> {
        self.region_summaries.get(&track).copied()
    }

    pub fn state(&self, track: Uuid) -> RenderState {
        self.observations
            .get(&track)
            .map_or(RenderState::Live, |entry| entry.state)
    }

    pub fn error(&self, track: Uuid) -> Option<&str> {
        self.observations
            .get(&track)?
            .failure
            .as_ref()
            .map(|(error, _)| error.as_str())
    }

    pub fn reset(&mut self) {
        self.observations.clear();
        self.pending = None;
        self.region_observations.clear();
        self.pending_job = None;
        self.region_summaries.clear();
    }
}

#[derive(Clone, Debug)]
pub struct CacheAllocation {
    pub path: PathBuf,
    pub storage: CacheStorage,
    pub session: Uuid,
    pub id: Uuid,
    token: Uuid,
}

#[derive(Clone, Debug)]
pub struct OwnedCacheRecord {
    pub path: PathBuf,
    pub storage: CacheStorage,
    pub session: Uuid,
    pub id: Uuid,
    pub bytes: u64,
    pub fingerprint: String,
    pub signature: String,
    pub created_ms: u64,
}

#[derive(Clone, Debug, Default)]
pub struct CacheCleanupReport {
    pub removed_paths: Vec<PathBuf>,
    pub freed_bytes: u64,
    pub total_bytes: u64,
    pub protected_bytes: u64,
    pub over_budget_bytes: u64,
    pub invalid_records: usize,
}

#[derive(Clone, Debug, Default)]
pub struct CacheRecoveryReport {
    /// Previous sessions with verified owned artifacts; opening never deletes them.
    pub previous_sessions: Vec<Uuid>,
    pub recovered_records: usize,
    pub rejected_records: usize,
    pub pending_records: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct OwnerMarker {
    version: u32,
    owner: Uuid,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    version: u32,
    owner: Uuid,
    records: Vec<ManifestRecord>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ManifestRecord {
    id: Uuid,
    storage: CacheStorage,
    session: Uuid,
    /// Must be exactly the generated path; never an arbitrary source.
    file: String,
    bytes: u64,
    fingerprint: String,
    signature: String,
    created_ms: u64,
    registered: bool,
}

/// One exclusive manifest lease on Windows prevents concurrent DAW windows
/// from losing ownership records while writing the same project's manifest.
#[derive(Debug)]
pub struct CacheStore {
    root: PathBuf,
    session: Uuid,
    manifest: Manifest,
    owned: Vec<OwnedCacheRecord>,
    recovery: CacheRecoveryReport,
    duplicate_ids: HashSet<Uuid>,
    issued_allocations: HashMap<Uuid, Uuid>,
    _lease: File,
}

impl CacheStore {
    pub fn open(project_directory: &Path, session: Uuid) -> Result<Self, String> {
        if session.is_nil() {
            return Err("Cache sessions need a nonempty identity".into());
        }
        let project_root = fs::canonicalize(project_directory)
            .map_err(|error| format!("Cannot resolve project folder: {error}"))?;
        if !project_root.is_dir() {
            return Err("Cache storage needs an existing project folder".into());
        }
        let requested_root = project_root.join(CACHE_DIRECTORY);
        if requested_root.exists() {
            reject_reparse(&requested_root)?;
            if !requested_root.is_dir() {
                return Err("The private cache path is not a directory".into());
            }
        } else {
            // create_dir refuses a dangling symlink too; never replace it.
            fs::create_dir(&requested_root)
                .map_err(|error| format!("Cannot create private cache folder: {error}"))?;
        }
        let root = fs::canonicalize(&requested_root)
            .map_err(|error| format!("Cannot resolve private cache folder: {error}"))?;
        if root.parent() != Some(project_root.as_path()) || root != requested_root {
            return Err("Cache storage must stay inside the project folder".into());
        }
        let owner_path = root.join(OWNER_FILE);
        let marker = if owner_path.exists() {
            read_json::<OwnerMarker>(&root, &owner_path, 1_024)?
        } else {
            if fs::read_dir(&root)
                .map_err(|error| error.to_string())?
                .next()
                .is_some()
            {
                return Err("Existing .noctave-cache folder has no ownership marker".into());
            }
            let marker = OwnerMarker {
                version: MANIFEST_VERSION,
                owner: Uuid::new_v4(),
            };
            create_json(&root, &owner_path, &marker)?;
            marker
        };
        if marker.version != MANIFEST_VERSION || marker.owner.is_nil() {
            return Err("Unsupported or invalid cache ownership marker".into());
        }
        let lock_path = root.join("manifest.lock");
        // Check even when exists() is false: a dangling symlink must never be
        // followed by OpenOptions::create into a location outside the store.
        checked_path(&root, &lock_path, false)?;
        let mut options = OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options.share_mode(0);
        }
        let lease = options
            .open(&lock_path)
            .map_err(|error| format!("Cannot acquire cache manifest lease: {error}"))?;
        let manifest_path = root.join(MANIFEST_FILE);
        let manifest = if manifest_path.exists() {
            read_json::<Manifest>(&root, &manifest_path, MAX_MANIFEST_BYTES)?
        } else {
            let manifest = Manifest {
                version: MANIFEST_VERSION,
                owner: marker.owner,
                records: Vec::new(),
            };
            create_json(&root, &manifest_path, &manifest)?;
            manifest
        };
        if manifest.version != MANIFEST_VERSION
            || manifest.owner != marker.owner
            || manifest.records.len() > MAX_RECORDS
        {
            return Err("Unsupported, oversized or foreign cache manifest".into());
        }
        let mut store = Self {
            root,
            session,
            manifest,
            owned: Vec::new(),
            recovery: CacheRecoveryReport::default(),
            duplicate_ids: HashSet::new(),
            issued_allocations: HashMap::new(),
            _lease: lease,
        };
        store.recover()?;
        Ok(store)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn records(&self) -> &[OwnedCacheRecord] {
        &self.owned
    }

    pub fn recovery(&self) -> &CacheRecoveryReport {
        &self.recovery
    }

    /// Invalid entries remain quarantined and never authorize deletion.
    pub fn recover(&mut self) -> Result<CacheRecoveryReport, String> {
        checked_path(&self.root, &self.root, true)?;
        let mut report = CacheRecoveryReport::default();
        let mut ids = HashSet::new();
        self.duplicate_ids.clear();
        for entry in &self.manifest.records {
            if !ids.insert(entry.id) {
                self.duplicate_ids.insert(entry.id);
            }
        }
        let mut sessions = HashSet::new();
        self.owned.clear();
        for entry in &self.manifest.records {
            if self.verify_record(entry).is_err() {
                report.rejected_records += 1;
                continue;
            }
            if entry.registered {
                self.owned.push(self.owned_record(entry));
                report.recovered_records += 1;
            } else {
                report.pending_records += 1;
            }
            if entry.storage == CacheStorage::Session && entry.session != self.session {
                sessions.insert(entry.session);
            }
        }
        report.previous_sessions = sessions.into_iter().collect();
        report.previous_sessions.sort_unstable();
        self.recovery = report.clone();
        Ok(report)
    }

    pub fn allocate(&mut self, storage: CacheStorage) -> Result<CacheAllocation, String> {
        if self.manifest.records.len() >= MAX_RECORDS {
            return Err("The cache ownership manifest has reached its record limit".into());
        }
        let mut id = Uuid::new_v4();
        while self.manifest.records.iter().any(|entry| entry.id == id) {
            id = Uuid::new_v4();
        }
        let relative = relative_file(storage, self.session, id);
        let path = self.root.join(&relative);
        self.ensure_storage(storage, self.session)?;
        checked_path(&self.root, &path, false)?;
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|error| format!("Cannot reserve cache WAV: {error}"))?;
        file.sync_all().map_err(|error| error.to_string())?;
        let entry = ManifestRecord {
            id,
            storage,
            session: self.session,
            file: relative,
            bytes: 0,
            fingerprint: fingerprint_empty(),
            signature: String::new(),
            created_ms: wall_clock_ms(),
            registered: false,
        };
        self.manifest.records.push(entry);
        if let Err(error) = self.save_manifest() {
            self.manifest.records.pop();
            // An unrecorded orphan never becomes cleanup authority.
            return Err(error);
        }
        let token = Uuid::new_v4();
        self.issued_allocations.insert(id, token);
        Ok(CacheAllocation {
            path,
            storage,
            session: self.session,
            id,
            token,
        })
    }

    pub fn register(
        &mut self,
        allocation: &CacheAllocation,
        signature: &str,
    ) -> Result<OwnedCacheRecord, String> {
        self.check_allocation_token(allocation)?;
        if signature.is_empty() || signature.len() > 4_096 {
            return Err("A cache needs a bounded, nonempty render signature".into());
        }
        let index = self
            .manifest
            .records
            .iter()
            .position(|record| {
                record.id == allocation.id
                    && record.session == allocation.session
                    && record.storage == allocation.storage
                    && !record.registered
                    && record.session == self.session
            })
            .ok_or_else(|| "This cache allocation is not owned by this session".to_owned())?;
        let original = self.manifest.records[index].clone();
        self.validate_record_path(&original)?;
        let expected = self.root.join(&original.file);
        if allocation.path != expected {
            return Err("Cache allocation path does not match its ownership record".into());
        }
        let (bytes, fingerprint) = fingerprint_file(&self.root, &expected)?;
        if bytes == 0 {
            return Err("Cannot register an empty cache WAV".into());
        }
        let entry = &mut self.manifest.records[index];
        entry.bytes = bytes;
        entry.fingerprint = fingerprint;
        entry.signature = signature.to_owned();
        entry.registered = true;
        if let Err(error) = self.save_manifest() {
            self.manifest.records[index] = original;
            return Err(error);
        }
        let owned = self.owned_record(&self.manifest.records[index]);
        self.owned.push(owned.clone());
        Ok(owned)
    }

    /// Discard an unreferenced output produced by this still-held allocation.
    /// A private token authorizes incomplete bytes after a failed render; a
    /// reopened store or fabricated path cannot claim this allocation. The
    /// caller must finish/join the renderer before requesting discard.
    pub fn discard(&mut self, allocation: &CacheAllocation) -> Result<(), String> {
        self.check_allocation_token(allocation)?;
        let index = self
            .manifest
            .records
            .iter()
            .position(|entry| {
                entry.id == allocation.id
                    && entry.storage == allocation.storage
                    && entry.session == allocation.session
                    && self.root.join(&entry.file) == allocation.path
            })
            .ok_or_else(|| "Cache discard does not match its owned allocation".to_owned())?;
        let entry = &self.manifest.records[index];
        self.validate_record_path(entry)?;
        if entry.registered {
            self.verify_record(entry)?;
        } else if !fs::symlink_metadata(&allocation.path)
            .map_err(|error| error.to_string())?
            .is_file()
        {
            return Err("Only allocated regular cache files can be discarded".into());
        }
        checked_path(&self.root, &allocation.path, true)?;
        fs::remove_file(&allocation.path)
            .map_err(|error| format!("Cannot discard owned render output: {error}"))?;
        self.manifest.records.remove(index);
        self.owned.retain(|record| record.id != allocation.id);
        self.issued_allocations.remove(&allocation.id);
        self.save_manifest()
    }

    fn check_allocation_token(&self, allocation: &CacheAllocation) -> Result<(), String> {
        if self.issued_allocations.get(&allocation.id) != Some(&allocation.token)
            || allocation.session != self.session
            || allocation.path
                != self.root.join(relative_file(
                    allocation.storage,
                    allocation.session,
                    allocation.id,
                ))
        {
            return Err("The cache allocation token is not held by this store".into());
        }
        Ok(())
    }

    /// Keep the old session file for undo/history until unreferenced cleanup.
    pub fn promote(&mut self, path: &Path) -> Result<OwnedCacheRecord, String> {
        let entry = self
            .manifest
            .records
            .iter()
            .find(|record| record.registered && self.root.join(&record.file) == path)
            .cloned()
            .ok_or_else(|| "Only owned registered caches can be promoted".to_owned())?;
        self.verify_record(&entry)?;
        if entry.storage == CacheStorage::Persistent {
            return Ok(self.owned_record(&entry));
        }
        let allocation = self.allocate(CacheStorage::Persistent)?;
        checked_path(&self.root, &allocation.path, true)?;
        if let Err(error) = fs::copy(path, &allocation.path) {
            let _ = self.discard(&allocation);
            return Err(format!("Cannot promote cache: {error}"));
        }
        let promoted = match self.register(&allocation, &entry.signature) {
            Ok(record) => record,
            Err(error) => {
                let _ = self.discard(&allocation);
                return Err(error);
            }
        };
        if promoted.bytes != entry.bytes || promoted.fingerprint != entry.fingerprint {
            let _ = self.discard(&allocation);
            return Err("Cache source changed during promotion".into());
        }
        Ok(promoted)
    }

    pub fn trim(
        &mut self,
        protected_paths: &HashSet<PathBuf>,
        budget: u64,
    ) -> Result<CacheCleanupReport, String> {
        self.clean(protected_paths, Some(budget), false)
    }

    pub fn cleanup_session(
        &mut self,
        protected_paths: &HashSet<PathBuf>,
    ) -> Result<CacheCleanupReport, String> {
        self.clean(protected_paths, None, true)
    }

    fn clean(
        &mut self,
        protected_paths: &HashSet<PathBuf>,
        budget: Option<u64>,
        session_only: bool,
    ) -> Result<CacheCleanupReport, String> {
        let mut protected = HashSet::new();
        for path in protected_paths {
            protected.insert(path.clone());
            if let Ok(canonical) = fs::canonicalize(path) {
                protected.insert(canonical);
            }
        }
        let mut report = CacheCleanupReport::default();
        let mut verified = Vec::new();
        for entry in &self.manifest.records {
            if self.verify_record(entry).is_err() {
                report.invalid_records += 1;
                continue;
            }
            let path = self.root.join(&entry.file);
            let is_protected = protected.contains(&path) || !entry.registered;
            report.total_bytes = report.total_bytes.saturating_add(entry.bytes);
            if is_protected {
                report.protected_bytes = report.protected_bytes.saturating_add(entry.bytes);
            }
            if !is_protected
                && (!session_only
                    || (entry.storage == CacheStorage::Session && entry.session == self.session))
            {
                verified.push(entry.clone());
            }
        }
        verified.sort_by_key(|entry| (entry.created_ms, entry.id));
        let mut removed_ids = HashSet::new();
        for entry in verified {
            if budget.is_some_and(|limit| report.total_bytes <= limit) {
                break;
            }
            // Repeat byte/path verification immediately before deletion.
            if self.verify_record(&entry).is_err() {
                report.invalid_records += 1;
                continue;
            }
            let path = self.root.join(&entry.file);
            fs::remove_file(&path)
                .map_err(|error| format!("Cannot remove owned cache: {error}"))?;
            removed_ids.insert(entry.id);
            report.total_bytes = report.total_bytes.saturating_sub(entry.bytes);
            report.freed_bytes = report.freed_bytes.saturating_add(entry.bytes);
            report.removed_paths.push(path);
        }
        if !removed_ids.is_empty() {
            self.manifest
                .records
                .retain(|entry| !removed_ids.contains(&entry.id));
            self.owned.retain(|entry| !removed_ids.contains(&entry.id));
            self.save_manifest()?;
        }
        report.over_budget_bytes =
            budget.map_or(0, |limit| report.total_bytes.saturating_sub(limit));
        Ok(report)
    }

    fn ensure_storage(&self, storage: CacheStorage, session: Uuid) -> Result<(), String> {
        match storage {
            CacheStorage::Persistent => ensure_directory(&self.root, &self.root.join("persistent")),
            CacheStorage::Session => {
                let sessions = self.root.join("sessions");
                ensure_directory(&self.root, &sessions)?;
                ensure_directory(&self.root, &sessions.join(session.to_string()))
            }
        }
    }

    fn validate_record_path(&self, entry: &ManifestRecord) -> Result<(), String> {
        if entry.id.is_nil()
            || entry.session.is_nil()
            || self.duplicate_ids.contains(&entry.id)
            || entry.file != relative_file(entry.storage, entry.session, entry.id)
            || entry.fingerprint.len() != 16
            || !entry
                .fingerprint
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit())
            || entry.signature.len() > 4_096
            || (entry.registered && entry.signature.is_empty())
        {
            return Err("Invalid cache ownership record".into());
        }
        checked_path(&self.root, &self.root.join(&entry.file), true)?;
        Ok(())
    }

    fn verify_record(&self, entry: &ManifestRecord) -> Result<(), String> {
        self.validate_record_path(entry)?;
        let (bytes, fingerprint) = fingerprint_file(&self.root, &self.root.join(&entry.file))?;
        if entry.bytes != bytes || entry.fingerprint != fingerprint {
            return Err("Cache bytes no longer match their ownership fingerprint".into());
        }
        Ok(())
    }

    fn owned_record(&self, entry: &ManifestRecord) -> OwnedCacheRecord {
        OwnedCacheRecord {
            path: self.root.join(&entry.file),
            storage: entry.storage,
            session: entry.session,
            id: entry.id,
            bytes: entry.bytes,
            fingerprint: entry.fingerprint.clone(),
            signature: entry.signature.clone(),
            created_ms: entry.created_ms,
        }
    }

    fn save_manifest(&self) -> Result<(), String> {
        let target = self.root.join(MANIFEST_FILE);
        checked_path(&self.root, &target, true)?;
        let bytes = serde_json::to_vec(&self.manifest).map_err(|error| error.to_string())?;
        if bytes.len() as u64 > MAX_MANIFEST_BYTES {
            return Err("Cache manifest exceeds its safety limit".into());
        }
        let temporary = self.root.join(format!("manifest-{}.tmp", Uuid::new_v4()));
        checked_path(&self.root, &temporary, false)?;
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)
            .map_err(|error| error.to_string())?;
        file.write_all(&bytes)
            .and_then(|()| file.sync_all())
            .map_err(|error| error.to_string())?;
        drop(file);
        checked_path(&self.root, &target, true)?;
        fs::rename(&temporary, &target)
            .map_err(|error| format!("Cannot commit cache manifest: {error}"))
    }
}

fn relative_file(storage: CacheStorage, session: Uuid, id: Uuid) -> String {
    match storage {
        CacheStorage::Persistent => format!("persistent/cache-{id}.wav"),
        CacheStorage::Session => format!("sessions/{session}/cache-{id}.wav"),
    }
}

fn wall_clock_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| {
            duration.as_millis().min(u128::from(u64::MAX)) as u64
        })
}

fn reject_reparse(path: &Path) -> Result<(), String> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|error| format!("Cannot inspect cache path {}: {error}", path.display()))?;
    #[cfg(windows)]
    let reparse = {
        use std::os::windows::fs::MetadataExt;
        metadata.file_attributes() & 0x400 != 0
    };
    #[cfg(not(windows))]
    let reparse = false;
    if metadata.file_type().is_symlink() || reparse {
        return Err(format!(
            "Cache paths cannot contain symlinks or junctions: {}",
            path.display()
        ));
    }
    Ok(())
}

/// Check every component and canonical containment before reads or removal.
fn checked_path(root: &Path, path: &Path, must_exist: bool) -> Result<(), String> {
    reject_reparse(root)?;
    if fs::canonicalize(root).map_err(|error| error.to_string())? != root {
        return Err("Private cache root moved outside its canonical location".into());
    }
    let relative = path
        .strip_prefix(root)
        .map_err(|_| "Cache path escapes its owned root")?;
    let mut cursor = root.to_path_buf();
    for component in relative.components() {
        if !matches!(component, std::path::Component::Normal(_)) {
            return Err("Cache paths cannot contain traversal components".into());
        }
        cursor.push(component);
        match fs::symlink_metadata(&cursor) {
            Ok(_) => reject_reparse(&cursor)?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                if must_exist || cursor != path {
                    return Err(format!("Cache path is missing: {}", cursor.display()));
                }
            }
            Err(error) => return Err(error.to_string()),
        }
    }
    if must_exist {
        let resolved = fs::canonicalize(path).map_err(|error| error.to_string())?;
        if resolved != path || !resolved.starts_with(root) {
            return Err("Resolved cache path escapes its ownership location".into());
        }
    } else {
        let parent = path.parent().ok_or("Cache path has no parent")?;
        let resolved = fs::canonicalize(parent).map_err(|error| error.to_string())?;
        if resolved != parent || !resolved.starts_with(root) {
            return Err("Resolved cache parent escapes its ownership location".into());
        }
    }
    Ok(())
}

fn ensure_directory(root: &Path, path: &Path) -> Result<(), String> {
    checked_path(root, path, false)?;
    if path.exists() {
        if !path.is_dir() {
            return Err("Owned cache directory was replaced by a file".into());
        }
    } else {
        fs::create_dir(path)
            .map_err(|error| format!("Cannot create owned cache directory: {error}"))?;
    }
    checked_path(root, path, true)
}

fn fingerprint_empty() -> String {
    format!("{:016x}", 0xcbf29ce484222325_u64)
}

/// Streaming FNV-1a is a stable integrity check, not authentication.
fn fingerprint_file(root: &Path, path: &Path) -> Result<(u64, String), String> {
    checked_path(root, path, true)?;
    if !fs::symlink_metadata(path)
        .map_err(|error| error.to_string())?
        .is_file()
    {
        return Err("Owned cache artifact must be a regular file".into());
    }
    let mut file = File::open(path).map_err(|error| error.to_string())?;
    let before = file.metadata().map_err(|error| error.to_string())?;
    let mut hash = 0xcbf29ce484222325_u64;
    let mut bytes = 0_u64;
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let count = file.read(&mut buffer).map_err(|error| error.to_string())?;
        if count == 0 {
            break;
        }
        bytes = bytes.saturating_add(count as u64);
        for byte in &buffer[..count] {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x100000001b3);
        }
    }
    let after = file.metadata().map_err(|error| error.to_string())?;
    if bytes != before.len()
        || bytes != after.len()
        || before.modified().ok() != after.modified().ok()
    {
        return Err("Cache changed while its ownership fingerprint was read".into());
    }
    checked_path(root, path, true)?;
    Ok((bytes, format!("{hash:016x}")))
}

fn read_json<T: serde::de::DeserializeOwned>(
    root: &Path,
    path: &Path,
    limit: u64,
) -> Result<T, String> {
    checked_path(root, path, true)?;
    let file = File::open(path).map_err(|error| error.to_string())?;
    if !file
        .metadata()
        .map_err(|error| error.to_string())?
        .is_file()
    {
        return Err("Cache metadata must be a regular file".into());
    }
    let mut bytes = Vec::new();
    file.take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;
    if bytes.len() as u64 > limit {
        return Err("Cache metadata exceeds its safety limit".into());
    }
    serde_json::from_slice(&bytes).map_err(|error| format!("Invalid cache metadata: {error}"))
}

fn create_json<T: Serialize>(root: &Path, path: &Path, value: &T) -> Result<(), String> {
    checked_path(root, path, false)?;
    let bytes = serde_json::to_vec(value).map_err(|error| error.to_string())?;
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|error| error.to_string())?;
    file.write_all(&bytes)
        .and_then(|()| file.sync_all())
        .map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Clip, Note, PluginRef, TrackRenderCache};

    fn playable_project() -> (Project, Uuid) {
        let mut project = Project::new();
        project.cache_settings.enabled = true;
        project.cache_settings.idle_seconds = 5;
        let mut track = Track::new(TrackKind::Midi);
        track.plugin = Some(PluginRef {
            path: "instrument.vst3".into(),
            class_id: "00000000000000000000000000000001".into(),
            name: "Test instrument".into(),
            state: Vec::new(),
            parameters: Default::default(),
        });
        track.clips.push(Clip::midi(
            "Notes",
            0.0,
            4.0,
            vec![Note {
                pitch: 60,
                start_beat: 0.0,
                length_beats: 1.0,
                velocity: 0.8,
                string_position: None,
            }],
        ));
        let id = track.id;
        project.tracks.push(track);
        (project, id)
    }

    fn write_owned(
        store: &mut CacheStore,
        storage: CacheStorage,
        bytes: &[u8],
    ) -> OwnedCacheRecord {
        let allocation = store.allocate(storage).unwrap();
        fs::write(&allocation.path, bytes).unwrap();
        store.register(&allocation, "v1-test-render").unwrap()
    }

    #[test]
    fn settings_are_opt_in_and_partial_json_uses_safe_defaults() {
        let settings: CacheSettings = serde_json::from_str(r#"{"enabled":true}"#).unwrap();
        assert!(settings.enabled);
        assert_eq!(settings.idle_seconds, 15);
        assert_eq!(settings.max_bytes, 512 * 1024 * 1024);
        assert_eq!(settings.storage, CacheStorage::Session);
        assert!(settings.skip_selected);
        assert!(!CacheSettings::default().enabled);
        assert!(settings.validate().is_ok());
        assert!(
            CacheSettings {
                idle_seconds: 4,
                ..settings.clone()
            }
            .validate()
            .is_err()
        );
        assert!(
            CacheSettings {
                max_bytes: MAX_CACHE_BYTES + 1,
                ..settings
            }
            .validate()
            .is_err()
        );
    }

    #[test]
    fn eligibility_excludes_live_input_selected_opt_out_empty_and_clipped_notes() {
        let (mut project, id) = playable_project();
        assert!(eligible_track(&project, &project.tracks[0], None));
        assert!(!eligible_track(&project, &project.tracks[0], Some(id)));
        project.cache_settings.skip_selected = false;
        assert!(eligible_track(&project, &project.tracks[0], Some(id)));
        project.tracks[0].armed = true;
        assert!(!eligible_track(&project, &project.tracks[0], None));
        project.tracks[0].armed = false;
        project.tracks[0].monitor = true;
        assert!(!eligible_track(&project, &project.tracks[0], None));
        project.tracks[0].monitor = false;
        project.tracks[0].auto_freeze_allowed = false;
        assert!(!eligible_track(&project, &project.tracks[0], None));
        project.tracks[0].auto_freeze_allowed = true;
        project.tracks[0].clips[0].source_offset_beats = 2.0;
        assert!(!eligible_track(&project, &project.tracks[0], None));
        project.tracks[0].clips[0].source_offset_beats = 0.0;
        if let ClipContent::Midi { notes } = &mut project.tracks[0].clips[0].content {
            notes[0].velocity = 0.0;
        }
        assert!(!eligible_track(&project, &project.tracks[0], None));
        project.tracks[0].clips.clear();
        assert!(!eligible_track(&project, &project.tracks[0], None));
    }

    #[test]
    fn native_synth_auto_freeze_eligibility_and_settings_invalidation() {
        let (mut project, id) = playable_project();
        project.tracks[0].plugin = None;
        project.tracks[0].native_instrument =
            Some(crate::synth::NativeInstrument::Synth(Default::default()));
        assert!(eligible_track(&project, &project.tracks[0], None));
        let signature = project.render_signature(&project.tracks[0]);
        project.tracks[0].render_cache = Some(TrackRenderCache {
            path: "native-cache.wav".into(),
            signature: signature.clone(),
            length_beats: 4.0,
            storage: CacheStorage::Session,
        });
        assert!(!eligible_track(&project, &project.tracks[0], None));
        let Some(crate::synth::NativeInstrument::Synth(settings)) =
            &mut project.tracks[0].native_instrument
        else {
            panic!("Native fixture");
        };
        settings.amp.release_ms += 100.0;
        assert_ne!(project.render_signature(&project.tracks[0]), signature);
        assert!(eligible_track(&project, &project.tracks[0], None));
        project.tracks[0].armed = true;
        assert!(!eligible_track(&project, &project.tracks[0], None));
        project.tracks[0].armed = false;
        project.tracks[0].render_cache = None;
        let mut planner = AutoFreezePlanner::default();
        assert_eq!(planner.next(&project, None, false, 0), None);
        assert_eq!(planner.next(&project, None, false, 5_000), Some(id));
        project.tracks[0].native_instrument = None;
        assert_ne!(project.render_signature(&project.tracks[0]), signature);
        assert!(!eligible_track(&project, &project.tracks[0], None));
    }

    #[test]
    fn native_drums_cache_is_eligible_and_kit_changes_invalidate_without_fx_invalidation() {
        let (mut project, _) = playable_project();
        project.tracks[0].plugin = None;
        project.tracks[0].native_instrument =
            Some(crate::synth::NativeInstrument::Drums(Default::default()));
        assert!(eligible_track(&project, &project.tracks[0], None));
        let signature = project.render_signature(&project.tracks[0]);
        project.tracks[0].render_cache = Some(TrackRenderCache {
            path: "drums-cache.wav".into(),
            signature: signature.clone(),
            length_beats: 8.0,
            storage: CacheStorage::Session,
        });
        assert!(!eligible_track(&project, &project.tracks[0], None));
        project.tracks[0]
            .effects
            .push(crate::effects::AudioEffect::new(
                crate::effects::EffectKind::Reverb,
            ));
        assert_eq!(project.render_signature(&project.tracks[0]), signature);
        assert!(!eligible_track(&project, &project.tracks[0], None));
        let Some(crate::synth::NativeInstrument::Drums(settings)) =
            &mut project.tracks[0].native_instrument
        else {
            panic!("Drum fixture");
        };
        settings.pieces[crate::drums::DrumPiece::Snare.index()].decay *= 1.2;
        assert_ne!(project.render_signature(&project.tracks[0]), signature);
        assert!(eligible_track(&project, &project.tracks[0], None));
    }

    #[test]
    fn planner_waits_for_idle_and_serializes_workers() {
        let (mut project, id) = playable_project();
        let mut second = project.tracks[0].clone();
        second.id = Uuid::new_v4();
        project.tracks.push(second);
        let mut planner = AutoFreezePlanner::default();
        assert_eq!(planner.next(&project, None, false, 0), None);
        assert_eq!(planner.next(&project, None, false, 4_999), None);
        assert_eq!(planner.next(&project, None, true, 5_000), None);
        assert_eq!(planner.next(&project, None, false, 5_000), Some(id));
        assert_eq!(planner.state(id), RenderState::Queued);
        assert_eq!(planner.next(&project, None, false, 9_000), None);
        let signature = project.render_signature(&project.tracks[0]);
        planner.mark_rendering(id, &signature);
        assert_eq!(planner.state(id), RenderState::Rendering);
        project.tracks[0].render_cache = Some(TrackRenderCache {
            path: "cache.wav".into(),
            signature: signature.clone(),
            length_beats: 4.0,
            storage: CacheStorage::Session,
        });
        planner.completed(id, &signature, &Ok(()), 9_000);
        assert_eq!(
            planner.next(&project, None, false, 9_000),
            Some(project.tracks[1].id)
        );
        assert_eq!(planner.state(id), RenderState::Cached);
    }

    #[test]
    fn selection_and_live_input_require_a_fresh_idle_interval() {
        let (mut project, id) = playable_project();
        let mut planner = AutoFreezePlanner::default();
        planner.observe(&project, Some(id), 0);
        assert_eq!(planner.next(&project, None, false, 20_000), None);
        project.tracks[0].monitor = true;
        planner.observe(&project, None, 24_000);
        project.tracks[0].monitor = false;
        assert_eq!(planner.next(&project, None, false, 30_000), None);
        assert_eq!(planner.next(&project, None, false, 34_999), None);
        assert_eq!(planner.next(&project, None, false, 35_000), Some(id));
    }

    #[test]
    fn source_edits_reset_idle_but_mix_changes_stay_live() {
        let (mut project, id) = playable_project();
        let mut planner = AutoFreezePlanner::default();
        planner.observe(&project, None, 0);
        project.tracks[0].gain = 0.4;
        project.tracks[0].pan = -0.8;
        assert_eq!(planner.next(&project, None, false, 5_000), Some(id));
        let signature = project.render_signature(&project.tracks[0]);
        planner.completed(id, &signature, &Err("old plugin failure".into()), 5_000);
        if let ClipContent::Midi { notes } = &mut project.tracks[0].clips[0].content {
            notes[0].pitch = 62;
        }
        assert_eq!(planner.next(&project, None, false, 6_000), None);
        assert_eq!(planner.error(id), None);
        assert_eq!(planner.next(&project, None, false, 10_999), None);
        assert_eq!(planner.next(&project, None, false, 11_000), Some(id));
    }

    #[test]
    fn failed_signature_does_not_retry_without_edit_or_cooled_user_retry() {
        let (project, id) = playable_project();
        let mut planner = AutoFreezePlanner::default();
        planner.observe(&project, None, 0);
        assert_eq!(planner.next(&project, None, false, 5_000), Some(id));
        let signature = project.render_signature(&project.tracks[0]);
        planner.completed(id, &signature, &Err("plugin unavailable".into()), 5_000);
        assert_eq!(planner.next(&project, None, false, 60_000), None);
        assert_eq!(planner.state(id), RenderState::Failed);
        assert_eq!(planner.error(id), Some("plugin unavailable"));
        assert!(!planner.retry_failed(id, 34_999));
        assert!(planner.retry_failed(id, 35_000));
        assert_eq!(planner.next(&project, None, false, 60_000), Some(id));
    }

    #[test]
    fn stale_worker_failure_cannot_poison_a_changed_source() {
        let (mut project, id) = playable_project();
        let mut planner = AutoFreezePlanner::default();
        planner.observe(&project, None, 0);
        let old_signature = project.render_signature(&project.tracks[0]);
        assert_eq!(planner.next(&project, None, false, 5_000), Some(id));
        project.bpm = 140.0;
        planner.observe(&project, None, 6_000);
        assert_eq!(planner.next(&project, None, false, 12_000), None);
        planner.completed(id, &old_signature, &Err("stale worker".into()), 12_000);
        assert_eq!(planner.error(id), None);
        assert_eq!(planner.next(&project, None, false, 12_000), Some(id));
    }

    #[test]
    fn canceled_work_retries_after_a_fresh_idle_interval_without_failure() {
        let (project, id) = playable_project();
        let mut planner = AutoFreezePlanner::default();
        planner.observe(&project, None, 0);
        assert_eq!(planner.next(&project, None, false, 5_000), Some(id));
        let signature = project.render_signature(&project.tracks[0]);
        planner.cancelled(id, &signature, 6_000);
        assert_eq!(planner.next(&project, None, false, 7_000), None);
        assert_eq!(planner.next(&project, None, false, 11_999), None);
        assert_eq!(planner.next(&project, None, false, 12_000), Some(id));
        assert_eq!(planner.error(id), None);
    }

    #[test]
    fn removed_track_keeps_pending_worker_slot_until_its_completion() {
        let (mut project, id) = playable_project();
        let mut planner = AutoFreezePlanner::default();
        planner.observe(&project, None, 0);
        let old_signature = project.render_signature(&project.tracks[0]);
        assert_eq!(planner.next(&project, None, false, 5_000), Some(id));
        let mut replacement = project.tracks.remove(0);
        replacement.id = Uuid::new_v4();
        let replacement_id = replacement.id;
        project.tracks.push(replacement);
        planner.observe(&project, None, 6_000);
        assert_eq!(planner.next(&project, None, false, 12_000), None);
        planner.completed(id, &old_signature, &Ok(()), 12_000);
        assert_eq!(
            planner.next(&project, None, false, 12_000),
            Some(replacement_id)
        );
    }

    #[test]
    fn owned_cleanup_preserves_sources_history_clipboard_and_unrelated_files() {
        let folder = tempfile::tempdir().unwrap();
        let source = folder.path().join("guitar-source.wav");
        fs::write(&source, b"precious source").unwrap();
        let mut store = CacheStore::open(folder.path(), Uuid::new_v4()).unwrap();
        let historical = write_owned(&mut store, CacheStorage::Session, b"undo audio");
        let cached = write_owned(&mut store, CacheStorage::Persistent, b"current audio");
        let obsolete = write_owned(&mut store, CacheStorage::Session, b"obsolete audio");
        let unrelated = store.root.join("persistent").join("user-owned.wav");
        fs::write(&unrelated, b"unrelated user file").unwrap();
        let protected =
            HashSet::from([source.clone(), historical.path.clone(), cached.path.clone()]);
        let report = store.trim(&protected, 0).unwrap();
        assert_eq!(report.removed_paths, vec![obsolete.path.clone()]);
        assert!(report.over_budget_bytes > 0);
        assert_eq!(report.protected_bytes, historical.bytes + cached.bytes);
        for path in [&source, &historical.path, &cached.path, &unrelated] {
            assert!(path.exists(), "preserve {}", path.display());
        }
        assert!(!obsolete.path.exists());
    }

    #[test]
    fn budget_evicts_oldest_unreferenced_artifact() {
        let folder = tempfile::tempdir().unwrap();
        let mut store = CacheStore::open(folder.path(), Uuid::new_v4()).unwrap();
        let oldest = write_owned(&mut store, CacheStorage::Persistent, b"older");
        let newer = write_owned(&mut store, CacheStorage::Persistent, b"newer");
        store.manifest.records[0].created_ms = 1;
        store.manifest.records[1].created_ms = 2;
        let report = store.trim(&HashSet::new(), newer.bytes).unwrap();
        assert_eq!(report.removed_paths, vec![oldest.path]);
        assert!(newer.path.exists());
        assert_eq!(report.total_bytes, newer.bytes);
        assert_eq!(report.over_budget_bytes, 0);
    }

    #[test]
    fn recovery_finds_abandoned_sessions_without_deleting_and_session_cleanup_is_scoped() {
        let folder = tempfile::tempdir().unwrap();
        let old_session = Uuid::new_v4();
        let old_record;
        {
            let mut store = CacheStore::open(folder.path(), old_session).unwrap();
            old_record = write_owned(&mut store, CacheStorage::Session, b"old session audio");
        }
        let mut store = CacheStore::open(folder.path(), Uuid::new_v4()).unwrap();
        assert_eq!(store.recovery().previous_sessions, vec![old_session]);
        assert_eq!(store.records().len(), 1);
        assert!(old_record.path.exists());
        let current = write_owned(&mut store, CacheStorage::Session, b"new session audio");
        let permanent = write_owned(&mut store, CacheStorage::Persistent, b"persistent audio");
        let report = store.cleanup_session(&HashSet::new()).unwrap();
        assert_eq!(report.removed_paths, vec![current.path]);
        assert!(old_record.path.exists());
        assert!(permanent.path.exists());
    }

    #[test]
    fn promotion_copies_owned_audio_and_keeps_session_history() {
        let folder = tempfile::tempdir().unwrap();
        let mut store = CacheStore::open(folder.path(), Uuid::new_v4()).unwrap();
        let original = write_owned(&mut store, CacheStorage::Session, b"rendered notes");
        let promoted = store.promote(&original.path).unwrap();
        assert_eq!(promoted.storage, CacheStorage::Persistent);
        assert_eq!(promoted.fingerprint, original.fingerprint);
        assert_eq!(promoted.signature, original.signature);
        assert_eq!(
            fs::read(&original.path).unwrap(),
            fs::read(&promoted.path).unwrap()
        );
        let protected = HashSet::from([original.path.clone(), promoted.path.clone()]);
        assert!(
            store
                .cleanup_session(&protected)
                .unwrap()
                .removed_paths
                .is_empty()
        );
        assert!(store.promote(&folder.path().join("source.wav")).is_err());
    }

    #[test]
    fn tampered_bytes_are_quarantined_and_never_deleted() {
        let folder = tempfile::tempdir().unwrap();
        let mut store = CacheStore::open(folder.path(), Uuid::new_v4()).unwrap();
        let original = write_owned(&mut store, CacheStorage::Session, b"original render");
        fs::write(&original.path, b"foreign replacement").unwrap();
        assert_eq!(store.recover().unwrap().rejected_records, 1);
        assert!(store.records().is_empty());
        let report = store.trim(&HashSet::new(), 0).unwrap();
        assert_eq!(report.invalid_records, 1);
        assert!(report.removed_paths.is_empty());
        assert_eq!(fs::read(&original.path).unwrap(), b"foreign replacement");
    }

    #[test]
    fn tampered_manifest_path_cannot_authorize_a_source_deletion() {
        let folder = tempfile::tempdir().unwrap();
        let source = folder.path().join("source.wav");
        fs::write(&source, b"source audio").unwrap();
        let original;
        {
            let mut store = CacheStore::open(folder.path(), Uuid::new_v4()).unwrap();
            original = write_owned(&mut store, CacheStorage::Session, b"rendered audio");
            store.manifest.records[0].file = "../source.wav".into();
            store.save_manifest().unwrap();
        }
        let mut store = CacheStore::open(folder.path(), Uuid::new_v4()).unwrap();
        assert_eq!(store.recovery().rejected_records, 1);
        assert!(
            store
                .trim(&HashSet::new(), 0)
                .unwrap()
                .removed_paths
                .is_empty()
        );
        assert!(original.path.exists());
        assert_eq!(fs::read(&source).unwrap(), b"source audio");
    }

    #[test]
    fn duplicate_manifest_ids_are_quarantined_together() {
        let folder = tempfile::tempdir().unwrap();
        let original;
        {
            let mut store = CacheStore::open(folder.path(), Uuid::new_v4()).unwrap();
            original = write_owned(&mut store, CacheStorage::Session, b"rendered audio");
            store
                .manifest
                .records
                .push(store.manifest.records[0].clone());
            store.save_manifest().unwrap();
        }
        let mut store = CacheStore::open(folder.path(), Uuid::new_v4()).unwrap();
        assert_eq!(store.recovery().rejected_records, 2);
        assert!(
            store
                .trim(&HashSet::new(), 0)
                .unwrap()
                .removed_paths
                .is_empty()
        );
        assert!(original.path.exists());
    }

    #[test]
    fn existing_unowned_directory_and_forged_allocations_are_refused() {
        let folder = tempfile::tempdir().unwrap();
        let private = folder.path().join(CACHE_DIRECTORY);
        fs::create_dir(&private).unwrap();
        let source = private.join("source.wav");
        fs::write(&source, b"user audio").unwrap();
        assert!(CacheStore::open(folder.path(), Uuid::new_v4()).is_err());
        assert!(source.exists());
        let clean = tempfile::tempdir().unwrap();
        let mut store = CacheStore::open(clean.path(), Uuid::new_v4()).unwrap();
        let mut allocation = store.allocate(CacheStorage::Session).unwrap();
        allocation.path = source;
        assert!(store.register(&allocation, "v1-signature").is_err());
        assert_eq!(
            store.trim(&HashSet::new(), 0).unwrap().removed_paths.len(),
            0
        );
    }

    #[test]
    fn incomplete_render_is_not_used_as_cleanup_authority_after_recovery() {
        let folder = tempfile::tempdir().unwrap();
        let partial;
        {
            let mut store = CacheStore::open(folder.path(), Uuid::new_v4()).unwrap();
            partial = store.allocate(CacheStorage::Session).unwrap().path;
            fs::write(&partial, b"partial renderer output").unwrap();
        }
        let mut store = CacheStore::open(folder.path(), Uuid::new_v4()).unwrap();
        assert_eq!(store.recovery().rejected_records, 1);
        assert!(
            store
                .trim(&HashSet::new(), 0)
                .unwrap()
                .removed_paths
                .is_empty()
        );
        assert!(partial.exists());
    }

    #[test]
    fn held_allocation_can_discard_failed_and_canceled_output() {
        let folder = tempfile::tempdir().unwrap();
        let mut store = CacheStore::open(folder.path(), Uuid::new_v4()).unwrap();
        let failed = store.allocate(CacheStorage::Session).unwrap();
        fs::write(&failed.path, b"partial failed render").unwrap();
        store.discard(&failed).unwrap();
        assert!(!failed.path.exists());
        assert!(store.manifest.records.is_empty());
        assert!(store.discard(&failed).is_err());
        let canceled = store.allocate(CacheStorage::Persistent).unwrap();
        fs::write(&canceled.path, b"finished but obsolete render").unwrap();
        store.register(&canceled, "v1-obsolete").unwrap();
        store.discard(&canceled).unwrap();
        assert!(!canceled.path.exists());
        assert!(store.records().is_empty());
    }

    #[test]
    fn reopened_store_cannot_claim_a_previous_allocation_token() {
        let folder = tempfile::tempdir().unwrap();
        let session = Uuid::new_v4();
        let allocation;
        {
            let mut store = CacheStore::open(folder.path(), session).unwrap();
            allocation = store.allocate(CacheStorage::Session).unwrap();
            fs::write(&allocation.path, b"unregistered previous output").unwrap();
        }
        let mut store = CacheStore::open(folder.path(), session).unwrap();
        assert!(store.discard(&allocation).is_err());
        assert!(store.register(&allocation, "v1-forged").is_err());
        assert!(allocation.path.exists());
    }

    #[test]
    fn discarded_registered_output_must_still_match_its_content_record() {
        let folder = tempfile::tempdir().unwrap();
        let mut store = CacheStore::open(folder.path(), Uuid::new_v4()).unwrap();
        let allocation = store.allocate(CacheStorage::Session).unwrap();
        fs::write(&allocation.path, b"rendered audio").unwrap();
        store.register(&allocation, "v1-source").unwrap();
        fs::write(&allocation.path, b"foreign replacement").unwrap();
        assert!(store.discard(&allocation).is_err());
        assert_eq!(fs::read(&allocation.path).unwrap(), b"foreign replacement");
    }

    #[cfg(windows)]
    #[test]
    fn windows_manifest_lease_refuses_a_concurrent_writer() {
        let folder = tempfile::tempdir().unwrap();
        let store = CacheStore::open(folder.path(), Uuid::new_v4()).unwrap();
        assert!(CacheStore::open(folder.path(), Uuid::new_v4()).is_err());
        drop(store);
        assert!(CacheStore::open(folder.path(), Uuid::new_v4()).is_ok());
    }

    #[cfg(windows)]
    #[test]
    fn windows_junction_root_and_storage_escape_are_refused() {
        fn make_junction(path: &Path, target: &Path) {
            let result = std::process::Command::new("cmd.exe")
                .args(["/C", "mklink", "/J"])
                .arg(path)
                .arg(target)
                .output()
                .unwrap();
            assert!(
                result.status.success(),
                "{}",
                String::from_utf8_lossy(&result.stderr)
            );
        }
        let folder = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let source = outside.path().join("source.wav");
        fs::write(&source, b"precious audio").unwrap();
        let root_junction = folder.path().join(CACHE_DIRECTORY);
        make_junction(&root_junction, outside.path());
        assert!(CacheStore::open(folder.path(), Uuid::new_v4()).is_err());
        fs::remove_dir(&root_junction).unwrap();
        let mut store = CacheStore::open(folder.path(), Uuid::new_v4()).unwrap();
        let escaped_storage = store.root.join("persistent");
        make_junction(&escaped_storage, outside.path());
        assert!(store.allocate(CacheStorage::Persistent).is_err());
        fs::remove_dir(&escaped_storage).unwrap();
        assert_eq!(fs::read(&source).unwrap(), b"precious audio");
    }

    #[cfg(unix)]
    #[test]
    fn symlinked_artifacts_and_roots_are_never_followed() {
        use std::os::unix::fs::symlink;
        let folder = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let source = outside.path().join("source.wav");
        fs::write(&source, b"user audio").unwrap();
        let mut store = CacheStore::open(folder.path(), Uuid::new_v4()).unwrap();
        let record = write_owned(&mut store, CacheStorage::Persistent, b"cached audio");
        fs::remove_file(&record.path).unwrap();
        symlink(&source, &record.path).unwrap();
        assert!(
            store
                .trim(&HashSet::new(), 0)
                .unwrap()
                .removed_paths
                .is_empty()
        );
        assert!(source.exists());
        let other_project = tempfile::tempdir().unwrap();
        symlink(outside.path(), other_project.path().join(CACHE_DIRECTORY)).unwrap();
        assert!(CacheStore::open(other_project.path(), Uuid::new_v4()).is_err());
    }

    #[test]
    fn clip_and_section_granularity_preserve_untouched_region_caches() {
        use crate::model::{Clip, Note, RegionRenderCache, SongSection};

        // Legacy JSON without `granularity` deserializes cleanly as Track.
        let legacy: CacheSettings =
            serde_json::from_str(r#"{"enabled":true,"idle_seconds":10}"#).unwrap();
        assert_eq!(legacy.granularity, CacheGranularity::Track);

        let (mut project, tid) = playable_project();
        let clip2 = Clip::midi(
            "Bar 2",
            4.0,
            4.0,
            vec![Note {
                pitch: 64,
                start_beat: 0.0,
                length_beats: 1.0,
                velocity: 0.8,
                string_position: None,
            }],
        );
        let c2_id = clip2.id;
        project.tracks[0].clips[0].length_beats = 4.0;
        let c1_id = project.tracks[0].clips[0].id;
        project.tracks[0].clips.push(clip2.clone());
        project.cache_settings.granularity = CacheGranularity::Clip;

        let mut planner = AutoFreezePlanner::default();
        assert_eq!(planner.next_job(&project, None, false, 0), None);
        let first = planner.next_job(&project, None, false, 5_000).unwrap();
        let AutoFreezeJob::Region(ref r1) = first else {
            panic!("Expected Region job");
        };
        assert_eq!(r1.kind, RegionCacheKind::Clip);
        assert_eq!(r1.region_id, c1_id);
        planner.mark_rendering_job(&first);
        assert_eq!(planner.state(tid), RenderState::Rendering);

        project.tracks[0].region_caches.push(RegionRenderCache {
            id: Uuid::new_v4(),
            kind: RegionCacheKind::Clip,
            region_id: c1_id,
            path: "c1.wav".into(),
            signature: r1.signature.clone(),
            start_beat: r1.start_beat,
            end_beat: r1.end_beat,
            render_end_beat: r1.end_beat + 0.5,
            storage: CacheStorage::Session,
        });
        planner.completed_job(&first, &Ok(()), 5_100);
        planner.observe(&project, None, 5_200);
        assert_eq!(planner.region_summary(tid), Some((1, 2)));

        let second = planner.next_job(&project, None, false, 6_000).unwrap();
        let AutoFreezeJob::Region(ref r2) = second else {
            panic!("Expected second clip job");
        };
        assert_eq!(r2.region_id, c2_id);
        project.tracks[0].region_caches.push(RegionRenderCache {
            id: Uuid::new_v4(),
            kind: RegionCacheKind::Clip,
            region_id: c2_id,
            path: "c2.wav".into(),
            signature: r2.signature.clone(),
            start_beat: r2.start_beat,
            end_beat: r2.end_beat,
            render_end_beat: r2.end_beat + 0.5,
            storage: CacheStorage::Session,
        });
        planner.completed_job(&second, &Ok(()), 6_100);
        planner.observe(&project, None, 6_200);
        assert_eq!(planner.region_summary(tid), Some((2, 2)));
        assert_eq!(planner.state(tid), RenderState::Cached);
        assert_eq!(planner.next_job(&project, None, false, 10_000), None);

        // Editing Clip 2 invalidates ONLY Clip 2; Clip 1 remains Cached!
        if let ClipContent::Midi { notes } = &mut project.tracks[0].clips[1].content {
            notes[0].pitch = 67;
        }
        planner.observe(&project, None, 11_000);
        assert_eq!(planner.region_summary(tid), Some((1, 2)));
        let rerun = planner.next_job(&project, None, false, 16_000).unwrap();
        assert_eq!(rerun.track_id(), tid);
        if let AutoFreezeJob::Region(cand) = rerun {
            assert_eq!(cand.region_id, c2_id);
        } else {
            panic!("Expected Clip 2 re-render");
        }

        // Section mode with sections targets Section regions cleanly.
        let s1 = SongSection::new("Verse", 0.0, 4.0);
        let s2 = SongSection::new("Chorus", 4.0, 4.0);
        let sec1 = s1.id;
        let sec2 = s2.id;
        project.sections.push(s1);
        project.sections.push(s2);
        project.cache_settings.granularity = CacheGranularity::Section;
        project.tracks[0].region_caches.clear();
        let mut sec_planner = AutoFreezePlanner::default();
        assert_eq!(sec_planner.next_job(&project, None, false, 0), None);
        let sj = sec_planner.next_job(&project, None, false, 5_000).unwrap();
        let AutoFreezeJob::Region(sc1) = sj else {
            panic!("Expected Section candidate");
        };
        assert_eq!(sc1.kind, RegionCacheKind::Section);
        assert_eq!(sc1.region_id, sec1);
        assert_ne!(sc1.region_id, sec2);
    }

    #[cfg(unix)]
    #[test]
    fn dangling_manifest_lease_link_cannot_create_an_outside_file() {
        use std::os::unix::fs::symlink;
        let folder = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let root;
        {
            let store = CacheStore::open(folder.path(), Uuid::new_v4()).unwrap();
            root = store.root.to_path_buf();
        }
        let lease = root.join("manifest.lock");
        fs::remove_file(&lease).unwrap();
        let target = outside.path().join("must-not-create.txt");
        symlink(&target, &lease).unwrap();
        assert!(CacheStore::open(folder.path(), Uuid::new_v4()).is_err());
        assert!(!target.exists());
    }
}
