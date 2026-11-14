//! Temporary effect policy for the live low-latency recording graph.
//!
//! Planning/cloning belongs on the control path, never inside a render block.
//! Callers opt in only for the live engine; saved projects and offline renders
//! continue using the user's original racks.
use crate::effects::{AudioEffect, EffectSettings};
use crate::model::Project;
use uuid::Uuid;

/// Effect IDs are unique within a rack, not across the whole project.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub struct EffectTarget {
    /// `None` identifies the master rack; `Some(id)` identifies a track or bus rack.
    pub track_id: Option<Uuid>,
    pub effect_id: Uuid,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RecordingModePlan {
    pub active: bool,
    /// Enabled FFT processors temporarily bypassed in deterministic rack order.
    pub bypassed_effects: Vec<EffectTarget>,
}

fn latency_heavy(effect: &AudioEffect) -> bool {
    if !effect.enabled {
        return false;
    }
    match effect.settings {
        EffectSettings::PitchShift {
            semitones,
            cents,
            mix,
            ..
        } => mix > 0.0 && (f64::from(semitones) + f64::from(cents) / 100.0).abs() > 1e-8,
        EffectSettings::GuitarDenoise { mix, .. } => mix > 0.0,
        _ => false,
    }
}

/// Arming any track activates the opt-in policy, independently of mute/solo.
/// Unarmed backing tracks are included because their graph compensation can
/// delay monitored tracks even when their own effects remain low latency.
pub fn plan(project: &Project, enabled: bool) -> RecordingModePlan {
    let active = enabled && project.tracks.iter().any(|track| track.armed);
    let mut result = RecordingModePlan {
        active,
        bypassed_effects: Vec::new(),
    };
    if !active {
        return result;
    }
    for track in &project.tracks {
        for effect in track.effects.iter().filter(|effect| latency_heavy(effect)) {
            result.bypassed_effects.push(EffectTarget {
                track_id: Some(track.id),
                effect_id: effect.id,
            });
        }
    }
    for bus in &project.routing.buses {
        for effect in bus.effects.iter().filter(|effect| latency_heavy(effect)) {
            result.bypassed_effects.push(EffectTarget {
                track_id: Some(bus.id),
                effect_id: effect.id,
            });
        }
    }
    for effect in project
        .master_effects
        .iter()
        .filter(|effect| latency_heavy(effect))
    {
        result.bypassed_effects.push(EffectTarget {
            track_id: None,
            effect_id: effect.id,
        });
    }
    result
}

/// Build an effective live graph from the latest settings. No stored bypass
/// snapshot is restored, so manual edits made while active survive deactivation.
pub fn effective_project(project: &Project, enabled: bool) -> (Project, RecordingModePlan) {
    let result = plan(project, enabled);
    let mut effective = project.clone();
    if result.active {
        for effect in effective
            .tracks
            .iter_mut()
            .flat_map(|track| &mut track.effects)
            .chain(
                effective
                    .routing
                    .buses
                    .iter_mut()
                    .flat_map(|bus| &mut bus.effects),
            )
            .chain(&mut effective.master_effects)
        {
            if latency_heavy(effect) {
                effect.enabled = false;
            }
        }
    }
    (effective, result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dsp::EffectChain;
    use crate::effects::{EffectKind, PitchQuality};
    use crate::model::TrackKind;

    fn latency(effects: &[AudioEffect]) -> usize {
        let mut chain = EffectChain::new(48_000);
        chain.update(effects);
        chain.latency_frames()
    }

    #[test]
    fn armed_track_removes_fft_latency_from_backing_and_master_but_keeps_drives() {
        let mut project = Project::new();
        let recording = project.add_track(TrackKind::Audio);
        let backing = project.add_track(TrackKind::Midi);
        project.find_track_mut(recording).unwrap().armed = true;
        project.find_track_mut(backing).unwrap().effects = vec![
            AudioEffect::new(EffectKind::PitchShift),
            AudioEffect::new(EffectKind::Distortion),
            AudioEffect::new(EffectKind::Gain),
        ];
        project.master_effects = vec![
            AudioEffect::new(EffectKind::Eq),
            AudioEffect::new(EffectKind::GuitarDenoise),
            AudioEffect::new(EffectKind::Limiter),
        ];
        project.validate().unwrap();
        let saved = serde_json::to_vec(&project).unwrap();
        let backing_rack = &project.find_track(backing).unwrap().effects;
        let drive_latency = latency(&backing_rack[1..]);
        assert!(drive_latency > 0 && drive_latency < 128);
        assert_eq!(
            latency(backing_rack),
            PitchQuality::Live.latency_frames() + drive_latency
        );
        assert_eq!(latency(&project.master_effects), 512);

        let (effective, result) = effective_project(&project, true);
        assert!(result.active);
        assert_eq!(result.bypassed_effects.len(), 2);
        assert_eq!(
            latency(&effective.find_track(backing).unwrap().effects),
            drive_latency
        );
        assert_eq!(latency(&effective.master_effects), 0);
        for (original, adjusted) in backing_rack
            .iter()
            .zip(&effective.find_track(backing).unwrap().effects)
            .chain(project.master_effects.iter().zip(&effective.master_effects))
        {
            assert_eq!(original.id, adjusted.id);
            assert_eq!(original.settings, adjusted.settings);
            if original.kind() != EffectKind::PitchShift
                && original.kind() != EffectKind::GuitarDenoise
            {
                assert_eq!(original.enabled, adjusted.enabled);
            }
        }
        assert_eq!(serde_json::to_vec(&project).unwrap(), saved);
    }

    #[test]
    fn armed_recording_bypasses_heavy_bus_effects_with_scoped_ids_and_restores_latest_settings() {
        let mut project = Project::new();
        let track = project.add_track(TrackKind::Audio);
        project.find_track_mut(track).unwrap().armed = true;
        let bus = crate::routing::add_bus(&mut project, "Monitored group").unwrap();
        crate::routing::set_track_output(
            &mut project,
            track,
            crate::routing::RoutingDestination::Bus(bus),
        )
        .unwrap();
        let mut pitch = AudioEffect::new(EffectKind::PitchShift);
        let shared_id = pitch.id;
        let mut gain = AudioEffect::new(EffectKind::Gain);
        gain.id = shared_id;
        project.find_track_mut(track).unwrap().effects.push(gain);
        pitch.enabled = true;
        project.routing.find_bus_mut(bus).unwrap().effects = vec![
            pitch,
            AudioEffect::new(EffectKind::GuitarDenoise),
            AudioEffect::new(EffectKind::Gain),
        ];
        let original = serde_json::to_vec(&project).unwrap();
        let (effective, plan) = effective_project(&project, true);
        assert_eq!(plan.bypassed_effects.len(), 2);
        assert!(
            plan.bypassed_effects
                .iter()
                .all(|target| target.track_id == Some(bus))
        );
        assert_eq!(plan.bypassed_effects[0].effect_id, shared_id);
        assert!(effective.find_track(track).unwrap().effects[0].enabled);
        let effects = &effective.routing.find_bus(bus).unwrap().effects;
        assert!(!effects[0].enabled && !effects[1].enabled && effects[2].enabled);
        assert_eq!(latency(effects), 0);
        assert_eq!(serde_json::to_vec(&project).unwrap(), original);
        project.routing.find_bus_mut(bus).unwrap().effects[0].enabled = false;
        if let EffectSettings::GuitarDenoise { reduction_db, .. } =
            &mut project.routing.find_bus_mut(bus).unwrap().effects[1].settings
        {
            *reduction_db = 7.0;
        }
        let latest = serde_json::to_vec(&project).unwrap();
        let (restored, plan) = effective_project(&project, false);
        assert!(!plan.active);
        assert_eq!(serde_json::to_vec(&restored).unwrap(), latest);
    }

    #[test]
    fn disabled_or_unarmed_retains_full_graph_while_muted_armed_still_activates() {
        let mut project = Project::new();
        let id = project.add_track(TrackKind::Idea);
        project
            .master_effects
            .push(AudioEffect::new(EffectKind::PitchShift));
        for enabled in [false, true] {
            let (effective, result) = effective_project(&project, enabled);
            assert!(!result.active);
            assert!(result.bypassed_effects.is_empty());
            assert_eq!(
                serde_json::to_vec(&effective).unwrap(),
                serde_json::to_vec(&project).unwrap()
            );
        }
        let track = project.find_track_mut(id).unwrap();
        track.armed = true;
        track.monitor = false;
        track.muted = true;
        project.add_track(TrackKind::Midi);
        project.tracks[1].solo = true;
        let (disabled, result) = effective_project(&project, false);
        assert!(!result.active);
        assert_eq!(
            latency(&disabled.master_effects),
            PitchQuality::Live.latency_frames()
        );
        assert!(plan(&project, true).active);
    }

    #[test]
    fn neutral_and_manually_bypassed_effects_are_not_reported_or_reenabled() {
        let mut project = Project::new();
        let id = project.add_track(TrackKind::Audio);
        let track = project.find_track_mut(id).unwrap();
        track.armed = true;
        let mut neutral = AudioEffect::new(EffectKind::PitchShift);
        if let EffectSettings::PitchShift {
            semitones,
            cents,
            output_db,
            ..
        } = &mut neutral.settings
        {
            *semitones = 0.0;
            *cents = 0.0;
            *output_db = 3.0;
        }
        let mut dry_pitch = AudioEffect::new(EffectKind::PitchShift);
        if let EffectSettings::PitchShift { mix, .. } = &mut dry_pitch.settings {
            *mix = 0.0;
        }
        let mut dry_denoise = AudioEffect::new(EffectKind::GuitarDenoise);
        if let EffectSettings::GuitarDenoise { mix, .. } = &mut dry_denoise.settings {
            *mix = 0.0;
        }
        let mut manually_bypassed = AudioEffect::new(EffectKind::PitchShift);
        manually_bypassed.enabled = false;
        track.effects = vec![neutral, dry_pitch, dry_denoise, manually_bypassed];
        let (effective, result) = effective_project(&project, true);
        assert!(result.active);
        assert!(result.bypassed_effects.is_empty());
        assert_eq!(effective.tracks[0].effects, project.tracks[0].effects);
        assert_eq!(latency(&effective.tracks[0].effects), 0);
        let mut chain = EffectChain::new(48_000);
        chain.update(&effective.tracks[0].effects);
        let mut samples = [[0.25, -0.125]; 256];
        chain.process(&mut samples);
        assert!(
            samples[255][0] > 0.3,
            "Neutral pitch must retain its output gain"
        );
    }

    #[test]
    fn pitch_policy_matches_dsp_precision_at_the_neutral_threshold() {
        let mut project = Project::new();
        let id = project.add_track(TrackKind::Audio);
        project.find_track_mut(id).unwrap().armed = true;
        for (semitones, cents) in [(0.0, 0.0), (1.0, -100.0), (0.3, -30.0), (0.0, 0.001)] {
            let mut effect = AudioEffect::new(EffectKind::PitchShift);
            if let EffectSettings::PitchShift {
                semitones: shift,
                cents: fine,
                ..
            } = &mut effect.settings
            {
                *shift = semitones;
                *fine = cents;
            }
            project.tracks[0].effects = vec![effect];
            let actual_latency = latency(&project.tracks[0].effects);
            let (effective, result) = effective_project(&project, true);
            assert_eq!(!result.bypassed_effects.is_empty(), actual_latency > 0);
            assert_eq!(latency(&effective.tracks[0].effects), 0);
        }
    }

    #[test]
    fn cross_rack_duplicate_ids_are_scoped_and_deactivation_restores_latest_edits() {
        let mut project = Project::new();
        let a = project.add_track(TrackKind::Audio);
        let b = project.add_track(TrackKind::Audio);
        project.find_track_mut(a).unwrap().armed = true;
        let shared_id = Uuid::new_v4();
        let mut pitch = AudioEffect::new(EffectKind::PitchShift);
        pitch.id = shared_id;
        project
            .find_track_mut(a)
            .unwrap()
            .effects
            .push(pitch.clone());
        project
            .find_track_mut(b)
            .unwrap()
            .effects
            .push(pitch.clone());
        let mut gain = AudioEffect::new(EffectKind::Gain);
        gain.id = shared_id;
        project.master_effects.push(gain);
        project.validate().unwrap();
        let (effective, result) = effective_project(&project, true);
        assert_eq!(
            result.bypassed_effects,
            vec![
                EffectTarget {
                    track_id: Some(a),
                    effect_id: shared_id
                },
                EffectTarget {
                    track_id: Some(b),
                    effect_id: shared_id
                },
            ]
        );
        assert!(!effective.tracks[0].effects[0].enabled);
        assert!(!effective.tracks[1].effects[0].enabled);
        assert!(
            effective.master_effects[0].enabled,
            "ID alias must not bypass master gain"
        );

        project.tracks[0].effects[0].enabled = false;
        if let EffectSettings::PitchShift {
            quality, semitones, ..
        } = &mut project.tracks[1].effects[0].settings
        {
            *quality = PitchQuality::Detail;
            *semitones = -7.0;
        }
        project.tracks[1]
            .effects
            .insert(0, AudioEffect::new(EffectKind::Compressor));
        let latest = serde_json::to_vec(&project).unwrap();
        let (_, updated) = effective_project(&project, true);
        assert_eq!(
            updated.bypassed_effects,
            vec![EffectTarget {
                track_id: Some(b),
                effect_id: shared_id
            }]
        );
        let (restored, _) = effective_project(&project, false);
        assert_eq!(serde_json::to_vec(&restored).unwrap(), latest);
        assert!(!restored.tracks[0].effects[0].enabled);
        assert_eq!(
            latency(&restored.tracks[1].effects),
            PitchQuality::Detail.latency_frames()
        );
    }
}
