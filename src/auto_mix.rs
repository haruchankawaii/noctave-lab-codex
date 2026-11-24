//! Measured, lock-respecting starting mixes. Scores are transparent engineering
//! heuristics, not a prediction of taste or a claim of subjective audio quality.
//! Section evidence informs global mixer controls; no arrangement automation or
//! source audio is created, replaced or rewritten.
use crate::audio;
use crate::effects::MAX_EFFECTS;
use crate::mix_assistant::{
    self, BAND_LABELS, MixAnalyzer, MixChange, MixReport, MixSettings, MixSuggestion,
    ReferenceProfile,
};
use crate::model::Project;
use serde::{Deserialize, Serialize};
use std::hash::{Hash, Hasher};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use uuid::Uuid;

const RATE: u32 = 48_000;
const MAX_SECTIONS: usize = 8;
const VERSION: u32 = 1;

fn default_match_strength() -> f32 {
    0.7
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AutoMixStyle {
    Natural,
    Punchy,
    Wide,
}
impl AutoMixStyle {
    pub const ALL: [Self; 3] = [Self::Natural, Self::Punchy, Self::Wide];
    pub fn label(self) -> &'static str {
        match self {
            Self::Natural => "Natural",
            Self::Punchy => "Punchy",
            Self::Wide => "Wide",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AutoMixSettings {
    pub section: Option<Uuid>,
    #[serde(default)]
    pub reference: Option<ReferenceProfile>,
    #[serde(default = "default_match_strength")]
    pub match_strength: f32,
}

impl Default for AutoMixSettings {
    fn default() -> Self {
        Self {
            section: None,
            reference: None,
            match_strength: default_match_strength(),
        }
    }
}

impl AutoMixSettings {
    pub fn validate(&self) -> Result<(), String> {
        if !self.match_strength.is_finite() || !(0.0..=1.0).contains(&self.match_strength) {
            return Err("Auto Mix Match Strength must be between 0.0 and 1.0".into());
        }
        if let Some(reference) = &self.reference {
            reference.validate()?;
        }
        Ok(())
    }
}

#[derive(Clone, Debug)]
pub struct AutoMixPreview {
    pub signature: String,
    pub settings: AutoMixSettings,
    pub baseline: MixReport,
    pub candidates: Vec<AutoMixCandidate>,
}
#[derive(Clone, Debug)]
pub struct AutoMixCandidate {
    pub style: AutoMixStyle,
    pub changes: Vec<MixSuggestion>,
    pub score: MixScore,
    pub report: MixReport,
    pub sections: Vec<SectionMixScore>,
    pub reasons: Vec<String>,
}
/// Higher is better on this explicitly limited heuristic, in [0, 100].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MixScore {
    pub total: f32,
    pub headroom: f32,
    pub masking: f32,
    pub dynamics: f32,
    pub phase: f32,
    pub intent: f32,
}
#[derive(Clone, Debug)]
pub struct SectionMixScore {
    pub section: Uuid,
    pub name: String,
    pub energy: f32,
    pub score: MixScore,
}

fn check_cancel(cancelled: &AtomicBool) -> Result<(), String> {
    if cancelled.load(Ordering::Relaxed) {
        Err("Auto Mix generation cancelled; sources and current mixer preserved".into())
    } else {
        Ok(())
    }
}

fn effective_settings(project: &Project) -> Result<MixSettings, String> {
    let mut settings = project.mix_settings.clone();
    // Auto Mix optimizes the audible mix. The assistant's single-track scope is
    // an independent review preference, even when its beat range is reused.
    settings.selected_track = None;
    if let Some(id) = project.auto_mix_settings.section {
        let section = project
            .sections
            .iter()
            .find(|section| section.id == id)
            .ok_or("The selected Auto Mix section no longer exists")?;
        settings.start_beat = section.start_beat;
        settings.length_beats = section.length_beats;
    }
    settings.validate()?;
    let start = project.seconds_at_beat(settings.start_beat);
    let end = project.seconds_at_beat(settings.end_beat());
    if !start.is_finite()
        || !end.is_finite()
        || end > 1_200.0
        || end <= start
        || end - start > 120.0 + 1e-9
    {
        return Err(
            "Auto Mix needs a range of up to 120 seconds within the first twenty minutes".into(),
        );
    }
    Ok(settings)
}

/// Includes effective scope, source/cache/plugin file metadata, controls,
/// locks, section identity/design and the generation version. The app must
/// recheck this signature before publishing, previewing or applying a candidate.
pub fn input_signature(project: &Project, directory: &Path) -> String {
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    VERSION.hash(&mut hash);
    serde_json::to_vec(&project.auto_mix_settings)
        .unwrap_or_default()
        .hash(&mut hash);
    serde_json::to_vec(&project.sections)
        .unwrap_or_default()
        .hash(&mut hash);
    match effective_settings(project) {
        Ok(settings) => {
            mix_assistant::input_signature(project, &settings, directory, RATE).hash(&mut hash)
        }
        Err(error) => {
            error.hash(&mut hash);
            mix_assistant::input_signature(project, &project.mix_settings, directory, RATE)
                .hash(&mut hash);
        }
    }
    format!("auto-mix-v{VERSION}-{:016x}", hash.finish())
}

/// Fast UI fingerprint; unlike input_signature it performs no disk reads.
/// Generation stores this in the baseline report for pure apply validation.
pub fn project_signature(project: &Project) -> String {
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    VERSION.hash(&mut hash);
    let settings = effective_settings(project).unwrap_or_else(|_| project.mix_settings.clone());
    mix_assistant::project_signature(project, &settings, RATE).hash(&mut hash);
    serde_json::to_vec(&project.auto_mix_settings)
        .unwrap_or_default()
        .hash(&mut hash);
    serde_json::to_vec(&project.sections)
        .unwrap_or_default()
        .hash(&mut hash);
    format!("auto-mix-project-v{VERSION}-{:016x}", hash.finish())
}

#[derive(Clone)]
struct SectionSpan {
    id: Uuid,
    name: String,
    energy: f32,
    settings: MixSettings,
    first: u64,
    end: u64,
}
fn section_spans(project: &Project, settings: &MixSettings) -> Result<Vec<SectionSpan>, String> {
    let first = (project.seconds_at_beat(settings.start_beat) * f64::from(RATE)).ceil() as u64;
    let mut spans = Vec::new();
    for section in &project.sections {
        if project
            .auto_mix_settings
            .section
            .is_some_and(|id| id != section.id)
        {
            continue;
        }
        let start = section.start_beat.max(settings.start_beat);
        let end = (section.start_beat + section.length_beats).min(settings.end_beat());
        if end <= start {
            continue;
        }
        let mut section_settings = settings.clone();
        section_settings.start_beat = start;
        section_settings.length_beats = end - start;
        let frame_start = (project.seconds_at_beat(start) * f64::from(RATE)).ceil() as u64;
        let frame_end = (project.seconds_at_beat(end) * f64::from(RATE)).ceil() as u64;
        if frame_end <= frame_start {
            continue;
        }
        spans.push(SectionSpan {
            id: section.id,
            name: section.name.clone(),
            energy: section.design.energy,
            settings: section_settings,
            first: frame_start - first,
            end: frame_end - first,
        });
    }
    if spans.len() > MAX_SECTIONS {
        return Err("Auto Mix supports up to eight intersecting sections; shorten the range or select one section".into());
    }
    Ok(spans)
}

struct Measurements {
    report: MixReport,
    sections: Vec<MixReport>,
}
fn measure(
    project: &Project,
    directory: &Path,
    settings: &MixSettings,
    spans: &[SectionSpan],
    cancelled: &AtomicBool,
) -> Result<Measurements, String> {
    check_cancel(cancelled)?;
    let mut analyzer = MixAnalyzer::new(project, settings, RATE)?;
    let mut sections = spans
        .iter()
        .map(|span| MixAnalyzer::new(project, &span.settings, RATE))
        .collect::<Result<Vec<_>, _>>()?;
    audio::analyze_mix_audio(
        project,
        directory,
        [settings.start_beat, settings.end_beat()],
        RATE,
        cancelled,
        |track, offset, frames| {
            analyzer.push(track, offset, frames);
            let end = offset + frames.len() as u64;
            for (span, analyzer) in spans.iter().zip(&mut sections) {
                let start = offset.max(span.first);
                let stop = end.min(span.end);
                if stop > start {
                    analyzer.push(
                        track,
                        start - span.first,
                        &frames[(start - offset) as usize..(stop - offset) as usize],
                    );
                }
            }
        },
    )?;
    check_cancel(cancelled)?;
    let mut report = analyzer.finish();
    report.signature = mix_assistant::input_signature(project, settings, directory, RATE);
    let mut reports = Vec::with_capacity(sections.len());
    for analyzer in sections {
        check_cancel(cancelled)?;
        reports.push(analyzer.finish());
    }
    check_cancel(cancelled)?;
    Ok(Measurements {
        report,
        sections: reports,
    })
}

fn section_energy(spans: &[SectionSpan], reports: &[MixReport]) -> f32 {
    let mut sum = 0.0;
    let mut weight = 0.0;
    for (span, report) in spans.iter().zip(reports) {
        if report.master.active_rms_db.is_none() {
            continue;
        }
        let duration = (span.end - span.first) as f32;
        sum += span.energy * duration;
        weight += duration;
    }
    if weight > 0.0 { sum / weight } else { 0.5 }
}

fn style_changes(
    baseline: &MixReport,
    style: AutoMixStyle,
    energy: f32,
    project: &Project,
) -> Vec<MixSuggestion> {
    let settings = &project.auto_mix_settings;
    let strength = settings
        .reference
        .as_ref()
        .map_or(0.0, |_| settings.match_strength.clamp(0.0, 1.0));
    let style_scale = match style {
        AutoMixStyle::Natural => 0.65,
        AutoMixStyle::Punchy => 0.85,
        AutoMixStyle::Wide => 1.0,
    } * strength;
    let width_delta = settings
        .reference
        .as_ref()
        .filter(|_| strength > 0.0)
        .map_or(0.0, |r| {
            (r.metrics.stereo_width - baseline.master.stereo_width) * style_scale
        });

    let mut out: Vec<MixSuggestion> = baseline
        .suggestions
        .iter()
        .filter_map(|suggestion| {
            let included = match suggestion.change {
                MixChange::Gain { .. } | MixChange::Eq { .. } => true,
                MixChange::Compression { .. } => style == AutoMixStyle::Punchy,
                MixChange::Pan { .. } => style == AutoMixStyle::Wide,
            };
            if !included {
                return None;
            }
            let mut suggestion = suggestion.clone();
            match &mut suggestion.change {
                MixChange::Eq { gain_db, .. } if style == AutoMixStyle::Natural => {
                    *gain_db *= 0.6 + 0.2 * (1.0 - energy);
                    suggestion
                        .reason
                        .push_str(" Natural uses a smaller cut to preserve the current tone.");
                }
                MixChange::Compression {
                    attack_ms,
                    release_ms,
                    ..
                } => {
                    *attack_ms = 25.0 + 15.0 * energy;
                    *release_ms = 220.0 - 80.0 * energy;
                    suggestion.reason.push_str(" Punchy keeps a slow attack and no makeup gain; section energy informs the timing, and actual rendering checks the result.");
                }
                MixChange::Pan { pan } => {
                    let spread_scale = (1.0 + width_delta * 1.4).clamp(0.75, 1.35);
                    *pan = (pan.signum() * (0.15 + 0.15 * energy) * spread_scale)
                        .clamp(-0.35, 0.35);
                    suggestion.reason.push_str(
                        " Wide keeps placement gentle; section energy informs its depth.",
                    );
                }
                _ => {}
            }
            Some(suggestion)
        })
        .collect();

    if let Some(ref_profile) = &settings.reference
        && style_scale > 0.0
    {
        let has_master_eq = out
            .iter()
            .any(|s| s.track.is_none() && matches!(s.change, MixChange::Eq { .. }));
        let free_slots = MAX_EFFECTS.saturating_sub(project.master_effects.len());
        if !has_master_eq && !project.master_mix_locks.eq && free_slots >= 2 {
            let deltas = mix_assistant::compute_reference_eq_bands(
                &baseline.master,
                &ref_profile.metrics,
                style_scale,
                false,
            );
            if let Some(&(band_idx, freq, _, gain_db, q)) = deltas.first() {
                let next_id = out.iter().map(|s| s.id).max().map_or(0, |m| m + 1);
                out.push(MixSuggestion {
                    id: next_id,
                    track: None,
                    title: format!("Reference tonal trim ({})", BAND_LABELS[band_idx]),
                    reason: format!(
                        "Reference '{}' has less relative {} energy; gentle {:.1} dB trim scaled by {:.0}% Match Strength without headroom boost.",
                        ref_profile.name,
                        BAND_LABELS[band_idx],
                        gain_db,
                        strength * 100.0
                    ),
                    change: MixChange::Eq {
                        frequency_hz: freq,
                        gain_db: gain_db.clamp(-5.5, -0.45),
                        q,
                    },
                });
            }
        }
    }
    out
}

fn apply_changes(
    project: &Project,
    baseline: &MixReport,
    changes: &[MixSuggestion],
) -> Result<Project, String> {
    if changes.is_empty() {
        return Ok(project.clone());
    }
    let mut selected_report = baseline.clone();
    selected_report.suggestions = changes.to_vec();
    let selected: Vec<_> = changes.iter().map(|change| change.id).collect();
    mix_assistant::apply_selected(project, &selected_report, &selected)
}

fn percent(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0.0, 100.0)
    } else {
        0.0
    }
}
fn score_report(
    report: &MixReport,
    baseline: &MixReport,
    style: AutoMixStyle,
    seconds: f32,
) -> MixScore {
    let peak = report
        .tracks
        .iter()
        .filter_map(|track| track.metrics.peak_db)
        .chain(report.master.peak_db)
        .reduce(f32::max);
    let headroom = peak.map_or(100.0, |peak| {
        percent(100.0 - (peak - report.settings.target_peak_db).max(0.0) * 12.0)
    });
    let window_count = (seconds * 10.0).max(1.0);
    // This diagnostic is based on genuinely concurrent filter-band evidence.
    // Locked pairs still contribute; no claim is made about perceptual masking.
    let overlap = report
        .masking
        .iter()
        .map(|pair| pair.overlap * (pair.windows as f32 / window_count).min(1.0).sqrt())
        .sum::<f32>();
    let masking = percent(100.0 - overlap * 25.0);
    let original_crest = baseline.master.crest_db.unwrap_or(0.0);
    let target_crest = if style == AutoMixStyle::Punchy {
        original_crest.clamp(9.0, 18.0)
    } else {
        original_crest
    };
    let dynamics = report.master.crest_db.map_or(100.0, |crest| {
        percent(100.0 - (crest - target_crest).abs() * 5.0)
    });
    let correlation = report
        .tracks
        .iter()
        .filter_map(|track| track.metrics.correlation)
        .chain(report.master.correlation)
        .reduce(f32::min);
    let phase = correlation.map_or(100.0, |correlation| {
        percent(100.0 + correlation.min(0.0) * 100.0)
    });
    let mut delta = Vec::new();
    for track in &report.tracks {
        let before = baseline
            .tracks
            .iter()
            .find(|before| before.track == track.track);
        if let Some((after, before)) = track
            .metrics
            .active_rms_db
            .zip(before.and_then(|before| before.metrics.active_rms_db))
        {
            delta.push(after - before);
        }
    }
    let spread = if delta.len() > 1 {
        let mean = delta.iter().sum::<f32>() / delta.len() as f32;
        delta.iter().map(|value| (value - mean).abs()).sum::<f32>() / delta.len() as f32
    } else {
        0.0
    };
    let silence = baseline.master.active_rms_db.is_some() && report.master.active_rms_db.is_none();
    let intent = if silence {
        0.0
    } else {
        percent(100.0 - spread * 5.0)
    };
    MixScore {
        total: if silence {
            0.0
        } else {
            percent(
                headroom * 0.35 + masking * 0.20 + dynamics * 0.15 + phase * 0.15 + intent * 0.15,
            )
        },
        headroom,
        masking,
        dynamics,
        phase,
        intent,
    }
}

fn blend(left: MixScore, right: MixScore, amount: f32) -> MixScore {
    let mix = |a: f32, b: f32| percent(a * (1.0 - amount) + b * amount);
    MixScore {
        total: mix(left.total, right.total),
        headroom: mix(left.headroom, right.headroom),
        masking: mix(left.masking, right.masking),
        dynamics: mix(left.dynamics, right.dynamics),
        phase: mix(left.phase, right.phase),
        intent: mix(left.intent, right.intent),
    }
}
fn score_sections(
    spans: &[SectionSpan],
    after: &[MixReport],
    before: &[MixReport],
    style: AutoMixStyle,
) -> Vec<SectionMixScore> {
    spans
        .iter()
        .zip(after)
        .zip(before)
        .map(|((span, after), before)| SectionMixScore {
            section: span.id,
            name: span.name.clone(),
            energy: span.energy,
            score: score_report(
                after,
                before,
                style,
                (span.end - span.first) as f32 / RATE as f32,
            ),
        })
        .collect()
}
fn with_section_score(score: MixScore, sections: &[SectionMixScore]) -> MixScore {
    if sections.is_empty() {
        return score;
    }
    let mut result = MixScore::default();
    let weight: f32 = sections.iter().map(|section| 0.5 + section.energy).sum();
    for section in sections {
        let contribution = (0.5 + section.energy) / weight;
        result.total += section.score.total * contribution;
        result.headroom += section.score.headroom * contribution;
        result.masking += section.score.masking * contribution;
        result.dynamics += section.score.dynamics * contribution;
        result.phase += section.score.phase * contribution;
        result.intent += section.score.intent * contribution;
    }
    blend(score, result, 0.4)
}

/// Measure the current graph and three explainable candidate graphs. Every
/// candidate is rendered through the actual native/VST/frozen DSP graph.
/// Section measurements reuse those callbacks rather than rendering sections
/// individually. Completion performs another disk/input signature check.
pub fn generate_cancellable(
    project: &Project,
    directory: &Path,
    cancelled: &AtomicBool,
) -> Result<AutoMixPreview, String> {
    check_cancel(cancelled)?;
    project.validate()?;
    project.auto_mix_settings.validate()?;
    let settings = effective_settings(project)?;
    let spans = section_spans(project, &settings)?;
    let signature = input_signature(project, directory);
    let mut baseline = measure(project, directory, &settings, &spans, cancelled)?;
    baseline.report.signature = project_signature(project);
    let energy = section_energy(&spans, &baseline.sections);
    let mut candidates = Vec::new();
    for style in AutoMixStyle::ALL {
        check_cancel(cancelled)?;
        let mut changes = style_changes(&baseline.report, style, energy, project);
        let mut candidate = apply_changes(project, &baseline.report, &changes)
            .map_err(|error| format!("{} candidate unavailable: {error}", style.label()))?;
        let mut measured = measure(&candidate, directory, &settings, &spans, cancelled)?;
        let mut reasons = vec![format!(
            "{} uses only measured, unlocked corrections. Scores are headroom/overlap/dynamics/phase/intent heuristics; listen before applying.",
            style.label()
        )];
        if let Some(ref_profile) = &project.auto_mix_settings.reference
            && project.auto_mix_settings.match_strength > 0.0
        {
            reasons.push(format!(
                "Reference guide '{}' applied at {:.0}% Match Strength (preserving mix locks and headroom).",
                ref_profile.name,
                project.auto_mix_settings.match_strength * 100.0
            ));
        }
        if settings.selected_track.is_none()
            && !project.master_mix_locks.gain
            && let Some(peak) = measured
                .report
                .master
                .peak_db
                .filter(|peak| *peak > settings.target_peak_db + 0.2)
        {
            let additional_db = settings.target_peak_db - peak - 0.05;
            let existing = changes.iter().position(|change| {
                change.track.is_none() && matches!(change.change, MixChange::Gain { .. })
            });
            let adjusted = if let Some(index) = existing {
                // The baseline trim may no longer suffice after EQ or panning
                // changes phase cancellation between sources. Adjust the one
                // proposed output trim instead of consuming another rack slot.
                let MixChange::Gain { delta_db } = &mut changes[index].change else {
                    unreachable!("The existing correction is a master gain")
                };
                let updated = (*delta_db + additional_db).max(-24.0);
                let adjusted = updated < *delta_db;
                *delta_db = updated;
                if adjusted {
                    changes[index].reason.push_str(&format!(
                        " The rendered {} candidate reaches {peak:.1} dBFS after its other corrections; refine this same output trim to {updated:.1} dB, preserving master input drive.",
                        style.label()
                    ));
                }
                adjusted
            } else {
                if candidate.master_effects.len() >= MAX_EFFECTS {
                    return Err(format!(
                        "{} candidate needs output headroom, but the master rack has no free slot",
                        style.label()
                    ));
                }
                let delta_db = additional_db.max(-24.0);
                let id = changes
                    .iter()
                    .map(|change| change.id)
                    .max()
                    .map_or(0, |id| id + 1);
                changes.push(MixSuggestion { id, track: None, title: "Validate candidate output headroom".into(),
                    reason: format!("The rendered {} candidate still reaches {peak:.1} dBFS. Append {delta_db:.1} dB output trim after the complete master rack, preserving its input drive.", style.label()),
                    change: MixChange::Gain { delta_db } });
                true
            };
            if adjusted {
                candidate = apply_changes(project, &baseline.report, &changes)?;
                measured = measure(&candidate, directory, &settings, &spans, cancelled)?;
                reasons
                    .push("A second actual render validates the post-master headroom trim.".into());
            }
        }
        if changes.is_empty() {
            reasons.push("No evidence-backed corrections apply to this style; the current mixer is retained.".into());
        }
        if style == AutoMixStyle::Punchy
            && !changes
                .iter()
                .any(|change| matches!(change.change, MixChange::Compression { .. }))
        {
            reasons.push("No measured transient-control recommendation was available; compression was not added.".into());
        }
        if style == AutoMixStyle::Wide
            && !changes
                .iter()
                .any(|change| matches!(change.change, MixChange::Pan { .. }))
        {
            reasons.push("No suitable narrow, concurrent unlocked pair was found; existing stereo placement is retained.".into());
        }
        if measured
            .report
            .master
            .peak_db
            .is_some_and(|peak| peak > settings.target_peak_db + 0.2)
        {
            reasons.push("The rendered candidate retains excess headroom risk because of locks, scope or the conservative attenuation bound. The score reports that limitation.".into());
        }
        if !spans.is_empty() {
            reasons.push(format!("{} section measurements inform global mixer controls and 40% of the score; section energy weights the context. Section loudness filters start fresh at each section boundary.", spans.len()));
        }
        if project.auto_mix_settings.section.is_some() {
            reasons.push("This candidate is measured on the selected section and changes global mixer controls throughout the song. Clips, notes and section boundaries remain intact.".into());
        }
        let sections = score_sections(&spans, &measured.sections, &baseline.sections, style);
        let seconds = project.seconds_between(settings.start_beat, settings.end_beat()) as f32;
        let score = with_section_score(
            score_report(&measured.report, &baseline.report, style, seconds),
            &sections,
        );
        check_cancel(cancelled)?;
        candidates.push(AutoMixCandidate {
            style,
            changes,
            score,
            report: measured.report,
            sections,
            reasons,
        });
    }
    check_cancel(cancelled)?;
    if signature != input_signature(project, directory) {
        return Err(
            "Audio assets or Auto Mix context changed during generation; generate again".into(),
        );
    }
    Ok(AutoMixPreview {
        signature,
        settings: project.auto_mix_settings.clone(),
        baseline: baseline.report,
        candidates,
    })
}

/// Pure, atomic candidate application. The app owns disk-signature validation,
/// its single Undo checkpoint and playback restoration. Locks are rechecked by
/// the Mix Assistant correction API; no source or arrangement edit is made.
pub fn apply_candidate(
    project: &Project,
    preview: &AutoMixPreview,
    index: usize,
) -> Result<Project, String> {
    project.validate()?;
    if preview.baseline.signature != project_signature(project) {
        return Err("The measured Auto Mix baseline changed; generate again".into());
    }
    if preview.settings != project.auto_mix_settings
        || preview.baseline.settings != effective_settings(project)?
    {
        return Err("Auto Mix settings changed; generate again".into());
    }
    let candidate = preview
        .candidates
        .get(index)
        .ok_or("The selected Auto Mix candidate no longer exists")?;
    apply_changes(project, &preview.baseline, &candidate.changes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effects::{AudioEffect, EffectKind};
    use crate::mix_assistant::MixLocks;
    use crate::model::{SongSection, TrackKind};

    fn fixture(directory: &Path) -> (Project, std::path::PathBuf) {
        let path = directory.join("auto-mix-source.wav");
        let mut writer = hound::WavWriter::create(
            &path,
            hound::WavSpec {
                channels: 2,
                sample_rate: RATE,
                bits_per_sample: 32,
                sample_format: hound::SampleFormat::Float,
            },
        )
        .unwrap();
        for index in 0..24_000 {
            let mut sample =
                (std::f32::consts::TAU * 800.0 * index as f32 / RATE as f32).sin() * 0.12;
            if index == 6_000 || index == 18_000 {
                sample = 0.9;
            }
            writer.write_sample(sample).unwrap();
            writer.write_sample(sample).unwrap();
        }
        writer.finalize().unwrap();
        let mut project = Project::new();
        project.mix_settings.length_beats = 1.0;
        for name in ["Guitar one", "Guitar two"] {
            let id = project.add_track(TrackKind::Audio);
            project.add_recorded_audio(&path, id, 0.0, None).unwrap();
            let track = project.find_track_mut(id).unwrap();
            track.name = name.into();
            track.role = Some("guitar".into());
        }
        let mut verse = SongSection::new("Verse", 0.0, 0.5);
        verse.design.energy = 0.2;
        let mut chorus = SongSection::new("Chorus", 0.5, 0.5);
        chorus.design.energy = 0.8;
        project.sections = vec![verse, chorus];
        (project, path)
    }

    fn unchanged_sources(before: &Project, after: &Project) {
        assert_eq!(before.id, after.id);
        assert_eq!(before.sections, after.sections);
        assert_eq!(before.tracks.len(), after.tracks.len());
        for (before, after) in before.tracks.iter().zip(&after.tracks) {
            assert_eq!(before.id, after.id);
            assert_eq!(
                serde_json::to_value(&before.clips).unwrap(),
                serde_json::to_value(&after.clips).unwrap()
            );
            assert_eq!(
                serde_json::to_value(&before.plugin).unwrap(),
                serde_json::to_value(&after.plugin).unwrap()
            );
            assert_eq!(before.native_instrument, after.native_instrument);
            assert_eq!(before.mix_locks, after.mix_locks);
            assert_eq!(before.gain == 0.0, after.gain == 0.0);
        }
    }

    #[test]
    fn auto_mix_candidates_are_remeasured_distinct_and_preserve_sources() {
        let directory = tempfile::tempdir().unwrap();
        let (project, path) = fixture(directory.path());
        let original = std::fs::read(&path).unwrap();
        let original_model = serde_json::to_value(&project).unwrap();
        let preview =
            generate_cancellable(&project, directory.path(), &AtomicBool::new(false)).unwrap();
        assert_eq!(preview.candidates.len(), 3);
        assert_eq!(preview.baseline.signature, project_signature(&project));
        assert!(preview.baseline.master.peak_db.unwrap() > 0.0);
        assert!(!preview.baseline.masking.is_empty());
        for (index, candidate) in preview.candidates.iter().enumerate() {
            assert_eq!(candidate.style, AutoMixStyle::ALL[index]);
            assert!(
                candidate.report.master.peak_db.unwrap()
                    <= project.mix_settings.target_peak_db + 0.2
            );
            assert_eq!(candidate.sections.len(), 2);
            for score in [
                candidate.score.total,
                candidate.score.headroom,
                candidate.score.masking,
                candidate.score.dynamics,
                candidate.score.phase,
                candidate.score.intent,
            ] {
                assert!(score.is_finite() && (0.0..=100.0).contains(&score));
            }
            let applied = apply_candidate(&project, &preview, index).unwrap();
            unchanged_sources(&project, &applied);
            let settings = effective_settings(&project).unwrap();
            let spans = section_spans(&project, &settings).unwrap();
            let measured = measure(
                &applied,
                directory.path(),
                &settings,
                &spans,
                &AtomicBool::new(false),
            )
            .unwrap();
            assert!(
                (measured.report.master.peak_db.unwrap()
                    - candidate.report.master.peak_db.unwrap())
                .abs()
                    < 0.001,
                "Published score must describe the exact applied candidate"
            );
        }
        assert!(!preview.candidates[0].changes.iter().any(|change| matches!(
            change.change,
            MixChange::Compression { .. } | MixChange::Pan { .. }
        )));
        assert!(
            preview.candidates[1]
                .changes
                .iter()
                .any(|change| matches!(change.change, MixChange::Compression { .. }))
        );
        assert!(
            preview.candidates[2]
                .changes
                .iter()
                .any(|change| matches!(change.change, MixChange::Pan { .. }))
        );
        assert_eq!(std::fs::read(path).unwrap(), original);
        assert_eq!(serde_json::to_value(&project).unwrap(), original_model);
    }

    #[test]
    fn auto_mix_keeps_locked_components_and_reports_locked_problems() {
        let directory = tempfile::tempdir().unwrap();
        let (mut project, _) = fixture(directory.path());
        let locks = MixLocks {
            gain: true,
            eq: true,
            compression: true,
            pan: true,
        };
        for track in &mut project.tracks {
            track.mix_locks = locks;
        }
        project.master_mix_locks = locks;
        let preview =
            generate_cancellable(&project, directory.path(), &AtomicBool::new(false)).unwrap();
        assert!(
            !preview.baseline.masking.is_empty(),
            "Locks do not hide measured overlap"
        );
        for (index, candidate) in preview.candidates.iter().enumerate() {
            assert!(candidate.changes.is_empty());
            assert!(candidate.score.headroom < 100.0);
            assert!(candidate.score.masking < 100.0);
            let applied = apply_candidate(&project, &preview, index).unwrap();
            assert_eq!(
                serde_json::to_value(&applied).unwrap(),
                serde_json::to_value(&project).unwrap()
            );
        }
    }

    #[test]
    fn auto_mix_section_scope_measures_section_and_rejects_stale_context() {
        let directory = tempfile::tempdir().unwrap();
        let (mut project, _) = fixture(directory.path());
        project.auto_mix_settings.section = Some(project.sections[1].id);
        let preview =
            generate_cancellable(&project, directory.path(), &AtomicBool::new(false)).unwrap();
        assert_eq!(preview.baseline.settings.start_beat, 0.5);
        assert_eq!(preview.baseline.settings.length_beats, 0.5);
        assert!(
            preview
                .candidates
                .iter()
                .all(|candidate| candidate.sections.len() == 1)
        );
        assert!(preview.candidates.iter().all(|candidate| {
            candidate
                .reasons
                .iter()
                .any(|reason| reason.contains("global mixer controls throughout"))
        }));
        let signature = input_signature(&project, directory.path());
        project.sections[1].design.energy = 0.1;
        assert_ne!(input_signature(&project, directory.path()), signature);
        assert!(
            apply_candidate(&project, &preview, 0)
                .unwrap_err()
                .contains("baseline changed")
        );
        project.sections[1].design.energy = 0.8;
        project.tracks[0].mix_locks.gain = true;
        assert!(apply_candidate(&project, &preview, 0).is_err());
    }

    #[test]
    fn auto_mix_uses_the_whole_mix_without_changing_assistant_track_scope() {
        let directory = tempfile::tempdir().unwrap();
        let (mut project, _) = fixture(directory.path());
        project.mix_settings.selected_track = Some(project.tracks[0].id);
        let assistant_settings = project.mix_settings.clone();
        let outside_assistant_scope = project.tracks[1].id;
        let preview =
            generate_cancellable(&project, directory.path(), &AtomicBool::new(false)).unwrap();
        assert_eq!(preview.baseline.settings.selected_track, None);
        for (index, candidate) in preview.candidates.iter().enumerate() {
            assert!(candidate.changes.iter().any(|change| {
                change.track == Some(outside_assistant_scope)
                    && matches!(change.change, MixChange::Gain { .. })
            }));
            let applied = apply_candidate(&project, &preview, index).unwrap();
            assert_eq!(applied.mix_settings, assistant_settings);
        }
        assert_eq!(project.mix_settings, assistant_settings);
    }

    fn cancelling_sources(directory: &Path) -> Project {
        let mut project = Project::new();
        project.mix_settings.length_beats = 2.0;
        project.master_gain = 16.0;
        // One slot remains for the single proposed master trim. Source peaks
        // already have headroom, but their partial cancellation changes when
        // Wide pans them apart or a masking EQ changes the quieter source.
        project.master_effects = (0..MAX_EFFECTS - 1)
            .map(|_| AudioEffect::new(EffectKind::Gain))
            .collect();
        for (index, amplitude) in [0.25, -0.20].into_iter().enumerate() {
            let path = directory.join(format!("cancelling-guitar-{index}.wav"));
            let mut writer = hound::WavWriter::create(
                &path,
                hound::WavSpec {
                    channels: 2,
                    sample_rate: RATE,
                    bits_per_sample: 32,
                    sample_format: hound::SampleFormat::Float,
                },
            )
            .unwrap();
            for frame in 0..RATE {
                let value =
                    (std::f32::consts::TAU * 780.0 * frame as f32 / RATE as f32).sin() * amplitude;
                writer.write_sample(value).unwrap();
                writer.write_sample(value).unwrap();
            }
            writer.finalize().unwrap();
            let id = project.add_track(TrackKind::Audio);
            project.add_recorded_audio(&path, id, 0.0, None).unwrap();
            let track = project.find_track_mut(id).unwrap();
            track.name = format!("Guitar {index}");
            track.role = Some("guitar".into());
        }
        project
    }

    fn master_trim(changes: &[MixSuggestion]) -> f32 {
        let trims: Vec<_> = changes
            .iter()
            .filter_map(|change| match change.change {
                MixChange::Gain { delta_db } if change.track.is_none() => Some(delta_db),
                _ => None,
            })
            .collect();
        assert_eq!(trims.len(), 1, "Reuse exactly one output-trim correction");
        trims[0]
    }

    #[test]
    fn auto_mix_refines_existing_master_trim_after_cancellation_changes() {
        let directory = tempfile::tempdir().unwrap();
        let project = cancelling_sources(directory.path());
        let preview =
            generate_cancellable(&project, directory.path(), &AtomicBool::new(false)).unwrap();
        let baseline_trim = master_trim(&preview.baseline.suggestions);
        let wide = &preview.candidates[2];
        assert!(
            wide.changes
                .iter()
                .any(|change| matches!(change.change, MixChange::Pan { .. }))
        );
        assert!(master_trim(&wide.changes) < baseline_trim - 1.0);
        assert!(wide.report.master.peak_db.unwrap() <= project.mix_settings.target_peak_db + 0.2);
        assert!(
            wide.reasons
                .iter()
                .any(|reason| reason.contains("second actual render"))
        );
        let applied = apply_candidate(&project, &preview, 2).unwrap();
        assert_eq!(applied.master_effects.len(), MAX_EFFECTS);
        assert_eq!(project.master_effects.len(), MAX_EFFECTS - 1);
        let settings = effective_settings(&project).unwrap();
        let measured = measure(
            &applied,
            directory.path(),
            &settings,
            &[],
            &AtomicBool::new(false),
        )
        .unwrap();
        assert!(
            (measured.report.master.peak_db.unwrap() - wide.report.master.peak_db.unwrap()).abs()
                < 0.001
        );
    }

    #[test]
    fn auto_mix_existing_trim_keeps_the_total_attenuation_bound() {
        let directory = tempfile::tempdir().unwrap();
        let mut project = cancelling_sources(directory.path());
        project.mix_settings.target_peak_db = -24.0;
        // Prevent source-fader changes so the candidate must preserve the
        // partially cancelling source balance and respect the master bound.
        for track in &mut project.tracks {
            track.mix_locks.gain = true;
        }
        project.master_effects[0].settings = crate::effects::EffectSettings::Gain { gain_db: 6.0 };
        let preview =
            generate_cancellable(&project, directory.path(), &AtomicBool::new(false)).unwrap();
        assert_eq!(master_trim(&preview.baseline.suggestions), -24.0);
        for (index, candidate) in preview.candidates.iter().enumerate() {
            assert_eq!(master_trim(&candidate.changes), -24.0);
            assert!(
                candidate.report.master.peak_db.unwrap()
                    > project.mix_settings.target_peak_db + 0.2
            );
            assert!(
                candidate
                    .reasons
                    .iter()
                    .any(|reason| reason.contains("conservative attenuation bound"))
            );
            assert_eq!(
                apply_candidate(&project, &preview, index)
                    .unwrap()
                    .master_effects
                    .len(),
                MAX_EFFECTS
            );
        }
    }

    #[test]
    fn auto_mix_cancellation_and_full_rack_fail_without_partial_edits() {
        let directory = tempfile::tempdir().unwrap();
        let (mut project, path) = fixture(directory.path());
        let bytes = std::fs::read(&path).unwrap();
        assert!(
            generate_cancellable(&project, directory.path(), &AtomicBool::new(true))
                .unwrap_err()
                .contains("cancelled")
        );
        project.tracks[0].effects = (0..MAX_EFFECTS)
            .map(|_| AudioEffect::new(EffectKind::Gain))
            .collect();
        project.tracks[1].effects = (0..MAX_EFFECTS)
            .map(|_| AudioEffect::new(EffectKind::Gain))
            .collect();
        let original = serde_json::to_value(&project).unwrap();
        assert!(
            generate_cancellable(&project, directory.path(), &AtomicBool::new(false))
                .unwrap_err()
                .contains("unavailable")
        );
        assert_eq!(serde_json::to_value(&project).unwrap(), original);
        assert_eq!(std::fs::read(path).unwrap(), bytes);
    }

    #[test]
    fn auto_mix_section_count_missing_section_and_duration_are_bounded() {
        let directory = tempfile::tempdir().unwrap();
        let (mut project, _) = fixture(directory.path());
        project.sections = (0..9)
            .map(|index| SongSection::new(format!("Part {index}"), 0.0, 1.0))
            .collect();
        assert!(
            generate_cancellable(&project, directory.path(), &AtomicBool::new(false))
                .unwrap_err()
                .contains("eight")
        );
        project.auto_mix_settings.section = Some(Uuid::new_v4());
        assert!(generate_cancellable(&project, directory.path(), &AtomicBool::new(false)).is_err());
        project.auto_mix_settings.section = None;
        project.mix_settings.length_beats = 242.0;
        assert!(
            generate_cancellable(&project, directory.path(), &AtomicBool::new(false))
                .unwrap_err()
                .contains("120 seconds")
        );
    }

    #[test]
    fn reference_profile_guides_subtractive_tonal_trim_and_stereo_spread_with_match_strength() {
        let directory = tempfile::tempdir().unwrap();
        let (mut project, _) = fixture(directory.path());

        let warm_wide_ref = ReferenceProfile {
            name: "Warm Wide Master".into(),
            source_path: None,
            source_offset_seconds: None,
            source_sample_rate: 48_000,
            duration_seconds: 18.0,
            metrics: mix_assistant::MixMetrics {
                peak_db: Some(-1.0),
                rms_db: Some(-12.0),
                loudness_lufs: Some(-12.0),
                crest_db: Some(9.0),
                correlation: Some(0.55),
                stereo_width: 0.42,
                bands: [0.34, 0.24, 0.14, 0.08, 0.06, 0.05, 0.05, 0.04],
                active_rms_db: Some(-12.0),
            },
            estimated_true_peak_db: Some(-0.9),
        };

        project.auto_mix_settings.match_strength = -0.1;
        assert!(project.auto_mix_settings.validate().is_err());
        project.auto_mix_settings.match_strength = 1.2;
        assert!(project.auto_mix_settings.validate().is_err());

        project.auto_mix_settings.reference = Some(warm_wide_ref);
        project.auto_mix_settings.match_strength = 1.0;
        let preview =
            generate_cancellable(&project, directory.path(), &AtomicBool::new(false)).unwrap();
        let wide = preview
            .candidates
            .iter()
            .find(|c| c.style == AutoMixStyle::Wide)
            .unwrap();
        assert!(
            wide.reasons
                .iter()
                .any(|reason| reason.contains("Warm Wide Master") && reason.contains("100%")),
            "expected reference guidance reason in {:?}",
            wide.reasons
        );
        let has_ref_eq = wide.changes.iter().any(|suggestion| {
            suggestion.track.is_none()
                && suggestion.title.starts_with("Reference tonal trim")
                && matches!(
                    suggestion.change,
                    MixChange::Eq { gain_db, .. } if (-6.0..=0.0).contains(&gain_db)
                )
        });
        assert!(
            has_ref_eq,
            "expected subtractive master reference trim in {:?}",
            wide.changes
        );

        project.master_mix_locks.eq = true;
        let locked_preview =
            generate_cancellable(&project, directory.path(), &AtomicBool::new(false)).unwrap();
        let locked_wide = locked_preview
            .candidates
            .iter()
            .find(|c| c.style == AutoMixStyle::Wide)
            .unwrap();
        assert!(
            !locked_wide.changes.iter().any(|suggestion| {
                suggestion.track.is_none()
                    && suggestion.title.starts_with("Reference tonal trim")
            }),
            "master EQ lock should block reference trim"
        );
    }
}
