//! Dry monitoring shares the ASIO input/output callback, independently of DSP.
use super::{CapturedFrame, Project, TrackKind};
use crate::effects::{AudioEffect, EffectSettings};
use crate::model::AudioInputSource;

fn needs_worker(effect: &AudioEffect) -> bool {
    if !effect.enabled {
        return false;
    }
    match effect.settings {
        EffectSettings::Distortion { mix, .. }
        | EffectSettings::Overdrive { mix, .. }
        | EffectSettings::Fuzz { mix, .. }
        | EffectSettings::SuperThin { mix, .. }
        | EffectSettings::GuitarDenoise { mix, .. } => mix > 0.0,
        EffectSettings::PitchShift {
            semitones,
            cents,
            output_db,
            mix,
            ..
        } => mix > 0.0 && ((semitones + cents / 100.0).abs() > 1e-8 || output_db != 0.0),
        _ => true,
    }
}

fn has_active_automation(lanes: &[crate::automation::AutomationLane]) -> bool {
    lanes.iter().any(|lane| !lane.bypassed && !lane.points.is_empty())
}

fn monitored(track: &super::Track, solo: bool) -> bool {
    track.kind != TrackKind::Midi
        && track.armed
        && track.monitor
        && !track.muted
        && (!solo || track.solo)
}

fn source_mask(track: &super::Track) -> u8 {
    match track.audio_input {
        Some(AudioInputSource::Mono1) => 1,
        Some(AudioInputSource::Mono2) => 2,
        // Legacy assignments follow a mutable engine fallback. Conservatively
        // align both channels until the project contains an explicit source.
        Some(AudioInputSource::Stereo) | None => 3,
    }
}

pub(super) fn worker_source_mask(project: &Project) -> u8 {
    if !project.routing.is_empty() {
        // Routed monitoring must traverse the same bus/send graph as playback.
        return 3;
    }
    if project.master_effects.iter().any(needs_worker) || has_active_automation(&project.master_automation) {
        return 3;
    }
    let solo = project.tracks.iter().any(|track| track.solo);
    let mut wet = project
        .tracks
        .iter()
        .filter(|track| monitored(track, solo) && (track.effects.iter().any(needs_worker) || has_active_automation(&track.automation)))
        .fold(0, |mask, track| mask | source_mask(track));
    // A stereo lane connects both physical inputs. Include this transitive
    // overlap so every parallel copy of a channel shares the worker queue and
    // its DSP compensation, including zero-latency effects such as Gain/EQ.
    for _ in 0..2 {
        for track in project.tracks.iter().filter(|track| monitored(track, solo)) {
            let source = source_mask(track);
            if source & wet != 0 {
                wet |= source;
            }
        }
    }
    wet
}

#[cfg(test)]
pub(super) fn uses_worker_effects(project: &Project, track: &super::Track) -> bool {
    uses_worker_effects_for_mask(track, worker_source_mask(project))
}

pub(super) fn uses_worker_effects_for_mask(track: &super::Track, mask: u8) -> bool {
    track.effects.iter().any(needs_worker) || source_mask(track) & mask != 0
}

pub(super) fn needs_wet_input(project: &Project) -> bool {
    if !project.routing.is_empty() {
        // Bus solos can admit an ancestor whose track solo is off. The graph
        // applies those controls after monitoring enters the source node.
        return project.tracks.iter().any(|track| {
            track.kind != TrackKind::Midi && track.armed && track.monitor && !track.muted
        });
    }
    let solo = project.tracks.iter().any(|track| track.solo);
    let mask = worker_source_mask(project);
    project.tracks.iter().any(|track| {
        track.kind != TrackKind::Midi
            && track.armed
            && track.monitor
            && !track.muted
            && (!solo || track.solo)
            && uses_worker_effects_for_mask(track, mask)
    })
}

pub(super) fn matrix(project: &Project, fallback: AudioInputSource) -> [[f32; 2]; 2] {
    let solo = project.tracks.iter().any(|track| track.solo);
    let mask = worker_source_mask(project);
    let mut matrix = [[0.0; 2]; 2];
    for track in &project.tracks {
        if track.kind == TrackKind::Midi
            || !track.armed
            || !track.monitor
            || track.muted
            || (solo && !track.solo)
            || uses_worker_effects_for_mask(track, mask)
        {
            continue;
        }
        let pan = track.pan.clamp(-1.0, 1.0);
        let gains = [
            track.gain * if pan > 0.0 { 1.0 - pan } else { 1.0 },
            track.gain * if pan < 0.0 { 1.0 + pan } else { 1.0 },
        ];
        match track.audio_input.unwrap_or(fallback) {
            AudioInputSource::Mono1 => {
                matrix[0][0] += gains[0];
                matrix[1][0] += gains[1];
            }
            AudioInputSource::Mono2 => {
                matrix[0][1] += gains[0];
                matrix[1][1] += gains[1];
            }
            AudioInputSource::Stereo => {
                matrix[0][0] += gains[0];
                matrix[1][1] += gains[1];
            }
        }
    }
    matrix.map(|row| row.map(|coefficient| coefficient * project.master_gain))
}

pub(super) fn mix_matrix(sequence: [f32; 2], input: [f32; 2], matrix: [[f32; 2]; 2]) -> [f32; 2] {
    std::array::from_fn(|channel| {
        (sequence[channel] + input[0] * matrix[channel][0] + input[1] * matrix[channel][1])
            .clamp(-1.0, 1.0)
    })
}

#[cfg(test)]
pub(super) fn gains(project: &Project) -> [f32; 2] {
    let solo = project.tracks.iter().any(|track| track.solo);
    let mut gain = [0.0; 2];
    for track in &project.tracks {
        if track.kind != TrackKind::Midi
            && track.armed
            && track.monitor
            && !track.muted
            && (!solo || track.solo)
        {
            let pan = track.pan.clamp(-1.0, 1.0);
            gain[0] += track.gain * if pan > 0.0 { 1.0 - pan } else { 1.0 };
            gain[1] += track.gain * if pan < 0.0 { 1.0 + pan } else { 1.0 };
        }
    }
    gain.map(|gain| gain * project.master_gain)
}

pub(super) fn prepare_packet(input: &mut rtrb::Consumer<CapturedFrame>, frames: usize) {
    // Input and output share one ASIO clock and buffer size. An initial packet
    // captured before output starts must not become an extra period of latency.
    while input.slots() > frames {
        let _ = input.pop();
    }
}

#[cfg(test)]
pub(super) fn mix(sequence: [f32; 2], input: [f32; 2], gain: [f32; 2]) -> [f32; 2] {
    std::array::from_fn(|channel| {
        (sequence[channel] + input[channel] * gain[channel]).clamp(-1.0, 1.0)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::input_processing::InputProcessor;
    use crate::audio::{InputChannel, InputProcessingSettings};

    fn monitored_pair() -> Project {
        let mut project = Project::new();
        for _ in 0..2 {
            let id = project.add_track(TrackKind::Audio);
            let track = project.find_track_mut(id).unwrap();
            track.armed = true;
            track.monitor = true;
            track.audio_input = Some(AudioInputSource::Mono2);
            track.gain = 0.25;
        }
        project
    }

    fn set_guitar_mix(effect: &mut AudioEffect, value: f32) {
        match &mut effect.settings {
            EffectSettings::Distortion { mix, .. }
            | EffectSettings::Overdrive { mix, .. }
            | EffectSettings::Fuzz { mix, .. }
            | EffectSettings::SuperThin { mix, .. } => *mix = value,
            _ => unreachable!(),
        }
    }

    #[test]
    fn automated_monitors_use_the_worker_only_while_the_lane_is_active() {
        use crate::automation::{AutomationCurve, AutomationLane, AutomationTarget};
        let mut project = monitored_pair();
        let mut lane = AutomationLane::new(AutomationTarget::Volume);
        lane.insert_or_update_point(0.0, 0.0, AutomationCurve::Step, None);
        project.tracks[0].automation.push(lane.clone());
        assert_eq!(worker_source_mask(&project), 2);
        assert_eq!(matrix(&project, AudioInputSource::Stereo), [[0.0; 2]; 2]);
        project.tracks[0].automation[0].bypassed = true;
        assert_eq!(worker_source_mask(&project), 0);
        project.master_automation.push(lane);
        assert_eq!(worker_source_mask(&project), 3);
        assert!(needs_wet_input(&project));
    }

    #[test]
    fn guitar_latency_routes_parallel_monitors_together_and_restores_exact_dry_bypass() {
        use crate::effects::EffectKind;
        for kind in [
            EffectKind::Distortion,
            EffectKind::Overdrive,
            EffectKind::Fuzz,
            EffectKind::SuperThin,
        ] {
            for master in [false, true] {
                let mut project = monitored_pair();
                let effect = AudioEffect::new(kind);
                if master {
                    project.master_effects.push(effect);
                } else {
                    project.tracks[1].effects.push(effect);
                }
                assert!(needs_wet_input(&project));
                assert_eq!(matrix(&project, AudioInputSource::Stereo), [[0.0; 2]; 2]);
                assert!(
                    project
                        .tracks
                        .iter()
                        .all(|track| uses_worker_effects(&project, track))
                );
                let active = if master {
                    &mut project.master_effects[0]
                } else {
                    &mut project.tracks[1].effects[0]
                };
                active.enabled = false;
                assert!(!needs_wet_input(&project));
                assert_eq!(matrix(&project, AudioInputSource::Stereo), [[0.0, 0.5]; 2]);
                let active = if master {
                    &mut project.master_effects[0]
                } else {
                    &mut project.tracks[1].effects[0]
                };
                active.enabled = true;
                set_guitar_mix(active, 0.0);
                assert!(!needs_wet_input(&project));
                assert_eq!(matrix(&project, AudioInputSource::Stereo), [[0.0, 0.5]; 2]);
                assert!(
                    project
                        .tracks
                        .iter()
                        .all(|track| !uses_worker_effects(&project, track))
                );
            }
        }
        let mut project = monitored_pair();
        project.tracks[1]
            .effects
            .push(AudioEffect::new(EffectKind::Overdrive));
        project.tracks[1].muted = true;
        assert!(!needs_wet_input(&project));
        assert_eq!(matrix(&project, AudioInputSource::Stereo), [[0.0, 0.25]; 2]);
        project.tracks[1].muted = false;
        project.tracks[1].armed = false;
        assert!(!needs_wet_input(&project));
        project.tracks[1].armed = true;
        project.tracks[1].monitor = false;
        assert!(!needs_wet_input(&project));
        project.tracks[1].monitor = true;
        project.tracks[0].solo = true;
        assert!(!needs_wet_input(&project));
        assert_eq!(matrix(&project, AudioInputSource::Stereo), [[0.0, 0.25]; 2]);
    }

    #[test]
    fn parallel_gain_and_guitar_monitors_share_worker_queue_and_dsp_alignment() {
        use crate::audio::Renderer;
        use crate::dsp::EffectChain;
        use crate::effects::EffectKind;
        let mut project = monitored_pair();
        project.tracks[1]
            .effects
            .push(AudioEffect::new(EffectKind::Gain));
        assert!(needs_wet_input(&project));
        assert!(uses_worker_effects(&project, &project.tracks[0]));
        assert!(uses_worker_effects(&project, &project.tracks[1]));
        assert_eq!(matrix(&project, AudioInputSource::Stereo), [[0.0; 2]; 2]);
        project.tracks[1].effects[0].settings = EffectSettings::Overdrive {
            drive_db: 12.0,
            tone_hz: 8800.0,
            bite: 0.4,
            output_db: -3.0,
            mix: 0.5,
        };
        project.master_gain = 0.7;
        let input: Vec<_> = (0..2048)
            .map(|index| {
                let guitar = (std::f32::consts::TAU * 1574.0 * index as f32 / 48_000.0).sin() * 0.1;
                [0.8, guitar]
            })
            .collect();
        let routed: Vec<_> = input.iter().map(|frame| [frame[1]; 2]).collect();
        let mut expected = routed.clone();
        let mut drive = EffectChain::new(48_000);
        drive.update(&project.tracks[1].effects);
        drive.process(&mut expected);
        for (index, frame) in expected.iter_mut().enumerate() {
            let clean = index
                .checked_sub(16)
                .map_or(0.0, |source| routed[source][0]);
            for sample in frame {
                *sample = (*sample + clean) * 0.25 * project.master_gain;
            }
        }
        let mut worker = Renderer::new(project.clone(), std::path::Path::new("."), 48_000).unwrap();
        worker.direct_monitoring = true;
        let mut actual = vec![[0.0; 2]; input.len()];
        for (input, output) in input.chunks(137).zip(actual.chunks_mut(137)) {
            worker.render(input, output).unwrap();
        }
        let routing = matrix(&project, AudioInputSource::Stereo);
        assert_eq!(routing, [[0.0; 2]; 2]);
        for ((actual, input), expected) in actual.iter().zip(&input).zip(&expected) {
            let combined = mix_matrix(*actual, *input, routing);
            for channel in 0..2 {
                assert!((combined[channel] - expected[channel]).abs() < 1e-6);
            }
        }
    }

    #[test]
    fn independent_sources_stay_direct_until_a_stereo_monitor_connects_wet_and_dry() {
        let mut project = monitored_pair();
        project.tracks[0].audio_input = Some(AudioInputSource::Mono1);
        project.tracks[1]
            .effects
            .push(AudioEffect::new(crate::effects::EffectKind::Gain));
        assert_eq!(worker_source_mask(&project), 2);
        assert!(!uses_worker_effects(&project, &project.tracks[0]));
        assert_eq!(matrix(&project, AudioInputSource::Stereo), [[0.25, 0.0]; 2]);
        let stereo = project.add_track(TrackKind::Audio);
        let track = project.find_track_mut(stereo).unwrap();
        track.armed = true;
        track.monitor = true;
        track.audio_input = Some(AudioInputSource::Stereo);
        assert_eq!(worker_source_mask(&project), 3);
        assert_eq!(matrix(&project, AudioInputSource::Stereo), [[0.0; 2]; 2]);
        project.find_track_mut(stereo).unwrap().muted = true;
        assert_eq!(worker_source_mask(&project), 2);
        assert_eq!(matrix(&project, AudioInputSource::Stereo), [[0.25, 0.0]; 2]);
    }

    #[test]
    fn fft_monitor_effects_align_parallel_dry_paths_and_honor_exact_bypass() {
        use crate::effects::EffectKind;
        for kind in [EffectKind::GuitarDenoise, EffectKind::PitchShift] {
            for master in [false, true] {
                let mut project = monitored_pair();
                let mut effect = AudioEffect::new(kind);
                if let EffectSettings::PitchShift { cents, .. } = &mut effect.settings {
                    *cents = 25.0;
                }
                if master {
                    project.master_effects.push(effect);
                } else {
                    project.tracks[1].effects.push(effect);
                }
                let saved = serde_json::to_vec(&project).unwrap();
                assert!(needs_wet_input(&project));
                assert_eq!(matrix(&project, AudioInputSource::Stereo), [[0.0; 2]; 2]);
                assert!(
                    project
                        .tracks
                        .iter()
                        .all(|track| uses_worker_effects(&project, track))
                );
                assert_eq!(serde_json::to_vec(&project).unwrap(), saved);
                let active = if master {
                    &mut project.master_effects[0]
                } else {
                    &mut project.tracks[1].effects[0]
                };
                match &mut active.settings {
                    EffectSettings::GuitarDenoise { mix, .. }
                    | EffectSettings::PitchShift { mix, .. } => *mix = 0.0,
                    _ => unreachable!(),
                }
                assert!(!needs_wet_input(&project));
                assert_eq!(matrix(&project, AudioInputSource::Stereo), [[0.0, 0.5]; 2]);
                let active = if master {
                    &mut project.master_effects[0]
                } else {
                    &mut project.tracks[1].effects[0]
                };
                if let EffectSettings::PitchShift {
                    mix,
                    semitones,
                    cents,
                    output_db,
                    ..
                } = &mut active.settings
                {
                    *mix = 1.0;
                    *semitones = 0.0;
                    *cents = 0.0;
                    *output_db = 0.0;
                    assert!(!needs_worker(active));
                }
                active.enabled = false;
                assert!(!needs_wet_input(&project));
            }
        }
    }

    #[test]
    fn independent_track_matrix_never_routes_mic_into_the_guitar_track() {
        let mut project = Project::new();
        let mic = project.add_track(TrackKind::Audio);
        let guitar = project.add_track(TrackKind::Audio);
        for (id, source, pan) in [
            (mic, AudioInputSource::Mono1, -1.0),
            (guitar, AudioInputSource::Mono2, 1.0),
        ] {
            let track = project.find_track_mut(id).unwrap();
            track.audio_input = Some(source);
            track.armed = true;
            track.monitor = true;
            track.pan = pan;
        }
        let routing = matrix(&project, AudioInputSource::Stereo);
        assert_eq!(routing, [[1.0, 0.0], [0.0, 1.0]]);
        assert_eq!(mix_matrix([0.0; 2], [0.75, 1e-7], routing), [0.75, 1e-7]);
        project.find_track_mut(mic).unwrap().muted = true;
        let routing = matrix(&project, AudioInputSource::Mono1);
        assert_eq!(mix_matrix([0.0; 2], [0.9, -0.25], routing), [0.0, -0.25]);
        project.find_track_mut(guitar).unwrap().pan = 0.0;
        assert_eq!(
            mix_matrix(
                [0.0; 2],
                [0.9, -0.25],
                matrix(&project, AudioInputSource::Mono1)
            ),
            [-0.25; 2]
        );
        project.find_track_mut(guitar).unwrap().solo = true;
        project.master_gain = 0.5;
        assert_eq!(
            mix_matrix(
                [0.0; 2],
                [0.9, -0.25],
                matrix(&project, AudioInputSource::Mono1)
            ),
            [-0.125; 2]
        );
    }

    #[test]
    fn legacy_unassigned_tracks_follow_fallback_while_explicit_sources_remain_independent() {
        let mut project = Project::new();
        let track = project.add_track(TrackKind::Audio);
        let track = project.find_track_mut(track).unwrap();
        track.audio_input = None;
        track.armed = true;
        track.monitor = true;
        assert_eq!(matrix(&project, AudioInputSource::Mono2), [[0.0, 1.0]; 2]);
        project.tracks[0].audio_input = Some(AudioInputSource::Mono1);
        assert_eq!(matrix(&project, AudioInputSource::Mono2), [[1.0, 0.0]; 2]);
    }

    #[test]
    fn quiet_guitar_monitor_survives_missing_dsp_output_and_uses_current_packet() {
        let (mut producer, mut consumer) = rtrb::RingBuffer::new(512);
        let mut processor = InputProcessor::new(48_000);
        processor.set_settings(InputProcessingSettings {
            channel: InputChannel::Mono2,
            ..Default::default()
        });
        for cycle in 0..20 {
            if cycle == 0 {
                for _ in 0..128 {
                    producer
                        .push(CapturedFrame {
                            source_key: 0,
                            samples: [0.5; 2],
                            at: std::time::Instant::now(),
                        })
                        .unwrap();
                }
            }
            let packet: Vec<_> = (0..128)
                .map(|index| {
                    let guitar = if index % 2 == 0 { 1e-7 } else { -1e-8 };
                    let mut frame = [0.8, guitar];
                    processor.process(std::slice::from_mut(&mut frame));
                    frame
                })
                .collect();
            for frame in &packet {
                producer
                    .push(CapturedFrame {
                        source_key: 0,
                        samples: *frame,
                        at: std::time::Instant::now(),
                    })
                    .unwrap();
            }
            prepare_packet(&mut consumer, 128);
            for expected in packet {
                // A stalled plug-in/render worker supplies silence, but dry
                // monitoring must still deliver every quiet guitar sample now.
                let captured = consumer.pop().unwrap();
                assert_eq!(mix([0.0; 2], captured.samples, [1.0; 2]), expected);
            }
            assert_eq!(consumer.slots(), 0);
        }
    }

    #[test]
    fn direct_mix_obeys_monitor_arm_solo_mute_pan_and_master() {
        let mut project = Project::new();
        project.master_gain = 0.5;
        let audio = project.add_track(TrackKind::Audio);
        let midi = project.add_track(TrackKind::Midi);
        let track = project.find_track_mut(audio).unwrap();
        track.gain = 0.8;
        track.armed = true;
        track.monitor = true;
        track.pan = 0.5;
        assert_eq!(gains(&project), [0.2, 0.4]);
        project.find_track_mut(audio).unwrap().muted = true;
        assert_eq!(gains(&project), [0.0; 2]);
        project.find_track_mut(audio).unwrap().muted = false;
        project.find_track_mut(midi).unwrap().solo = true;
        assert_eq!(gains(&project), [0.0; 2]);
        project.find_track_mut(midi).unwrap().solo = false;
        project.find_track_mut(audio).unwrap().armed = false;
        assert_eq!(gains(&project), [0.0; 2]);
    }
}
