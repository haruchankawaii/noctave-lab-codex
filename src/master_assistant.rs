//! Offline, explainable master-only corrections and measured master candidates.
//! Original track controls, clips and the existing master chain are preserved.
//! Loudness reuses the BS.1770-5 stereo meter; reconstructed peak uses the
//! published Annex 2 four-phase FIR at 48 kHz (192 kHz interpolation). This is
//! an engineering estimate, not a certified delivery-compliance meter.
use crate::audio;
use crate::effects::{AudioEffect, EffectKind, EffectSettings, EqBand, EqFilter, MAX_EFFECTS};
use crate::mix_assistant::{
    self, MixAnalyzer, MixMetrics, MixSettings, ReferenceProfile, TruePeakEstimator, blend_f32,
};
use crate::model::Project;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::hash::{Hash, Hasher};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

pub const SAMPLE_RATE: u32 = 48_000;
const VERSION: u32 = 1;
const PEAK_CEILING: f32 = -1.0;
const PEAK_MARGIN: f32 = 0.15;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum MasterTarget {
    Dynamic,
    #[default]
    Balanced,
    Loud,
    Aggressive,
}
impl MasterTarget {
    pub const ALL: [Self; 4] = [Self::Dynamic, Self::Balanced, Self::Loud, Self::Aggressive];
    pub fn label(self) -> &'static str {
        match self {
            Self::Dynamic => "Dynamic",
            Self::Balanced => "Balanced",
            Self::Loud => "Loud",
            Self::Aggressive => "Aggressive",
        }
    }
    /// Engineering starting points, not platform delivery requirements.
    pub fn target_lufs(self) -> f32 {
        match self {
            Self::Dynamic => -18.0,
            Self::Balanced => -14.0,
            Self::Loud => -11.0,
            Self::Aggressive => -8.0,
        }
    }
    fn limiting_budget(self) -> f32 {
        match self {
            Self::Dynamic => 1.0,
            Self::Balanced => 2.0,
            Self::Loud => 4.0,
            Self::Aggressive => 6.0,
        }
    }
    fn minimum_crest(self) -> f32 {
        match self {
            Self::Dynamic => 10.0,
            Self::Balanced => 8.0,
            Self::Loud => 6.0,
            Self::Aggressive => 4.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MasterLocks {
    pub gain: bool,
    pub eq: bool,
    pub compression: bool,
    pub saturation: bool,
    pub stereo: bool,
    pub limiter: bool,
}

fn default_match_strength() -> f32 {
    0.7
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MasterSettings {
    pub start_beat: f64,
    pub length_beats: f64,
    pub target: MasterTarget,
    pub saturation: bool,
    pub stereo_control: bool,
    pub locks: MasterLocks,
    #[serde(default)]
    pub reference: Option<ReferenceProfile>,
    #[serde(default = "default_match_strength")]
    pub match_strength: f32,
}
impl Default for MasterSettings {
    fn default() -> Self {
        Self {
            start_beat: 0.0,
            length_beats: 16.0,
            target: MasterTarget::Balanced,
            saturation: false,
            stereo_control: true,
            locks: MasterLocks::default(),
            reference: None,
            match_strength: default_match_strength(),
        }
    }
}
impl MasterSettings {
    pub fn validate(&self) -> Result<(), String> {
        if !self.match_strength.is_finite() || !(0.0..=1.0).contains(&self.match_strength) {
            return Err("Master Match Strength must be between 0.0 and 1.0".into());
        }
        if let Some(reference) = &self.reference {
            reference.validate()?;
        }
        self.mix_settings().validate()
    }
    pub fn end_beat(&self) -> f64 {
        self.start_beat + self.length_beats
    }
    fn mix_settings(&self) -> MixSettings {
        MixSettings {
            start_beat: self.start_beat,
            length_beats: self.length_beats,
            selected_track: None,
            target_peak_db: PEAK_CEILING,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum MasterChange {
    /// Append after the user's complete rack, preserving its input drive and
    /// all saved processor identities. Corrections are never inserted ahead of it.
    AppendEffect { settings: EffectSettings },
}
impl MasterChange {
    pub fn kind(&self) -> EffectKind {
        match self {
            Self::AppendEffect { settings } => settings.kind(),
        }
    }
    pub fn locked(&self, project: &Project) -> bool {
        let locks = project.master_settings.locks;
        let mix = project.master_mix_locks;
        match self.kind() {
            EffectKind::Gain => locks.gain || mix.gain,
            EffectKind::Eq => locks.eq || mix.eq,
            EffectKind::Compressor => locks.compression || mix.compression,
            EffectKind::Saturation => locks.saturation,
            EffectKind::StereoWidth => locks.stereo || mix.pan,
            EffectKind::Limiter => locks.limiter || mix.compression,
            _ => true,
        }
    }
}

#[derive(Clone, Debug)]
pub struct MasterSuggestion {
    pub id: usize,
    pub title: String,
    pub reason: String,
    pub change: MasterChange,
}
#[derive(Clone, Debug)]
pub struct MasterReport {
    pub metrics: MixMetrics,
    pub estimated_true_peak_db: Option<f32>,
    pub sample_rate: u32,
    pub suggestions: Vec<MasterSuggestion>,
    pub notes: Vec<String>,
}
#[derive(Clone, Debug)]
pub struct MasterCandidate {
    pub target: MasterTarget,
    pub changes: Vec<MasterSuggestion>,
    pub report: MasterReport,
    /// Transparent peak/target/dynamics heuristic in [0, 100]; not taste.
    pub score: f32,
    pub reasons: Vec<String>,
}
#[derive(Clone, Debug)]
pub struct MasterPreview {
    pub signature: String,
    pub project_signature: String,
    pub settings: MasterSettings,
    pub baseline: MasterReport,
    pub candidates: Vec<MasterCandidate>,
}

fn check_cancel(cancelled: &AtomicBool) -> Result<(), String> {
    if cancelled.load(Ordering::Relaxed) {
        Err("Master analysis cancelled; project and sources preserved".into())
    } else {
        Ok(())
    }
}
pub fn project_signature(project: &Project) -> String {
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    VERSION.hash(&mut hash);
    mix_assistant::project_signature(
        project,
        &project.master_settings.mix_settings(),
        SAMPLE_RATE,
    )
    .hash(&mut hash);
    serde_json::to_vec(&project.master_settings)
        .unwrap_or_default()
        .hash(&mut hash);
    format!("master-project-v{VERSION}-{:016x}", hash.finish())
}
pub fn input_signature(project: &Project, directory: &Path) -> String {
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    project_signature(project).hash(&mut hash);
    mix_assistant::input_signature(
        project,
        &project.master_settings.mix_settings(),
        directory,
        SAMPLE_RATE,
    )
    .hash(&mut hash);
    format!("master-v{VERSION}-{:016x}", hash.finish())
}

fn measure(
    project: &Project,
    directory: &Path,
    cancelled: &AtomicBool,
) -> Result<MasterReport, String> {
    check_cancel(cancelled)?;
    let settings = project.master_settings.mix_settings();
    let mut analyzer = MixAnalyzer::new(project, &settings, SAMPLE_RATE)?;
    let mut peak = TruePeakEstimator::default();
    let mut cursor = 0;
    let mut invalid = false;
    audio::analyze_mix_audio(
        project,
        directory,
        [settings.start_beat, settings.end_beat()],
        SAMPLE_RATE,
        cancelled,
        |track, offset, frames| {
            if track.is_some() {
                return;
            }
            if offset < cursor || frames.iter().flatten().any(|sample| !sample.is_finite()) {
                invalid = true;
                return;
            }
            while cursor < offset {
                peak.push([0.0; 2]);
                cursor += 1;
            }
            for frame in frames {
                peak.push(*frame);
            }
            cursor = offset + frames.len() as u64;
            analyzer.push(None, offset, frames);
        },
    )?;
    check_cancel(cancelled)?;
    if invalid {
        return Err("Master render is non-finite or out of order; no corrections generated".into());
    }
    let report = analyzer.finish();
    let mut notes: Vec<String> = report
        .notes
        .into_iter()
        .filter(|note| {
            !note.starts_with("Peak is sample peak") && !note.starts_with("Masking and placement")
        })
        .collect();
    notes.push("Reconstructed peak is a 4× BS.1770 Annex 2 FIR estimate at 48 kHz, with sample peak retained as a floor; this meter is not certified. Limiting is native sample-peak processing, followed by measured reconstructed-peak validation.".into());
    notes.push("The selected range and any rendered release tail determine these measurements. Corrections affect the complete song; validate a representative range and the final export.".into());
    Ok(MasterReport {
        metrics: report.master,
        estimated_true_peak_db: peak.finish(),
        sample_rate: SAMPLE_RATE,
        suggestions: Vec::new(),
        notes,
    })
}

fn suggestion(
    changes: &mut Vec<MasterSuggestion>,
    project: &Project,
    title: &str,
    reason: String,
    settings: EffectSettings,
) {
    let change = MasterChange::AppendEffect { settings };
    if !change.locked(project) {
        changes.push(MasterSuggestion {
            id: changes.len(),
            title: title.into(),
            reason,
            change,
        });
    }
}
fn usable(report: &MasterReport) -> bool {
    report
        .metrics
        .active_rms_db
        .is_some_and(|value| value.is_finite() && value > -60.0)
        && report.metrics.loudness_lufs.is_some_and(f32::is_finite)
        && report.estimated_true_peak_db.is_some_and(f32::is_finite)
}
fn effective_target_lufs(project: &Project, target: MasterTarget) -> f32 {
    let base = target.target_lufs();
    let strength = project.master_settings.match_strength.clamp(0.0, 1.0);
    if strength <= 0.0 {
        return base;
    }
    project
        .master_settings
        .reference
        .as_ref()
        .and_then(|r| r.metrics.loudness_lufs)
        .filter(|l| l.is_finite())
        .map_or(base, |ref_lufs| {
            blend_f32(base, ref_lufs.clamp(-24.0, -7.0), strength)
        })
}

fn propose(
    project: &Project,
    report: &MasterReport,
    target: MasterTarget,
) -> Vec<MasterSuggestion> {
    let mut changes = Vec::new();
    if !usable(report) {
        return changes;
    }
    let metrics = &report.metrics;
    let lufs = metrics.loudness_lufs.unwrap();
    let peak = report.estimated_true_peak_db.unwrap();
    let crest = metrics.crest_db.unwrap_or(0.0);
    let strength = project
        .master_settings
        .reference
        .as_ref()
        .map_or(0.0, |_| project.master_settings.match_strength.clamp(0.0, 1.0));

    if let Some(ref_profile) = &project.master_settings.reference
        && strength > 0.0
    {
        let deltas = mix_assistant::compute_reference_eq_bands(
            metrics,
            &ref_profile.metrics,
            strength,
            true,
        );
        if !deltas.is_empty() {
            let mut bands = [EqBand {
                enabled: false,
                filter: EqFilter::Bell,
                frequency_hz: 1000.0,
                gain_db: 0.0,
                q: 0.85,
            }; 8];
            let mut summary = Vec::new();
            for (slot, &(band_idx, freq, filter, gain_db, q)) in
                deltas.iter().take(8).enumerate()
            {
                bands[slot] = EqBand {
                    enabled: true,
                    filter,
                    frequency_hz: freq,
                    gain_db,
                    q,
                };
                summary.push(format!(
                    "{} ({:+.1} dB)",
                    mix_assistant::BAND_LABELS[band_idx], gain_db
                ));
            }
            suggestion(
                &mut changes,
                project,
                "Reference tonal match EQ",
                format!(
                    "Blends coarse spectral energy toward reference '{}' at {:.0}% Match Strength ({}).",
                    ref_profile.name,
                    strength * 100.0,
                    summary.join(", ")
                ),
                EffectSettings::Eq { bands },
            );
        }
    } else if let Some((band, _)) = metrics
        .bands
        .iter()
        .take(4)
        .enumerate()
        .find(|(_, energy)| **energy > 0.55)
    {
        // A broad dominant bass or mid band supports a modest cut. A spectrum is
        // never forced to match a fixed genre curve and high-frequency tilt stays intact.
        let centres = [50.0, 125.0, 315.0, 780.0];
        let mut bands = [EqBand {
            enabled: false,
            filter: EqFilter::Bell,
            frequency_hz: 1000.0,
            gain_db: 0.0,
            q: 0.7,
        }; 8];
        bands[0] = EqBand {
            enabled: true,
            filter: EqFilter::Bell,
            frequency_hz: centres[band],
            gain_db: -1.0,
            q: 0.7,
        };
        suggestion(
            &mut changes,
            project,
            "Review dominant low/mid energy",
            format!(
                "The coarse {} band holds {:.0}% of measured energy. A broad 1 dB cut is a listening hypothesis; ignore it when this balance is intentional.",
                mix_assistant::BAND_LABELS[band],
                metrics.bands[band] * 100.0
            ),
            EffectSettings::Eq { bands },
        );
    }
    if project.master_settings.saturation && target != MasterTarget::Dynamic {
        suggestion(&mut changes, project, "Optional gentle saturation", "The user enabled saturation. Add 1 dB drive at 10% wet after the saved rack; this is a character choice, not a measured defect.".into(), EffectSettings::Saturation { drive_db:1.0, mix:0.1 });
    }
    let desired_crest = project
        .master_settings
        .reference
        .as_ref()
        .and_then(|r| r.metrics.crest_db)
        .filter(|rc| rc.is_finite() && strength > 0.0)
        .map_or(target.minimum_crest() + 5.0, |ref_crest| {
            blend_f32(
                target.minimum_crest() + 5.0,
                ref_crest.max(target.minimum_crest()),
                strength,
            )
            .max(target.minimum_crest())
        });
    if crest > desired_crest && target != MasterTarget::Dynamic {
        let ratio = match target {
            MasterTarget::Balanced => 1.3,
            MasterTarget::Loud => 1.6,
            _ => 2.0,
        };
        let threshold_db = (metrics.active_rms_db.unwrap() + 6.0).clamp(-48.0, -3.0);
        suggestion(
            &mut changes,
            project,
            "Gentle transient glue",
            format!(
                "Measured crest is {crest:.1} dB (target floor {desired_crest:.1} dB). Use {ratio:.1}:1 compression with a 30 ms attack and no automatic makeup; re-rendering validates the resulting dynamics."
            ),
            EffectSettings::Compressor {
                threshold_db,
                ratio,
                attack_ms: 30.0,
                release_ms: 180.0,
                knee_db: 6.0,
                makeup_db: 0.0,
            },
        );
    }
    if project.master_settings.stereo_control
        && (metrics.correlation.is_some_and(|value| value < -0.1) || metrics.stereo_width > 0.7)
    {
        suggestion(
            &mut changes,
            project,
            "Review side-heavy stereo balance",
            format!(
                "Measured correlation is {:.2} and side energy {:.0}%. Preserve mid while reducing side to 80%; this cannot recover sound missing in mono.",
                metrics.correlation.unwrap_or(0.0),
                metrics.stereo_width * 100.0
            ),
            EffectSettings::StereoWidth { width: 0.8 },
        );
    } else if project.master_settings.stereo_control
        && let Some(ref_profile) = &project.master_settings.reference
        && strength > 0.0
        && metrics.correlation.is_some_and(|value| value >= -0.05)
    {
        let width_delta = (ref_profile.metrics.stereo_width - metrics.stereo_width) * strength;
        if width_delta.abs() >= 0.08 {
            let width = (1.0 + width_delta * 1.4).clamp(0.65, 1.35);
            suggestion(
                &mut changes,
                project,
                "Reference stereo width alignment",
                format!(
                    "Reference '{}' measures {:.0}% stereo width vs current {:.0}%. Scaled side width to {width:.2}x at {:.0}% Match Strength while preserving mono center.",
                    ref_profile.name,
                    ref_profile.metrics.stereo_width * 100.0,
                    metrics.stereo_width * 100.0,
                    strength * 100.0
                ),
                EffectSettings::StereoWidth { width },
            );
        }
    }
    let limiter_locked = MasterChange::AppendEffect {
        settings: EffectSettings::new(EffectKind::Limiter),
    }
    .locked(project);
    let budget = if limiter_locked {
        0.0
    } else {
        target
            .limiting_budget()
            .min((crest - target.minimum_crest()).max(0.0))
    };
    let goal_lufs = effective_target_lufs(project, target);
    let gain_db = (goal_lufs - lufs)
        .min(PEAK_CEILING - PEAK_MARGIN - peak + budget)
        .clamp(-24.0, 12.0);
    if gain_db.abs() >= 0.1 {
        suggestion(
            &mut changes,
            project,
            "Measured loudness drive",
            format!(
                "The range measures {lufs:.1} LUFS; {} aims for {goal_lufs:.1} LUFS. Drive is bounded to +12/−24 dB and {budget:.1} dB estimated transient reduction, limited further by the measured crest. The target may remain unattained when preserving dynamics takes priority.",
                target.label()
            ),
            EffectSettings::Gain { gain_db },
        );
    }
    let actual_gain = changes
        .iter()
        .filter_map(|change| match &change.change {
            MasterChange::AppendEffect {
                settings: EffectSettings::Gain { gain_db },
            } => Some(*gain_db),
            _ => None,
        })
        .sum::<f32>();
    if peak + actual_gain > PEAK_CEILING - PEAK_MARGIN - 0.1 {
        suggestion(
            &mut changes,
            project,
            "Control master true peaks",
            "Append native 4x BS.1770-5 true-peak stereo-linked limiting at −1.15 dBTP. Its output is re-rendered, including reconstructed intersample-peak estimation; an output trim is added only when measurement requires it.".into(),
            EffectSettings::Limiter {
                ceiling_db: PEAK_CEILING - PEAK_MARGIN,
                release_ms: 120.0,
                true_peak: true,
            },
        );
    }
    changes
}

fn validate_correction(settings: &EffectSettings) -> Result<(), String> {
    settings.validate()?;
    let bounded = match settings {
        EffectSettings::Gain { gain_db } => (-24.0..=12.0).contains(gain_db),
        EffectSettings::Eq { bands } => bands.iter().all(|band| {
            !band.enabled
                || (matches!(
                    band.filter,
                    EqFilter::Bell | EqFilter::LowShelf | EqFilter::HighShelf
                ) && (-4.5..=3.5).contains(&band.gain_db)
                    && (0.4..=2.0).contains(&band.q))
        }),
        EffectSettings::Compressor {
            threshold_db,
            ratio,
            attack_ms,
            release_ms,
            knee_db,
            makeup_db,
        } => {
            (-48.0..=-3.0).contains(threshold_db)
                && (1.0..=2.0).contains(ratio)
                && (20.0..=50.0).contains(attack_ms)
                && (100.0..=300.0).contains(release_ms)
                && (0.0..=6.0).contains(knee_db)
                && *makeup_db == 0.0
        }
        EffectSettings::Saturation { drive_db, mix } => {
            (0.0..=2.0).contains(drive_db) && (0.0..=0.15).contains(mix)
        }
        EffectSettings::StereoWidth { width } => (0.5..=1.35).contains(width),
        EffectSettings::Limiter {
            ceiling_db,
            release_ms,
            ..
        } => (-3.0..=-1.0).contains(ceiling_db) && (80.0..=250.0).contains(release_ms),
        _ => false,
    };
    if bounded {
        Ok(())
    } else {
        Err("Master correction exceeds conservative bounds".into())
    }
}
fn apply_changes(project: &Project, changes: &[MasterSuggestion]) -> Result<Project, String> {
    project.validate()?;
    if project.master_effects.len() + changes.len() > MAX_EFFECTS {
        return Err("The master rack lacks free slots for these corrections; free a slot or select fewer changes".into());
    }
    let mut ids = HashSet::new();
    let mut gain_sum = 0.0;
    for change in changes {
        if !ids.insert(change.id) {
            return Err("A master correction was selected more than once".into());
        }
        if change.change.locked(project) {
            return Err("A selected master correction is now locked; analyze again".into());
        }
        let MasterChange::AppendEffect { settings } = &change.change;
        validate_correction(settings)?;
        if let EffectSettings::Gain { gain_db } = settings {
            gain_sum += gain_db;
        }
    }
    if !(-24.0..=12.0).contains(&gain_sum) {
        return Err("Combined master gain exceeds conservative bounds".into());
    }
    let mut candidate = project.clone();
    for change in changes {
        let MasterChange::AppendEffect { settings } = &change.change;
        let mut effect = AudioEffect::new(settings.kind());
        effect.settings = settings.clone();
        candidate.master_effects.push(effect);
    }
    candidate.validate()?;
    Ok(candidate)
}

fn score(report: &MasterReport, target_lufs: f32, target: MasterTarget) -> f32 {
    if !usable(report) {
        return 0.0;
    }
    let peak = report.estimated_true_peak_db.unwrap();
    let loudness = report.metrics.loudness_lufs.unwrap();
    let crest = report.metrics.crest_db.unwrap_or(0.0);
    let peak_score = (1.0 - (peak - PEAK_CEILING).max(0.0) / 3.0).clamp(0.0, 1.0);
    let target_score = (1.0 - (loudness - target_lufs).abs() / 12.0).clamp(0.0, 1.0);
    let dynamics_score = (crest / target.minimum_crest()).clamp(0.0, 1.0);
    (50.0 * peak_score + 25.0 * target_score + 25.0 * dynamics_score).clamp(0.0, 100.0)
}

fn render_candidate(
    project: &Project,
    directory: &Path,
    baseline: &MasterReport,
    target: MasterTarget,
    cancelled: &AtomicBool,
) -> Result<MasterCandidate, String> {
    let mut changes = propose(project, baseline, target);
    let goal_lufs = effective_target_lufs(project, target);
    let strength = project
        .master_settings
        .reference
        .as_ref()
        .map_or(0.0, |_| project.master_settings.match_strength.clamp(0.0, 1.0));
    let mut reasons = vec![if let (Some(reference), true) = (
        project.master_settings.reference.as_ref(),
        strength > 0.0,
    ) {
        format!(
            "{} blends {:.0}% toward reference '{}' for a {:.1} LUFS target with a -1 dB reconstructed-peak ceiling while keeping a {:.1} dB minimum crest floor.",
            target.label(),
            strength * 100.0,
            reference.name,
            goal_lufs,
            target.minimum_crest(),
        )
    } else {
        format!(
            "{} is a {:.1} LUFS starting point with a −1 dB reconstructed-peak estimate ceiling. The score weights peak margin 50%, target proximity 25%, and crest retention 25%; it does not predict translation or taste.",
            target.label(),
            goal_lufs,
        )
    }];
    if !usable(baseline) {
        reasons.push("Silence, very quiet audio or a range lacking a complete loudness block has no dependable loudness target. No processor or gain boost is proposed.".into());
    }
    let mut rendered = apply_changes(project, &changes)?;
    let mut report = if changes.is_empty() {
        baseline.clone()
    } else {
        measure(&rendered, directory, cancelled)?
    };
    // Validate actual processed output, then attenuate after the native limiter
    // when its sample ceiling leaves reconstructed overshoot. Never increase
    // drive to chase a target after processing has reduced crest below budget.
    if let Some(peak) = report
        .estimated_true_peak_db
        .filter(|peak| *peak > PEAK_CEILING + 0.01)
    {
        let sum: f32 = changes
            .iter()
            .filter_map(|change| match &change.change {
                MasterChange::AppendEffect {
                    settings: EffectSettings::Gain { gain_db },
                } => Some(*gain_db),
                _ => None,
            })
            .sum();
        let trim = (PEAK_CEILING - PEAK_MARGIN - peak).max(-24.0 - sum);
        let before = changes.len();
        if trim < -0.01 {
            suggestion(
                &mut changes,
                project,
                "Validate reconstructed output peak",
                format!(
                    "The actual rendered master reaches an estimated {peak:.2} dB reconstructed peak. Append {trim:.2} dB output attenuation after all processors, preserving limiter input drive."
                ),
                EffectSettings::Gain { gain_db: trim },
            );
        }
        if changes.len() != before {
            rendered = apply_changes(project, &changes)?;
            report = measure(&rendered, directory, cancelled)?;
            reasons.push("A second actual render validates the output attenuation after all master processors.".into());
        }
    }
    if report
        .estimated_true_peak_db
        .is_some_and(|peak| peak > PEAK_CEILING + 0.01)
    {
        reasons.push("The measured output exceeds the reconstructed peak ceiling because corrections are locked or attenuation is at its conservative bound. This candidate is not peak-safe.".into());
    }
    if report
        .metrics
        .loudness_lufs
        .is_some_and(|value| (value - goal_lufs).abs() > 1.0)
    {
        reasons.push("The rendered loudness remains more than 1 LU from the blended target. Conservative drive, transient budgets, existing processors and locks take priority over forcing a loudness number.".into());
    }
    if baseline
        .metrics
        .crest_db
        .zip(report.metrics.crest_db)
        .is_some_and(|(before, after)| after < target.minimum_crest() && after < before - 1.0)
    {
        reasons.push("The rendered crest falls below this target's preferred dynamics. Audition the Dynamic option and remove compression or limiting when preserving transients matters more.".into());
    }
    if changes.is_empty() && usable(baseline) {
        reasons.push(
            "No unlocked evidence-backed correction is available; the saved master is retained."
                .into(),
        );
    }
    report.suggestions = changes.clone();
    check_cancel(cancelled)?;
    Ok(MasterCandidate {
        target,
        score: score(&report, goal_lufs, target),
        changes,
        report,
        reasons,
    })
}
fn generate(
    project: &Project,
    directory: &Path,
    cancelled: &AtomicBool,
    all_targets: bool,
) -> Result<MasterPreview, String> {
    check_cancel(cancelled)?;
    project.validate()?;
    project.master_settings.validate()?;
    let signature = input_signature(project, directory);
    let mut baseline = measure(project, directory, cancelled)?;
    let targets = if all_targets {
        MasterTarget::ALL.to_vec()
    } else {
        vec![project.master_settings.target]
    };
    let mut candidates = Vec::with_capacity(targets.len());
    for target in targets {
        check_cancel(cancelled)?;
        candidates.push(render_candidate(
            project, directory, &baseline, target, cancelled,
        )?);
    }
    baseline.suggestions = candidates
        .iter()
        .find(|candidate| candidate.target == project.master_settings.target)
        .map_or_else(Vec::new, |candidate| candidate.changes.clone());
    check_cancel(cancelled)?;
    if signature != input_signature(project, directory) {
        return Err(
            "Master assets or analysis context changed during rendering; analyze again".into(),
        );
    }
    Ok(MasterPreview {
        signature,
        project_signature: project_signature(project),
        settings: project.master_settings.clone(),
        baseline,
        candidates,
    })
}
pub fn analyze_cancellable(
    project: &Project,
    directory: &Path,
    cancelled: &AtomicBool,
) -> Result<MasterPreview, String> {
    generate(project, directory, cancelled, false)
}
pub fn generate_cancellable(
    project: &Project,
    directory: &Path,
    cancelled: &AtomicBool,
) -> Result<MasterPreview, String> {
    generate(project, directory, cancelled, true)
}
/// Atomic, pure application. The caller rechecks input_signature on disk,
/// creates exactly one Undo checkpoint and restores any preview transport.
pub fn apply_selected(
    project: &Project,
    preview: &MasterPreview,
    index: usize,
    selected: &[usize],
) -> Result<Project, String> {
    if preview.project_signature != project_signature(project)
        || preview.settings != project.master_settings
    {
        return Err("The measured master baseline or settings changed; analyze again".into());
    }
    let candidate = preview
        .candidates
        .get(index)
        .ok_or("The master candidate no longer exists")?;
    let mut ids = HashSet::new();
    for id in selected {
        if !ids.insert(*id) {
            return Err("A master correction was selected more than once".into());
        }
        if !candidate.changes.iter().any(|change| change.id == *id) {
            return Err("A selected master correction no longer exists".into());
        }
    }
    // Selection is a set; always retain the measured chain order so a gain
    // selection cannot accidentally move behind its validating limiter.
    let changes: Vec<_> = candidate
        .changes
        .iter()
        .filter(|change| ids.contains(&change.id))
        .cloned()
        .collect();
    apply_changes(project, &changes)
}
pub fn apply_candidate(
    project: &Project,
    preview: &MasterPreview,
    index: usize,
) -> Result<Project, String> {
    let candidate = preview
        .candidates
        .get(index)
        .ok_or("The master candidate no longer exists")?;
    let selected: Vec<_> = candidate.changes.iter().map(|change| change.id).collect();
    apply_selected(project, preview, index, &selected)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::TrackKind;

    fn fixture(directory: &Path, amplitude: f32) -> Project {
        let path = directory.join("source.wav");
        let mut writer = hound::WavWriter::create(
            &path,
            hound::WavSpec {
                channels: 2,
                sample_rate: SAMPLE_RATE,
                bits_per_sample: 32,
                sample_format: hound::SampleFormat::Float,
            },
        )
        .unwrap();
        for index in 0..48_000 {
            let phase = std::f32::consts::TAU * 997.0 * index as f32 / 48_000.0;
            let value = phase.sin() * amplitude;
            writer.write_sample(value).unwrap();
            writer.write_sample(value * 0.8).unwrap();
        }
        writer.finalize().unwrap();
        let mut project = Project::new();
        let id = project.add_track(TrackKind::Audio);
        project.add_recorded_audio(&path, id, 0.0, None).unwrap();
        project.master_settings.length_beats = 2.0;
        project
    }

    #[test]
    fn candidates_are_remeasured_peak_bounded_and_preserve_sources_and_saved_rack() {
        let directory = tempfile::tempdir().unwrap();
        let mut project = fixture(directory.path(), 0.65);
        let mut saved = AudioEffect::new(EffectKind::Gain);
        saved.settings = EffectSettings::Gain { gain_db: 6.0 };
        project.master_effects.push(saved.clone());
        project.master_settings.saturation = true;
        let before = serde_json::to_value(&project).unwrap();
        let bytes = std::fs::read(directory.path().join("source.wav")).unwrap();
        let preview =
            generate_cancellable(&project, directory.path(), &AtomicBool::new(false)).unwrap();
        assert_eq!(preview.candidates.len(), 4);
        assert!(preview.baseline.metrics.peak_db.unwrap() > 0.0);
        for (index, candidate) in preview.candidates.iter().enumerate() {
            assert_eq!(candidate.target, MasterTarget::ALL[index]);
            assert!(candidate.report.estimated_true_peak_db.unwrap() <= -0.99);
            assert!(candidate.score.is_finite());
            let applied = apply_candidate(&project, &preview, index).unwrap();
            assert_eq!(applied.master_effects[0], saved);
            assert_eq!(applied.master_gain, project.master_gain);
            assert_eq!(
                serde_json::to_value(&applied.tracks).unwrap(),
                before["tracks"]
            );
            let measured = measure(&applied, directory.path(), &AtomicBool::new(false)).unwrap();
            assert!(
                (measured.metrics.loudness_lufs.unwrap()
                    - candidate.report.metrics.loudness_lufs.unwrap())
                .abs()
                    < 0.001
            );
            assert!(
                (measured.estimated_true_peak_db.unwrap()
                    - candidate.report.estimated_true_peak_db.unwrap())
                .abs()
                    < 0.001
            );
            let mut reversed = candidate
                .changes
                .iter()
                .map(|change| change.id)
                .collect::<Vec<_>>();
            reversed.reverse();
            let reordered = apply_selected(&project, &preview, index, &reversed).unwrap();
            assert_eq!(
                reordered
                    .master_effects
                    .iter()
                    .map(|effect| &effect.settings)
                    .collect::<Vec<_>>(),
                applied
                    .master_effects
                    .iter()
                    .map(|effect| &effect.settings)
                    .collect::<Vec<_>>()
            );
        }
        assert_eq!(serde_json::to_value(&project).unwrap(), before);
        assert_eq!(
            std::fs::read(directory.path().join("source.wav")).unwrap(),
            bytes
        );
    }

    #[test]
    fn silence_locks_and_cancellation_never_manufacture_processing() {
        let directory = tempfile::tempdir().unwrap();
        let silence = fixture(directory.path(), 0.0);
        let preview =
            generate_cancellable(&silence, directory.path(), &AtomicBool::new(false)).unwrap();
        assert!(
            preview
                .candidates
                .iter()
                .all(|candidate| candidate.changes.is_empty())
        );
        assert!(preview.baseline.metrics.loudness_lufs.is_none());
        let mut locked = fixture(directory.path(), 0.7);
        locked.master_settings.locks = MasterLocks {
            gain: true,
            eq: true,
            compression: true,
            saturation: true,
            stereo: true,
            limiter: true,
        };
        locked.master_settings.saturation = true;
        let preview =
            generate_cancellable(&locked, directory.path(), &AtomicBool::new(false)).unwrap();
        assert!(
            preview
                .candidates
                .iter()
                .all(|candidate| candidate.changes.is_empty())
        );
        assert!(
            generate_cancellable(&locked, directory.path(), &AtomicBool::new(true))
                .unwrap_err()
                .contains("cancel")
        );
    }

    #[test]
    fn edits_assets_invalid_ranges_and_duplicate_selections_are_detected() {
        let directory = tempfile::tempdir().unwrap();
        let project = fixture(directory.path(), 0.1);
        let preview =
            analyze_cancellable(&project, directory.path(), &AtomicBool::new(false)).unwrap();
        let first = preview.candidates[0].changes[0].id;
        assert!(apply_selected(&project, &preview, 0, &[first, first]).is_err());
        assert!(apply_selected(&project, &preview, 0, &[usize::MAX]).is_err());
        let mut edited = project.clone();
        edited.tracks[0].gain *= 0.5;
        assert!(apply_candidate(&edited, &preview, 0).is_err());
        let mut changed = project.clone();
        changed.master_settings.locks.gain = true;
        assert!(apply_candidate(&changed, &preview, 0).is_err());
        std::fs::write(directory.path().join("source.wav"), b"changed asset").unwrap();
        assert_ne!(
            input_signature(&project, directory.path()),
            preview.signature
        );
        changed.master_settings.length_beats = 250.0;
        assert!(analyze_cancellable(&changed, directory.path(), &AtomicBool::new(false)).is_err());
        assert!(
            EffectSettings::StereoWidth { width: f32::NAN }
                .validate()
                .is_err()
        );
    }

    #[test]
    fn reconstructed_peak_catches_intersample_peaks_and_flushes_final_samples() {
        let mut meter = TruePeakEstimator::default();
        let mut sampled = 0.0_f32;
        for index in 0..9600 {
            let value = (std::f32::consts::FRAC_PI_2 * index as f32 + std::f32::consts::FRAC_PI_4)
                .sin()
                * 0.9;
            sampled = sampled.max(value.abs());
            meter.push([value, -value]);
        }
        let estimate = meter.finish().unwrap();
        assert!(
            estimate > 20.0 * sampled.log10() + 2.0,
            "{estimate} vs {sampled}"
        );
        let mut final_sample = TruePeakEstimator::default();
        final_sample.push([0.95, 0.0]);
        assert!(final_sample.finish().unwrap() >= 20.0 * 0.95_f32.log10());
        assert!(TruePeakEstimator::default().finish().is_none());
    }

    #[test]
    fn reference_track_match_strength_scales_master_proposals_and_enforces_crest_floor() {
        let directory = tempfile::tempdir().unwrap();
        let mut project = fixture(directory.path(), 0.25);

        let brickwalled_ref = ReferenceProfile {
            name: "Bright Loud Ref".into(),
            source_path: None,
            source_offset_seconds: None,
            source_sample_rate: 48_000,
            duration_seconds: 15.0,
            metrics: MixMetrics {
                peak_db: Some(-0.2),
                rms_db: Some(-6.0),
                loudness_lufs: Some(-5.0),
                crest_db: Some(4.0),
                correlation: Some(0.5),
                stereo_width: 0.42,
                bands: [0.06, 0.08, 0.10, 0.12, 0.16, 0.20, 0.18, 0.10],
                active_rms_db: Some(-6.0),
            },
            estimated_true_peak_db: Some(0.1),
        };

        project.master_settings.match_strength = -0.1;
        assert!(project.master_settings.validate().is_err());
        project.master_settings.match_strength = 1.5;
        assert!(project.master_settings.validate().is_err());
        project.master_settings.match_strength = f32::NAN;
        assert!(project.master_settings.validate().is_err());

        project.master_settings.reference = Some(brickwalled_ref);
        project.master_settings.match_strength = 0.0;
        assert!(project.master_settings.validate().is_ok());
        assert!(
            (effective_target_lufs(&project, MasterTarget::Balanced) - (-14.0)).abs() < 1e-4
        );

        project.master_settings.match_strength = 0.5;
        assert!(
            (effective_target_lufs(&project, MasterTarget::Balanced) - (-10.5)).abs() < 1e-4
        );

        project.master_settings.match_strength = 1.0;
        assert!(
            (effective_target_lufs(&project, MasterTarget::Balanced) - (-7.0)).abs() < 1e-4
        );

        let preview =
            generate_cancellable(&project, directory.path(), &AtomicBool::new(false)).unwrap();
        let balanced = preview
            .candidates
            .iter()
            .find(|c| c.target == MasterTarget::Balanced)
            .unwrap();
        assert!(
            balanced
                .reasons
                .iter()
                .any(|reason| reason.contains("Bright Loud Ref") && reason.contains("100%")),
            "expected reference blend reason in {:?}",
            balanced.reasons
        );
        for suggestion in &balanced.changes {
            let MasterChange::AppendEffect { settings } = &suggestion.change;
            validate_correction(settings).unwrap();
        }
        assert!(
            balanced
                .report
                .estimated_true_peak_db
                .is_some_and(|peak| peak <= PEAK_CEILING + 0.1),
            "true peak ceiling should hold: {:?}",
            balanced.report.estimated_true_peak_db
        );
    }
}
