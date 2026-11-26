//! Bounded, source-preserving section accompaniment, without invented audio evidence.
//!
//! Harmony and bass use the existing deterministic generators. The explicitly
//! named starter drum part is a small source-free grid, not Rhythm Capture or a
//! claim to reproduce a drummer, genre performance, melody, or full arrangement.

use crate::bass;
use crate::export::GeneratedPartKind;
use crate::harmony::{self, ChordQuality, HarmonyMode, HarmonyMood};
use crate::model::{Clip, ClipContent, HarmonyEvent, Note, Project, SongSection, Track, TrackKind};
use crate::song::SectionEnding;
use crate::synth::{NativeInstrument, SynthPreset};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use uuid::Uuid;

const EPS: f64 = 1e-7;
const MAX_SECTIONS: usize = 32;
const MAX_SECTION_BEATS: f64 = 1024.0;
const MAX_ROLE_NOTES: usize = 65_536;
const MAX_DRUM_GRID: usize = 8192;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AccompanimentSettings {
    pub section: Option<Uuid>,
    pub include_counterpoint: bool,
}

#[derive(Clone, Debug)]
pub struct AccompanimentPreview {
    pub signature: String,
    pub settings: AccompanimentSettings,
    pub tracks: Vec<Track>,
    /// Only newly generated chords in sections that had no existing harmony.
    pub harmony: Vec<HarmonyEvent>,
    pub messages: Vec<String>,
    pub section_count: usize,
    /// Harmony, Bass, Starter drums, in that order.
    pub note_counts: [usize; 3],
    pub counterpoint_note_count: usize,
    pub start_beat: f64,
    pub length_beats: f64,
}

pub fn input_signature(project: &Project, settings: &AccompanimentSettings) -> String {
    // Source-free generation depends on these musical inputs, not opaque VST
    // states, waveform caches, source notes, faders or effects. Apply clones the
    // current project, so edits to those preserved sources remain intact. Track
    // identities additionally prevent applying the same parts twice.
    let track_ids: Vec<_> = project.tracks.iter().map(|track| track.id).collect();
    let bytes = serde_json::to_vec(&(
        "section-accompaniment-v3",
        project.id,
        project.bpm,
        project.time_signature,
        &project.tempo_map,
        &project.sections,
        &project.harmony,
        &project.harmony_generation,
        &project.bass_generation,
        track_ids,
        settings,
    ))
    .expect("Musical project inputs and accompaniment settings are serializable");
    format!("{:x}", Sha256::digest(bytes))
}

fn cancelled(cancel: &AtomicBool) -> Result<(), String> {
    if cancel.load(Ordering::Relaxed) {
        Err("Accompaniment generation cancelled; source music is unchanged".into())
    } else {
        Ok(())
    }
}

fn intersects(start: f64, end: f64, other: f64, other_end: f64) -> bool {
    start < other_end - EPS && end > other + EPS
}

fn sections<'a>(
    project: &'a Project,
    settings: &AccompanimentSettings,
) -> Result<Vec<&'a SongSection>, String> {
    let mut selected: Vec<_> = if let Some(id) = settings.section {
        let section = project
            .sections
            .iter()
            .find(|section| section.id == id)
            .ok_or("The selected song section no longer exists")?;
        if section.locked {
            return Err("Unlock the selected section before generating accompaniment".into());
        }
        vec![section]
    } else {
        project
            .sections
            .iter()
            .filter(|section| !section.locked)
            .collect()
    };
    if selected.is_empty() {
        return Err("Create an unlocked song section before generating accompaniment".into());
    }
    if selected.len() > MAX_SECTIONS {
        return Err("Accompaniment supports at most 32 sections per generation".into());
    }
    selected.sort_by(|a, b| a.start_beat.total_cmp(&b.start_beat).then(a.id.cmp(&b.id)));
    for section in &selected {
        if section.length_beats > MAX_SECTION_BEATS || section.start_beat > 1_000_000.0 {
            return Err(
                "Choose sections of at most 1024 beats, starting before beat 1000000".into(),
            );
        }
        if project.sections.iter().any(|other| {
            other.id != section.id
                && intersects(
                    section.start_beat,
                    section.start_beat + section.length_beats,
                    other.start_beat,
                    other.start_beat + other.length_beats,
                )
        }) {
            return Err(
                "Resolve overlapping section ranges before generating accompaniment".into(),
            );
        }
    }
    Ok(selected)
}

/// Distinguish an empty range from a complete chord lane. A partial lane must
/// never be filled by replacing the user's existing harmony behind their back.
fn existing_harmony(events: &[HarmonyEvent], section: &SongSection) -> Result<bool, String> {
    let start = section.start_beat;
    let end = start + section.length_beats;
    let mut relevant: Vec<_> = events
        .iter()
        .filter(|event| {
            intersects(
                start,
                end,
                event.start_beat,
                event.start_beat + event.length_beats,
            )
        })
        .collect();
    if relevant.is_empty() {
        return Ok(false);
    }
    relevant.sort_by(|a, b| a.start_beat.total_cmp(&b.start_beat));
    let mut cursor = start;
    for event in relevant {
        let from = event.start_beat.max(start);
        let to = (event.start_beat + event.length_beats).min(end);
        if (from - cursor).abs() > EPS {
            return Err(format!(
                "{} has gaps or overlapping harmony. Complete its chord lane or clear it before generating accompaniment",
                section.name
            ));
        }
        if let Some(chord) = &event.chord {
            chord.validate()?;
        } else {
            harmony::parse_chord(&event.name)?;
        }
        cursor = to;
    }
    if (cursor - end).abs() > EPS {
        return Err(format!(
            "{} has partial harmony. Complete its chord lane or clear it before generating accompaniment",
            section.name
        ));
    }
    Ok(true)
}

fn role_seed(master: u64, section: u64, role: u64) -> u64 {
    let mut value = master ^ section.rotate_left(23) ^ role;
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    value ^ (value >> 31)
}

struct Random(u64);
impl Random {
    fn unit(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let value = role_seed(self.0, 0, 0);
        ((value >> 40) as u32) as f32 / 16_777_216.0
    }
}

fn native_tracks(include_counterpoint: bool) -> Vec<Track> {
    let mut harmony = Track::new(TrackKind::Midi);
    harmony.name = "Song accompaniment · Harmony".into();
    harmony.role = Some("Harmony".into());
    harmony.generated_part = Some(GeneratedPartKind::Harmony);
    harmony.native_instrument = Some(NativeInstrument::Synth(SynthPreset::WarmKeys.settings()));
    harmony.gain = 0.65;
    let mut bass = Track::new(TrackKind::Midi);
    bass.name = "Song accompaniment · Bass".into();
    bass.role = Some("Bass".into());
    bass.generated_part = Some(GeneratedPartKind::Bass);
    bass.native_instrument = Some(NativeInstrument::Synth(SynthPreset::CleanBass.settings()));
    bass.gain = 0.7;
    let mut drums = Track::new(TrackKind::Midi);
    drums.name = "Song accompaniment · Starter drums".into();
    drums.role = Some("drums".into());
    drums.generated_part = Some(GeneratedPartKind::Rhythm);
    drums.native_instrument = Some(NativeInstrument::Drums(Box::default()));
    drums.gain = 0.65;
    let mut tracks = vec![harmony, bass, drums];
    if include_counterpoint {
        let mut counterpoint = Track::new(TrackKind::Midi);
        counterpoint.name = "Song accompaniment · Counterpoint".into();
        counterpoint.role = Some("Melody".into());
        counterpoint.generated_part = Some(GeneratedPartKind::Interpretation);
        counterpoint.native_instrument =
            Some(NativeInstrument::Synth(SynthPreset::WarmKeys.settings()));
        counterpoint.gain = 0.60;
        tracks.push(counterpoint);
    }
    tracks
}

/// These references are removed only from transient working/audition clones.
/// Empty Harmony source_ids still auto-score Ideas in the existing generator,
/// so a source-free working project also removes its original tracks.
fn clear_source_links(project: &mut Project) {
    // Working/audition tracks have different identities. Original buses may
    // reference removed tracks, carry solo state or instantiate unrelated FX.
    project.routing = Default::default();
    project.raw_ideas.clear();
    project.harmony_generation.source_ids.clear();
    project.bass_generation.reference_source = None;
    project.bass_generation.target = None;
    project.rhythm_settings.source = None;
    project.rhythm_settings.target = None;
}

/// An explicitly source-free starter pattern with section-responsive fills.
/// Strong bass attacks may supply additional kicks, while activity, energy,
/// ending cadence, and complexity control the grid and turn-around fills.
fn starter_drums(
    project: &Project,
    section: &SongSection,
    bass: &[Note],
    seed: u64,
    cancel: &AtomicBool,
) -> Result<Vec<Note>, String> {
    let design = &section.design;
    if design.drum_activity <= 0.0 {
        return Ok(Vec::new());
    }
    let unit = 4.0 / f64::from(project.time_signature[1]);
    let subdivisions: u8 = if design.complexity > 0.65 && design.energy > 0.55 {
        4
    } else {
        2
    };
    let step = unit / f64::from(subdivisions);
    let steps = (section.length_beats / step).ceil() as usize;
    if steps > MAX_DRUM_GRID {
        return Err("Starter drum grid exceeds 8192 steps; shorten the section".into());
    }
    let mut random = Random(seed);
    let bar = project.beats_per_bar();
    let steps_per_bar = usize::from(project.time_signature[0]) * subdivisions as usize;
    let total_bars = ((section.length_beats + EPS) / bar).floor() as usize;
    let mut notes = Vec::new();
    let activity = design.drum_activity * (0.4 + design.energy * 0.6);
    let add = |notes: &mut Vec<Note>, pitch: u8, time: f64, strong: bool, boost: f32, random: &mut Random| {
        let velocity = ((if strong { 0.7 } else { 0.46 } + boost) * (0.65 + design.energy * 0.5)
            + (random.unit() - 0.5) * 0.10)
            .clamp(0.12, 0.95);
        notes.push(Note {
            pitch,
            start_beat: time,
            length_beats: (section.length_beats - time).min(0.12),
            velocity,
            string_position: None,
        });
    };
    let fill_steps = if total_bars >= 2 && design.drum_activity >= 0.35 {
        if design.complexity > 0.65 || design.tension > 0.65 {
            usize::from(subdivisions)
        } else {
            usize::from(subdivisions).min(2)
        }
    } else {
        0
    };
    let fill_pattern: [u8; 4] = match design.ending {
        SectionEnding::Strong => [47, 45, 43, 41],
        SectionEnding::Open => [45, 43, 38, 38],
        SectionEnding::Soft => [45, 43, 41, 38],
    };
    for index in 0..steps {
        if index % 128 == 0 {
            cancelled(cancel)?;
        }
        // Meter-relative subdivisions keep every bar onset reachable in, for
        // example, 7/16 (1.75 quarter-note beats per bar), including after bar 1.
        let bar_index = index / steps_per_bar;
        let bar_step = index % steps_per_bar;
        let time = bar_index as f64 * bar + bar_step as f64 * step;
        if time >= section.length_beats - EPS {
            break;
        }
        let phase = bar_step as f64 * step;
        let downbeat = bar_step == 0;
        let backbeat = ((phase - unit).abs() < EPS)
            || (project.time_signature[0] >= 4 && (phase - unit * 3.0).abs() < EPS);
        let fill_start = steps_per_bar.saturating_sub(fill_steps);
        let in_turnaround_fill =
            fill_steps > 0 && bar_index + 1 == total_bars && bar_step >= fill_start;
        let bass_attack = bass
            .iter()
            .any(|note| note.velocity >= 0.7 && (note.start_beat - time).abs() < 0.06);
        if downbeat || (bass_attack && random.unit() < activity) {
            add(&mut notes, 36, time, downbeat, 0.0, &mut random);
        }
        if bar_index == 0 && downbeat && (design.energy >= 0.65 || design.tension >= 0.70) {
            add(&mut notes, 49, time, true, 0.08, &mut random);
        }
        if backbeat && random.unit() < (0.35 + activity * 0.65) {
            add(&mut notes, 38, time, true, 0.0, &mut random);
        }
        if in_turnaround_fill {
            let slot = bar_step - fill_start;
            let tom_pitch = fill_pattern[slot % fill_pattern.len()];
            let crescendo = (slot as f32 / fill_steps.max(1) as f32) * 0.16;
            add(&mut notes, tom_pitch, time, true, crescendo, &mut random);
        } else if random.unit() < (0.15 + activity * 0.80) {
            add(&mut notes, 42, time, index % 2 == 0, 0.0, &mut random);
        }
    }
    notes.sort_by(|a, b| {
        a.start_beat
            .total_cmp(&b.start_beat)
            .then(a.pitch.cmp(&b.pitch))
    });
    Ok(notes)
}

fn counterpoint_line(
    section: &SongSection,
    key: &harmony::TonalCenter,
    chords: &[HarmonyEvent],
    bass: &[Note],
    seed: u64,
    cancel: &AtomicBool,
) -> Result<Vec<Note>, String> {
    if section.length_beats < 0.25 {
        return Ok(Vec::new());
    }
    let scale_pcs: Vec<u8> = key
        .mode
        .intervals()
        .iter()
        .map(|&interval| (key.root + interval) % 12)
        .collect();
    let step = if section.design.complexity >= 0.45 {
        0.5_f64
    } else {
        1.0_f64
    };
    let steps = (section.length_beats / step).floor() as usize;
    if steps == 0 {
        return Ok(Vec::new());
    }
    let mut random = Random(seed);
    let mut notes: Vec<Note> = Vec::new();
    let mut prev_pitch: Option<u8> = None;
    let density = (0.35 + section.design.energy * 0.40 + section.design.complexity * 0.25).clamp(0.2, 0.95);
    let chord_tones_at = |abs_beat: f64| -> Vec<u8> {
        let ev = chords
            .iter()
            .find(|e| abs_beat >= e.start_beat - EPS && abs_beat < e.start_beat + e.length_beats - EPS)
            .or_else(|| chords.last());
        if let Some(ev) = ev {
            if let Some(chord) = &ev.chord
                && !chord.notes.is_empty()
            {
                return chord.notes.iter().map(|&p| p % 12).collect();
            }
            if let Ok(parsed) = harmony::parse_chord(&ev.name)
                && !parsed.notes.is_empty()
            {
                return parsed.notes.iter().map(|&p| p % 12).collect();
            }
        }
        let tri = harmony::tonic_quality(key.mode, false);
        tri.intervals().iter().map(|&i| (key.root + i) % 12).collect()
    };

    for idx in 0..steps {
        if idx % 128 == 0 {
            cancelled(cancel)?;
        }
        let rel_beat = idx as f64 * step;
        if rel_beat >= section.length_beats - 0.05 {
            break;
        }
        let strong_beat = (rel_beat - rel_beat.round()).abs() < EPS;
        let is_last = idx + 1 == steps;
        if !strong_beat && !is_last && random.unit() > density {
            if let Some(last) = notes.last_mut()
                && last.start_beat + last.length_beats + step <= section.length_beats + EPS
            {
                last.length_beats += step;
            }
            continue;
        }

        let abs_beat = section.start_beat + rel_beat;
        let chord_pcs = chord_tones_at(abs_beat);
        let pool: Vec<u8> = if strong_beat || is_last {
            if !chord_pcs.is_empty() {
                chord_pcs
            } else {
                scale_pcs.clone()
            }
        } else {
            scale_pcs.clone()
        };

        // Infer bass melodic direction up to rel_beat for contrary motion bias.
        let mut bass_here: Option<u8> = None;
        let mut bass_prev: Option<u8> = None;
        for b in bass {
            if b.start_beat <= rel_beat + 0.05 {
                if bass_here.is_none_or(|p| b.pitch != p) {
                    bass_prev = bass_here;
                }
                bass_here = Some(b.pitch);
            }
        }
        let dir_bias: i32 = match (bass_prev, bass_here) {
            (Some(p), Some(c)) if c > p => -2, // bass rises -> counterpoint steps down
            (Some(p), Some(c)) if c < p => 2,  // bass falls -> counterpoint rises
            _ => {
                if rel_beat < section.length_beats * 0.55 {
                    1
                } else {
                    -1
                }
            }
        };

        let target_center: i32 = if is_last {
            let final_pc = match section.design.ending {
                SectionEnding::Strong => key.root % 12,
                SectionEnding::Soft => *pool.first().unwrap_or(&(key.root % 12)),
                SectionEnding::Open => (key.root + 7) % 12,
            };
            let base = prev_pitch.map_or(72, i32::from);
            let mut best = 72_i32;
            let mut best_dist = i32::MAX;
            for cand in 64..=81_i32 {
                if (cand % 12) as u8 == final_pc {
                    let d = (cand - base).abs();
                    if d < best_dist {
                        best_dist = d;
                        best = cand;
                    }
                }
            }
            best
        } else {
            let base = prev_pitch.map_or(72 + (section.design.energy * 4.0) as i32, |p| {
                i32::from(p) + dir_bias
            });
            let mut best = 72_i32;
            let mut best_score = i32::MAX;
            for cand in 64..=81_i32 {
                if pool.contains(&((cand % 12) as u8)) {
                    let leap = prev_pitch.map_or((cand - base).abs(), |p| (cand - i32::from(p)).abs());
                    let repeat_pen = if prev_pitch == Some(cand as u8) { 4 } else { 0 };
                    let target_pen = (cand - base).abs() * 2;
                    let score = target_pen + leap + repeat_pen;
                    if score < best_score {
                        best_score = score;
                        best = cand;
                    }
                }
            }
            best
        };

        let pitch = target_center.clamp(64, 81) as u8;
        prev_pitch = Some(pitch);
        let len = (section.length_beats - rel_beat).min(step);
        if len <= 0.01 {
            continue;
        }
        let vel = (0.48 + section.design.energy * 0.30 + if strong_beat { 0.06 } else { -0.04 }
            + (random.unit() - 0.5) * 0.06)
            .clamp(0.25, 0.90);
        notes.push(Note {
            pitch,
            start_beat: rel_beat,
            length_beats: len,
            velocity: vel,
            string_position: None,
        });
    }
    Ok(notes)
}

pub fn generate(
    project: &Project,
    settings: &AccompanimentSettings,
) -> Result<AccompanimentPreview, String> {
    generate_cancellable(project, settings, &AtomicBool::new(false))
}

pub fn generate_cancellable(
    project: &Project,
    settings: &AccompanimentSettings,
    cancel: &AtomicBool,
) -> Result<AccompanimentPreview, String> {
    cancelled(cancel)?;
    project.validate()?;
    let selected = sections(project, settings)?;
    let mut preview = AccompanimentPreview {
        signature: input_signature(project, settings),
        settings: settings.clone(),
        tracks: native_tracks(settings.include_counterpoint),
        harmony: Vec::new(),
        messages: Vec::new(),
        section_count: selected.len(),
        note_counts: [0; 3],
        counterpoint_note_count: 0,
        start_beat: selected[0].start_beat,
        length_beats: selected.last().unwrap().start_beat + selected.last().unwrap().length_beats
            - selected[0].start_beat,
    };
    let skipped = project
        .sections
        .iter()
        .filter(|section| section.locked)
        .count();
    if settings.section.is_none() && skipped > 0 {
        preview.messages.push(format!(
            "Skipped {skipped} locked section(s) without changing their music"
        ));
    }
    let mut working = project.clone();
    working.tracks.clear();
    clear_source_links(&mut working);
    for section in selected {
        cancelled(cancel)?;
        let has_harmony = existing_harmony(&project.harmony, section)?;
        let mut harmony_settings = project.harmony_generation.clone();
        harmony_settings.mode = if has_harmony {
            HarmonyMode::FollowExisting
        } else {
            HarmonyMode::Generate
        };
        harmony_settings.section = Some(section.id);
        harmony_settings.start_beat = section.start_beat;
        harmony_settings.length_beats = section.length_beats;
        harmony_settings.source_ids.clear();
        harmony_settings.auto_key = false;
        harmony_settings.include_parts = false;
        harmony_settings.complexity = section.design.complexity;
        harmony_settings.creativity = 1.0 - section.design.harmonic_familiarity;
        harmony_settings.seed = role_seed(
            project.harmony_generation.seed,
            section.design.seed,
            0x4841_524d,
        );
        harmony_settings.bars_per_chord = ((section.length_beats / project.beats_per_bar() / 64.0)
            .ceil() as u8)
            .clamp(harmony_settings.bars_per_chord, 4);
        harmony_settings.mood = if section.design.tension > 0.65 {
            HarmonyMood::Dark
        } else if section.design.energy > 0.65 {
            HarmonyMood::Bright
        } else {
            HarmonyMood::Neutral
        };
        let mut harmony_preview =
            harmony::generate_cancellable(&working, &harmony_settings, cancel)?;
        if !has_harmony {
            let candidate = &mut harmony_preview.candidates[0];
            let key = candidate.key.clone();
            if let Some(last) = candidate.chords.last_mut().filter(|event| !event.locked) {
                let (root, quality) = match section.design.ending {
                    SectionEnding::Open => (
                        (key.root + 7) % 12,
                        if matches!(
                            key.mode,
                            harmony::TonalMode::Major | harmony::TonalMode::Minor
                        ) {
                            ChordQuality::Dominant7
                        } else {
                            harmony::diatonic_quality(key.mode, 4, true)
                        },
                    ),
                    SectionEnding::Soft => (key.root, harmony::tonic_quality(key.mode, true)),
                    SectionEnding::Strong => (key.root, harmony::tonic_quality(key.mode, false)),
                };
                harmony::correct_chord(last, root, quality, &key)?;
                if let Some(chord) = &mut last.chord {
                    chord.explanation = format!(
                        "Section ending {:?}: {} in {}. This is a generated cadence choice, not a correction to source music.",
                        section.design.ending,
                        quality.name().to_lowercase(),
                        key.name()
                    );
                }
            }
            harmony::rescore_candidate(&working, &harmony_settings, candidate)?;
            preview.harmony.extend(candidate.chords.clone());
        }
        preview.messages.push(format!(
            "{}: {} harmony; energy {:.0}%, tension {:.0}%, seed {}",
            section.name,
            if has_harmony {
                "retained existing"
            } else {
                "new"
            },
            section.design.energy * 100.0,
            section.design.tension * 100.0,
            section.design.seed
        ));
        let section_key = harmony_preview.candidates[0].key.clone();
        let section_chords = if has_harmony {
            project
                .harmony
                .iter()
                .filter(|e| {
                    intersects(
                        section.start_beat,
                        section.start_beat + section.length_beats,
                        e.start_beat,
                        e.start_beat + e.length_beats,
                    )
                })
                .cloned()
                .collect::<Vec<_>>()
        } else {
            harmony_preview.candidates[0].chords.clone()
        };
        let (harmonized, track_id) = harmony::apply_candidate(&working, &harmony_preview, 0, None)?;
        let source = harmonized
            .find_track(track_id)
            .ok_or("Generated harmony track is missing")?;
        let mut harmony_notes = Vec::new();
        for clip in &source.clips {
            for mut note in clip.effective_notes() {
                note.start_beat += clip.start_beat - section.start_beat;
                note.velocity = (0.45 + section.design.energy * 0.35).clamp(0.35, 0.85);
                harmony_notes.push(note);
            }
        }
        working = harmonized;
        working.tracks.retain(|track| track.id != track_id);
        let bass_settings = bass::BassSettings {
            start_beat: section.start_beat,
            length_beats: section.length_beats,
            section: Some(section.id),
            activity: section.design.bass_activity,
            color: section.design.complexity * 0.5,
            groove: project.bass_generation.groove,
            syncopation: section.design.complexity * 0.5,
            fill: section.design.tension * 0.4,
            seed: role_seed(
                project.harmony_generation.seed,
                section.design.seed,
                0x4241_5353,
            ),
            target: None,
            reference_source: None,
            reference_strength: 0.0,
            ..project.bass_generation.clone()
        };
        let bass_notes = if section.design.bass_activity <= 0.0 {
            Vec::new()
        } else {
            bass::generate_cancellable(&working, &bass_settings, cancel)?.candidates[0]
                .notes
                .clone()
        };
        let drum_notes = starter_drums(
            project,
            section,
            &bass_notes,
            role_seed(
                project.harmony_generation.seed,
                section.design.seed,
                0x4452_554d,
            ),
            cancel,
        )?;
        for (index, notes) in [harmony_notes, bass_notes.clone(), drum_notes]
            .into_iter()
            .enumerate()
        {
            preview.note_counts[index] = preview.note_counts[index]
                .checked_add(notes.len())
                .ok_or("Too many accompaniment notes")?;
            if preview.note_counts[index] > MAX_ROLE_NOTES {
                return Err(
                    "Accompaniment exceeds 65536 notes in one role; shorten the selection".into(),
                );
            }
            preview.tracks[index].clips.push(Clip::midi(
                &section.name,
                section.start_beat,
                section.length_beats,
                notes,
            ));
        }
        if settings.include_counterpoint {
            let cp_notes = counterpoint_line(
                section,
                &section_key,
                &section_chords,
                &bass_notes,
                role_seed(
                    project.harmony_generation.seed,
                    section.design.seed,
                    0x4350_544e,
                ),
                cancel,
            )?;
            preview.counterpoint_note_count = preview
                .counterpoint_note_count
                .checked_add(cp_notes.len())
                .ok_or("Too many counterpoint notes")?;
            if preview.counterpoint_note_count > MAX_ROLE_NOTES {
                return Err("Counterpoint exceeds 65536 notes; shorten the selection".into());
            }
            preview.tracks[3].clips.push(Clip::midi(
                &section.name,
                section.start_beat,
                section.length_beats,
                cp_notes,
            ));
        }
    }
    preview.messages.push("New harmony follows the saved manual Harmony key/genre and section design; source melodies and recordings are not analyzed. Bass keeps the saved register and maximum-leap controls".into());
    preview.messages.push(if project.harmony_generation.genre == harmony::HarmonyGenre::JapaneseMathRock {
        "Japanese math rock uses connected graph choices; section tension/Mood does not bias this profile. Energy, complexity, familiarity and activity still shape the generated parts".into()
    } else {
        "Section tension above 65% selects the Harmony engine's darker scoring heuristic; it does not infer emotion or change the selected key mode".into()
    });
    preview.messages.push(if settings.include_counterpoint {
        "Starter drums include bar turn-around fills shaped by section ending/tension; Counterpoint renders voice-led contrary-motion melodic lines above the harmony.".into()
    } else {
        "Starter drums are a source-free kick/snare/hat grid with bass-linked kicks and turn-around fills; enable Counterpoint to add a melodic voice-led line.".into()
    });
    validate_preview(project, &preview)?;
    Ok(preview)
}

fn validate_preview(project: &Project, preview: &AccompanimentPreview) -> Result<(), String> {
    if preview.signature != input_signature(project, &preview.settings) {
        return Err("Song sections, harmony, tempo, track identities or generator controls changed. Generate accompaniment again before Apply".into());
    }
    let selected = sections(project, &preview.settings)?;
    let expected_tracks = if preview.settings.include_counterpoint {
        4
    } else {
        3
    };
    if preview.tracks.len() != expected_tracks || preview.section_count != selected.len() {
        return Err("Incomplete accompaniment preview; generate again".into());
    }
    let expected_start = selected[0].start_beat;
    let last = selected.last().unwrap();
    let expected_length = last.start_beat + last.length_beats - expected_start;
    if !preview.start_beat.is_finite()
        || !preview.length_beats.is_finite()
        || (preview.start_beat - expected_start).abs() > EPS
        || (preview.length_beats - expected_length).abs() > EPS
        || preview.harmony.len() > MAX_SECTIONS * 64
    {
        return Err("Accompaniment range or harmony count exceeds the selected sections".into());
    }
    let mut counts = [0usize; 3];
    let mut cp_count = 0usize;
    for (index, track) in preview.tracks.iter().enumerate() {
        let native_matches = matches!(
            (&track.native_instrument, index),
            (Some(NativeInstrument::Synth(_)), 0 | 1 | 3) | (Some(NativeInstrument::Drums(_)), 2)
        );
        if track.kind != TrackKind::Midi
            || track.plugin.is_some()
            || !native_matches
            || !track.effects.is_empty()
            || track.clips.len() != selected.len()
            || track.render_cache.is_some()
            || track.external_drum_rack.is_some()
            || track.external_drum_pad.is_some()
        {
            return Err(
                "Accompaniment must contain native MIDI parts with one clip per section"
                    .into(),
            );
        }
        for (clip, section) in track.clips.iter().zip(&selected) {
            if (clip.start_beat - section.start_beat).abs() > EPS
                || (clip.length_beats - section.length_beats).abs() > EPS
            {
                return Err("Accompaniment clip exceeds its section".into());
            }
            let ClipContent::Midi { notes } = &clip.content else {
                return Err("Accompaniment cannot replace source audio".into());
            };
            if index < 3 {
                counts[index] += notes.len();
            } else {
                cp_count += notes.len();
            }
            let role_total = if index < 3 { counts[index] } else { cp_count };
            if role_total > MAX_ROLE_NOTES
                || notes.iter().any(|note| {
                    !note.start_beat.is_finite()
                        || !note.length_beats.is_finite()
                        || !note.velocity.is_finite()
                        || note.pitch > 127
                        || note.start_beat < 0.0
                        || note.length_beats <= 0.0
                        || note.start_beat + note.length_beats > clip.length_beats + EPS
                        || !(0.0..=1.0).contains(&note.velocity)
                })
            {
                return Err("Invalid or excessive accompaniment MIDI notes".into());
            }
        }
    }
    if counts != preview.note_counts || cp_count != preview.counterpoint_note_count {
        return Err("Accompaniment note counts changed; generate again".into());
    }
    for section in &selected {
        let existing = existing_harmony(&project.harmony, section)?;
        let additions: Vec<_> = preview
            .harmony
            .iter()
            .filter(|event| {
                intersects(
                    section.start_beat,
                    section.start_beat + section.length_beats,
                    event.start_beat,
                    event.start_beat + event.length_beats,
                )
            })
            .cloned()
            .collect();
        if existing && !additions.is_empty() || !existing && !existing_harmony(&additions, section)?
        {
            return Err(
                "Accompaniment must preserve existing harmony and completely cover new harmony"
                    .into(),
            );
        }
    }
    if preview.harmony.iter().any(|event| {
        !selected.iter().any(|section| {
            event.start_beat >= section.start_beat - EPS
                && event.start_beat + event.length_beats
                    <= section.start_beat + section.length_beats + EPS
        })
    }) {
        return Err("Generated harmony lies outside the selected sections".into());
    }
    let ids: HashSet<_> = project.tracks.iter().map(|track| track.id).collect();
    if preview.tracks.iter().any(|track| ids.contains(&track.id)) {
        return Err("Accompaniment cannot replace an existing track".into());
    }
    Ok(())
}

/// One caller-owned UI checkpoint commits this entire source-preserving result.
pub fn apply_preview(project: &Project, preview: &AccompanimentPreview) -> Result<Project, String> {
    project.validate()?;
    validate_preview(project, preview)?;
    let mut next = project.clone();
    next.tracks.extend(preview.tracks.clone());
    // Preserve the exact original chord prefix as well as every chord value.
    // Consumers resolve their own chronological spans; no source ordering needs
    // to change to append harmony in previously empty sections.
    next.harmony.extend(preview.harmony.clone());
    next.validate()?;
    Ok(next)
}

/// Audition owns only the newly generated native sources. Original VSTs are
/// never instantiated for this preview; the original project remains intact.
pub fn preview_project(
    project: &Project,
    preview: &AccompanimentPreview,
) -> Result<Project, String> {
    let mut isolated = apply_preview(project, preview)?;
    isolated.tracks = preview.tracks.clone();
    clear_source_links(&mut isolated);
    isolated.master_effects.clear();
    isolated.master_automation.clear();
    isolated.loop_region = None;
    isolated.validate()?;
    Ok(isolated)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::song::SectionDesign;

    fn project() -> Project {
        let mut project = Project::new();
        project.sections.push(SongSection::new("Verse", 0.0, 16.0));
        project
            .sections
            .push(SongSection::new("Chorus", 16.0, 16.0));
        project.sections[0].design.energy = 0.2;
        project.sections[0].design.bass_activity = 0.25;
        project.sections[0].design.drum_activity = 0.25;
        project.sections[1].design.energy = 0.9;
        project.sections[1].design.bass_activity = 0.9;
        project.sections[1].design.drum_activity = 0.9;
        project.sections[1].design.complexity = 0.9;
        project
    }

    fn music(preview: &AccompanimentPreview) -> Vec<Vec<Vec<Note>>> {
        preview
            .tracks
            .iter()
            .map(|track| track.clips.iter().map(Clip::effective_notes).collect())
            .collect()
    }

    #[test]
    fn section_accompaniment_generates_three_native_roles_without_touching_sources() {
        let mut project = project();
        let source = project.add_track(TrackKind::Midi);
        project
            .find_track_mut(source)
            .unwrap()
            .clips
            .push(Clip::midi(
                "Original",
                0.0,
                32.0,
                vec![Note {
                    pitch: 60,
                    start_beat: 1.0,
                    length_beats: 1.0,
                    velocity: 0.7,
                    string_position: None,
                }],
            ));
        let bus = crate::routing::add_bus(&mut project, "Original instrument bus").unwrap();
        crate::routing::set_track_output(
            &mut project,
            source,
            crate::routing::RoutingDestination::Bus(bus),
        )
        .unwrap();
        project
            .routing
            .find_bus_mut(bus)
            .unwrap()
            .effects
            .push(crate::effects::AudioEffect::vst3(crate::model::PluginRef {
                path: "OriginalReturn.vst3".into(),
                class_id: "00112233445566778899AABBCCDDEEFF".into(),
                name: "Saved return".into(),
                state: vec![7, 4, 9],
                parameters: Default::default(),
            }));
        let before = serde_json::to_vec(&project).unwrap();
        let preview = generate(&project, &Default::default()).unwrap();
        assert_eq!(preview.section_count, 2);
        assert!(preview.note_counts.iter().all(|count| *count > 0));
        let applied = apply_preview(&project, &preview).unwrap();
        assert_eq!(applied.tracks.len(), project.tracks.len() + 3);
        assert_eq!(
            serde_json::to_vec(&applied.tracks[..project.tracks.len()]).unwrap(),
            serde_json::to_vec(&project.tracks).unwrap()
        );
        assert_eq!(serde_json::to_vec(&project).unwrap(), before);
        assert_eq!(applied.harmony_generation, project.harmony_generation);
        assert_eq!(applied.bass_generation, project.bass_generation);
        assert_eq!(applied.rhythm_settings, project.rhythm_settings);
        assert_eq!(applied.routing, project.routing);
        let audition = preview_project(&project, &preview).unwrap();
        assert_eq!(audition.tracks.len(), 3);
        assert!(audition.routing.is_empty());
        assert!(
            audition
                .tracks
                .iter()
                .all(|track| track.plugin.is_none() && track.native_instrument.is_some())
        );
    }

    #[test]
    fn section_accompaniment_is_musically_deterministic_and_seeded_across_roles() {
        let mut project = project();
        let first = generate(&project, &Default::default()).unwrap();
        let again = generate(&project, &Default::default()).unwrap();
        assert_eq!(music(&first), music(&again));
        assert_eq!(first.signature, again.signature);
        project.harmony_generation.seed += 7;
        let changed = generate(&project, &Default::default()).unwrap();
        assert_ne!(music(&first), music(&changed));
        assert_ne!(role_seed(1, 2, 0x4841_524d), role_seed(1, 2, 0x4241_5353));
    }

    #[test]
    fn section_arc_changes_actual_density_expression_and_silent_drum_intent() {
        let mut project = project();
        project.sections[0].design.drum_activity = 0.0;
        project.sections[0].design.bass_activity = 0.0;
        let preview = generate(&project, &Default::default()).unwrap();
        assert!(preview.tracks[1].clips[0].effective_notes().is_empty());
        assert!(preview.tracks[2].clips[0].effective_notes().is_empty());
        assert!(!preview.tracks[1].clips[1].effective_notes().is_empty());
        assert!(!preview.tracks[2].clips[1].effective_notes().is_empty());
        assert!(
            preview.tracks[0].clips[0].effective_notes()[0].velocity
                < preview.tracks[0].clips[1].effective_notes()[0].velocity
        );
    }

    #[test]
    fn section_accompaniment_retains_full_existing_harmony_and_rejects_partial_lanes() {
        let mut project = project();
        project.harmony.push(HarmonyEvent {
            id: Uuid::new_v4(),
            start_beat: 0.0,
            length_beats: 16.0,
            name: "C".into(),
            locked: true,
            chord: None,
        });
        let settings = AccompanimentSettings {
            section: Some(project.sections[0].id),
            ..Default::default()
        };
        let preview = generate(&project, &settings).unwrap();
        assert!(preview.harmony.is_empty());
        let applied = apply_preview(&project, &preview).unwrap();
        assert_eq!(
            serde_json::to_vec(&applied.harmony).unwrap(),
            serde_json::to_vec(&project.harmony).unwrap()
        );
        for note in preview.tracks[1].clips[0].effective_notes() {
            if note.start_beat.rem_euclid(project.beats_per_bar()) < EPS {
                assert_eq!(
                    note.pitch % 12,
                    0,
                    "Strong bass attacks must follow the existing C harmony"
                );
            }
        }
        project.harmony[0].length_beats = 8.0;
        assert!(
            generate(&project, &settings)
                .unwrap_err()
                .contains("partial harmony")
        );
    }

    #[test]
    fn section_locks_stale_previews_cancellation_and_tampered_notes_are_rejected() {
        let mut project = project();
        project.sections[0].locked = true;
        assert!(
            generate(
                &project,
                &AccompanimentSettings {
                    section: Some(project.sections[0].id),
                    ..Default::default()
                }
            )
            .is_err()
        );
        let preview = generate(&project, &Default::default()).unwrap();
        assert_eq!(preview.section_count, 1);
        assert!(!preview.messages.is_empty());
        assert!(
            generate_cancellable(&project, &Default::default(), &AtomicBool::new(true)).is_err()
        );
        project.sections[1].design.energy = 0.4;
        assert!(apply_preview(&project, &preview).is_err());
        project.sections[1].design.energy = 0.9;
        let mut invalid = preview.clone();
        if let ClipContent::Midi { notes } = &mut invalid.tracks[0].clips[0].content {
            notes[0].length_beats = 1e6;
        }
        assert!(apply_preview(&project, &invalid).is_err());
    }

    #[test]
    fn modal_section_endings_keep_the_selected_scale_in_all_three_generated_parts() {
        use harmony::TonalMode;
        for (mode, strong, soft, open) in [
            (
                TonalMode::Dorian,
                ChordQuality::Minor,
                ChordQuality::Minor7,
                ChordQuality::Minor7,
            ),
            (
                TonalMode::Mixolydian,
                ChordQuality::Major,
                ChordQuality::Dominant7,
                ChordQuality::Minor7,
            ),
            (
                TonalMode::Lydian,
                ChordQuality::Major,
                ChordQuality::Major7,
                ChordQuality::Major7,
            ),
        ] {
            for (ending, expected) in [
                (SectionEnding::Strong, strong),
                (SectionEnding::Soft, soft),
                (SectionEnding::Open, open),
            ] {
                let mut source = project();
                source.sections.truncate(1);
                source.sections[0].length_beats = 4.0;
                source.sections[0].design.ending = ending;
                source.harmony_generation.auto_key = false;
                source.harmony_generation.tonal_mode = mode;
                source.harmony_generation.genre = harmony::HarmonyGenre::JapaneseMathRock;
                let before = serde_json::to_vec(&source).unwrap();
                let preview = generate(&source, &Default::default()).unwrap();
                let chord = preview.harmony.last().unwrap().chord.as_ref().unwrap();
                assert_eq!(chord.quality, expected, "{mode:?} {ending:?}");
                assert_eq!(
                    chord.root,
                    if ending == SectionEnding::Open { 7 } else { 0 }
                );
                assert!(
                    chord
                        .notes
                        .iter()
                        .all(|pitch| mode.intervals().contains(&(pitch % 12)))
                );
                let applied = apply_preview(&source, &preview).unwrap();
                applied.validate().unwrap();
                assert_eq!(applied.tracks.len(), source.tracks.len() + 3);
                assert_eq!(serde_json::to_vec(&source).unwrap(), before);
            }
        }
    }

    #[test]
    fn section_accompaniment_respects_odd_meter_and_ending_and_does_not_fabricate_rhythm_evidence()
    {
        let mut project = project();
        project.time_signature = [7, 8];
        project.sections.truncate(1);
        project.sections[0].length_beats = 14.0;
        project.sections[0].design = SectionDesign {
            ending: SectionEnding::Open,
            ..Default::default()
        };
        let original_ideas = serde_json::to_vec(&project.raw_ideas).unwrap();
        let preview = generate(&project, &Default::default()).unwrap();
        assert_eq!(
            preview
                .harmony
                .last()
                .unwrap()
                .chord
                .as_ref()
                .unwrap()
                .quality,
            ChordQuality::Dominant7
        );
        let drums = preview.tracks[2].clips[0].effective_notes();
        for time in [0.0, 3.5, 7.0, 10.5] {
            assert!(
                drums
                    .iter()
                    .any(|note| note.pitch == 36 && (note.start_beat - time).abs() < EPS)
            );
        }
        assert!(
            drums
                .iter()
                .all(|note| note.start_beat + note.length_beats <= 14.0 + EPS)
        );
        assert_eq!(
            serde_json::to_vec(&project.raw_ideas).unwrap(),
            original_ideas
        );
    }

    #[test]
    fn starter_drums_align_every_bar_and_backbeat_in_eighth_and_sixteenth_meters() {
        for denominator in [8, 16] {
            for complexity in [0.2, 0.9] {
                let mut project = project();
                project.time_signature = [7, denominator];
                let bar = project.beats_per_bar();
                let unit = 4.0 / f64::from(denominator);
                let section = &mut project.sections[0];
                section.length_beats = bar * 4.0;
                section.design.energy = 1.0;
                section.design.drum_activity = 1.0;
                section.design.complexity = complexity;
                let subdivision = if complexity > 0.65 { 4.0 } else { 2.0 };
                let notes = starter_drums(
                    &project,
                    &project.sections[0],
                    &[],
                    123,
                    &AtomicBool::new(false),
                )
                .unwrap();
                for bar_index in 0..4 {
                    let start = bar_index as f64 * bar;
                    assert!(
                        notes.iter().any(|note| {
                            note.pitch == 36 && (note.start_beat - start).abs() < EPS
                        })
                    );
                    for backbeat in [unit, unit * 3.0] {
                        assert!(notes.iter().any(|note| {
                            note.pitch == 38 && (note.start_beat - start - backbeat).abs() < EPS
                        }));
                    }
                }
                assert!(notes.iter().all(|note| {
                    (note.start_beat / (unit / subdivision)
                        - (note.start_beat / (unit / subdivision)).round())
                    .abs()
                        < EPS
                        && note.start_beat + note.length_beats <= bar * 4.0 + EPS
                }));
            }
        }
    }

    #[test]
    fn source_free_generation_ignores_stale_ideas_preserves_sources_and_uses_manual_key_and_bass_limits()
     {
        let mut project = project();
        project.sections.truncate(1);
        project.sections[0].design.ending = SectionEnding::Strong;
        project.harmony_generation.root = 2;
        project.harmony_generation.tonal_mode = harmony::TonalMode::Minor;
        project.bass_generation.low_note = 40;
        project.bass_generation.high_note = 52;
        project.bass_generation.max_leap = 12;
        let midi = project.add_track(TrackKind::Midi);
        project.find_track_mut(midi).unwrap().clips.push(Clip::midi(
            "Untouched old MIDI",
            0.0,
            16.0,
            vec![Note {
                pitch: 79,
                start_beat: 0.0,
                length_beats: 8.0,
                velocity: 0.8,
                string_position: None,
            }],
        ));
        let idea = project.add_track(TrackKind::Idea);
        let clip = Clip {
            id: Uuid::new_v4(),
            name: "Untouched stale recording".into(),
            start_beat: 0.0,
            length_beats: 16.0,
            source_offset_beats: 0.0,
            locked: true,
            source_clip: None,
            audio_edit: Default::default(),
            warp_source: None,
            midi_controls: Vec::new(),
            content: ClipContent::Audio {
                path: "immutable-source.wav".into(),
                peaks: vec![0.1, 0.2],
                source_duration_seconds: 8.0,
            },
        };
        let clip_id = clip.id;
        project.find_track_mut(idea).unwrap().clips.push(clip);
        let mut raw = crate::ideas::RawIdea::new(clip_id);
        raw.analysis = Some(crate::ideas::IdeaAnalysis {
            signature: "stale-source-signature".into(),
            detector_version: 1,
            source_length_beats: 16.0,
            role: "Melody".into(),
            raw_notes: vec![],
            notes: vec![],
            observations: vec![],
            phrases: vec![],
            confidence: 0.8,
            warnings: vec![],
        });
        project.raw_ideas.push(raw);
        project.harmony_generation.source_ids = vec![clip_id];
        project.bass_generation.reference_source = Some(clip_id);
        project.bass_generation.target = Some(midi);
        project.rhythm_settings.source = Some(clip_id);
        project.rhythm_settings.target = Some(midi);
        project.validate().unwrap();
        let before = serde_json::to_vec(&project).unwrap();
        let generated = generate(&project, &Default::default()).unwrap();
        let last = generated.harmony.last().unwrap().chord.as_ref().unwrap();
        assert_eq!((last.root, last.quality), (2, ChordQuality::Minor));
        assert!(
            generated.tracks[1].clips[0]
                .effective_notes()
                .iter()
                .all(|note| (40..=52).contains(&note.pitch))
        );
        let mut clean = project.clone();
        clean.tracks.clear();
        clear_source_links(&mut clean);
        assert_eq!(
            music(&generated),
            music(&generate(&clean, &Default::default()).unwrap())
        );
        let applied = apply_preview(&project, &generated).unwrap();
        assert_eq!(
            serde_json::to_vec(&applied.tracks[..project.tracks.len()]).unwrap(),
            serde_json::to_vec(&project.tracks).unwrap()
        );
        assert_eq!(applied.raw_ideas, project.raw_ideas);
        assert_eq!(serde_json::to_vec(&project).unwrap(), before);
        preview_project(&project, &generated)
            .unwrap()
            .validate()
            .unwrap();
        project.harmony_generation.root = 7;
        let changed = generate(&project, &Default::default()).unwrap();
        assert_eq!(
            changed.harmony.last().unwrap().chord.as_ref().unwrap().root,
            7
        );
        assert_ne!(music(&generated), music(&changed));
    }

    #[test]
    fn apply_appends_harmony_without_reordering_any_original_chord() {
        let mut project = project();
        for (start, name) in [(56.0, "C"), (40.0, "G7")] {
            project.harmony.push(HarmonyEvent {
                id: Uuid::new_v4(),
                name: name.into(),
                start_beat: start,
                length_beats: 8.0,
                locked: true,
                chord: None,
            });
        }
        let original = serde_json::to_vec(&project.harmony).unwrap();
        let preview = generate(&project, &Default::default()).unwrap();
        assert!(!preview.harmony.is_empty());
        let applied = apply_preview(&project, &preview).unwrap();
        assert_eq!(
            serde_json::to_vec(&applied.harmony[..project.harmony.len()]).unwrap(),
            original
        );
    }

    #[test]
    fn infeasible_saved_bass_constraints_fail_without_relaxing_them_or_changing_music() {
        let mut project = project();
        project.sections.truncate(1);
        project.sections[0].design.ending = SectionEnding::Strong;
        project.harmony_generation.root = 2;
        project.harmony_generation.tonal_mode = harmony::TonalMode::Minor;
        project.bass_generation.low_note = 40;
        project.bass_generation.high_note = 52;
        project.bass_generation.max_leap = 3;
        let before = serde_json::to_vec(&project).unwrap();
        let error = generate(&project, &Default::default()).unwrap_err();
        assert!(error.contains("Cannot reach"), "Unexpected error: {error}");
        assert_eq!(serde_json::to_vec(&project).unwrap(), before);
    }

    #[test]
    fn signature_tracks_musical_inputs_and_keeps_unrelated_large_plugin_mix_and_source_edits() {
        let mut project = project();
        project.sections.truncate(1);
        let original = project.add_track(TrackKind::Midi);
        let track = project.find_track_mut(original).unwrap();
        track.plugin = Some(crate::model::PluginRef {
            path: "never-instantiated.vst3".into(),
            class_id: "0".repeat(32),
            name: "Opaque source instrument".into(),
            state: vec![7; 2 * 1024 * 1024],
            parameters: Default::default(),
        });
        track.clips.push(Clip::midi(
            "Preserved source MIDI",
            0.0,
            16.0,
            vec![Note {
                pitch: 60,
                start_beat: 0.0,
                length_beats: 1.0,
                velocity: 0.5,
                string_position: None,
            }],
        ));
        let settings = AccompanimentSettings::default();
        let preview = generate(&project, &settings).unwrap();
        let before_signature = input_signature(&project, &settings);
        project.master_gain = 0.4;
        let track = project.find_track_mut(original).unwrap();
        track.gain = 0.3;
        track.pan = -0.5;
        track.plugin.as_mut().unwrap().state.fill(9);
        if let ClipContent::Midi { notes } = &mut track.clips[0].content {
            notes[0].pitch = 79;
            notes[0].velocity = 0.9;
        }
        assert_eq!(input_signature(&project, &settings), before_signature);
        let current_sources = serde_json::to_vec(&project.tracks).unwrap();
        let applied = apply_preview(&project, &preview).unwrap();
        assert_eq!(
            serde_json::to_vec(&applied.tracks[..project.tracks.len()]).unwrap(),
            current_sources
        );
        assert_eq!(applied.master_gain, project.master_gain);
        assert_ne!(input_signature(&applied, &settings), before_signature);

        let mut changed = project.clone();
        changed.sections[0].design.seed += 1;
        assert_ne!(input_signature(&changed, &settings), before_signature);
        changed = project.clone();
        changed.sections[0].locked = true;
        assert_ne!(input_signature(&changed, &settings), before_signature);
        changed = project.clone();
        changed.harmony_generation.root = 2;
        assert_ne!(input_signature(&changed, &settings), before_signature);
        changed = project.clone();
        changed.bass_generation.max_leap = 3;
        assert_ne!(input_signature(&changed, &settings), before_signature);
        changed = project.clone();
        changed.harmony.push(HarmonyEvent {
            id: Uuid::new_v4(),
            name: "C".into(),
            start_beat: 0.0,
            length_beats: 16.0,
            locked: true,
            chord: None,
        });
        assert_ne!(input_signature(&changed, &settings), before_signature);
        changed = project.clone();
        changed.bpm += 1.0;
        assert_ne!(input_signature(&changed, &settings), before_signature);
        changed = project.clone();
        changed.add_track(TrackKind::Midi);
        assert_ne!(input_signature(&changed, &settings), before_signature);
    }

    #[test]
    fn generated_native_parts_export_audible_finite_audio_with_aligned_duration_and_immutable_sources()
     {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("original.wav");
        let mut writer = hound::WavWriter::create(
            &source,
            hound::WavSpec {
                channels: 2,
                sample_rate: 16_000,
                bits_per_sample: 32,
                sample_format: hound::SampleFormat::Float,
            },
        )
        .unwrap();
        for index in 0..2000 {
            let value = (std::f32::consts::TAU * 440.0 * index as f32 / 16_000.0).sin() * 0.1;
            writer.write_sample(value).unwrap();
            writer.write_sample(value * 0.8).unwrap();
        }
        writer.finalize().unwrap();
        let source_bytes = std::fs::read(&source).unwrap();
        let mut project = Project::new();
        project.sections.push(SongSection::new("Starter", 0.0, 4.0));
        let original = project.add_track(TrackKind::Audio);
        project
            .add_recorded_audio(&source, original, 0.0, None)
            .unwrap();
        project.find_track_mut(original).unwrap().clips[0].locked = true;
        let source_project = serde_json::to_vec(&project).unwrap();
        let preview = generate(&project, &Default::default()).unwrap();
        let audition = preview_project(&project, &preview).unwrap();
        let audition_bytes = serde_json::to_vec(&audition).unwrap();
        let tail = audition
            .tracks
            .iter()
            .filter_map(|track| track.native_instrument.as_ref())
            .map(NativeInstrument::release_seconds)
            .fold(0.0_f64, f64::max)
            .clamp(2.0, 30.0);
        let expected_seconds = audition.seconds_at_beat(4.0) + tail;
        let report = crate::export::export_audio(
            &audition,
            directory.path(),
            &directory.path().join("native-parts"),
            crate::export::ExportKind::GeneratedParts,
            crate::export::ExportOptions {
                quality: crate::export::RenderQuality::HighQuality,
                sample_rate: 16_000,
                ..Default::default()
            },
            &AtomicBool::new(false),
        )
        .unwrap();
        let waves: Vec<_> = report
            .files
            .iter()
            .filter(|file| file.format == "float32 WAV")
            .collect();
        assert_eq!(waves.len(), 3);
        assert_eq!(
            report
                .files
                .iter()
                .filter(|file| file.format == "MIDI")
                .count(),
            3
        );
        let mut frame_count = None;
        for file in waves {
            let mut reader = hound::WavReader::open(&file.path).unwrap();
            assert_eq!(reader.spec().sample_rate, 16_000);
            assert_eq!(reader.spec().channels, 2);
            assert_eq!(reader.spec().sample_format, hound::SampleFormat::Float);
            let frames = reader.duration();
            if let Some(expected) = frame_count {
                assert_eq!(
                    frames, expected,
                    "Parts must retain common song timing and tails"
                );
            } else {
                frame_count = Some(frames);
            }
            assert!((f64::from(frames) / 16_000.0 - expected_seconds).abs() <= 1.0 / 16_000.0);
            let mut peak = 0.0_f32;
            for sample in reader.samples::<f32>() {
                let value = sample.unwrap();
                assert!(value.is_finite());
                peak = peak.max(value.abs());
            }
            assert!(
                peak > 1e-4,
                "{} must contain audible native audio",
                file.path.display()
            );
        }
        assert_eq!(serde_json::to_vec(&project).unwrap(), source_project);
        assert_eq!(serde_json::to_vec(&audition).unwrap(), audition_bytes);
        assert_eq!(std::fs::read(&source).unwrap(), source_bytes);
    }

    #[test]
    fn counterpoint_and_drum_fills_follow_section_arc_deterministically() {
        let mut project = project();
        project.sections[1].design.ending = SectionEnding::Strong;
        let baseline = generate(&project, &AccompanimentSettings::default()).unwrap();
        assert_eq!(baseline.tracks.len(), 3);
        assert_eq!(baseline.counterpoint_note_count, 0);

        let chorus_drums = baseline.tracks[2].clips[1].effective_notes();
        assert!(
            chorus_drums.iter().any(|n| n.pitch == 49 && n.start_beat.abs() < EPS),
            "High-energy chorus downbeat should include crash accent"
        );
        assert!(
            chorus_drums
                .iter()
                .any(|n| n.start_beat >= 15.0 - EPS && matches!(n.pitch, 41 | 43 | 45 | 47)),
            "Final bar of multi-bar chorus should include tom turnaround fill notes"
        );
        assert!(
            chorus_drums
                .iter()
                .all(|n| (n.start_beat / 0.25 - (n.start_beat / 0.25).round()).abs() < EPS),
            "Turnaround fill notes must stay on the 16th-note step grid"
        );

        let cp_settings = AccompanimentSettings {
            section: None,
            include_counterpoint: true,
        };
        let with_cp = generate(&project, &cp_settings).unwrap();
        let again = generate(&project, &cp_settings).unwrap();
        assert_eq!(music(&with_cp), music(&again));
        assert_eq!(with_cp.tracks.len(), 4);
        assert_eq!(with_cp.tracks[3].name, "Song accompaniment · Counterpoint");
        assert!(with_cp.counterpoint_note_count > 0);
        for (clip, section) in with_cp.tracks[3].clips.iter().zip(&project.sections) {
            let notes = clip.effective_notes();
            assert!(!notes.is_empty());
            for note in notes {
                assert!((64..=81).contains(&note.pitch));
                assert!(note.start_beat.is_finite() && note.start_beat >= 0.0);
                assert!(note.length_beats.is_finite() && note.length_beats > 0.0);
                assert!(note.start_beat + note.length_beats <= section.length_beats + EPS);
                assert!(note.velocity.is_finite() && (0.0..=1.0).contains(&note.velocity));
            }
        }

        let audition = preview_project(&project, &with_cp).unwrap();
        assert_eq!(audition.tracks.len(), 4);
        let applied = apply_preview(&project, &with_cp).unwrap();
        assert_eq!(applied.tracks.len(), project.tracks.len() + 4);

        let mut tampered = with_cp.clone();
        tampered.counterpoint_note_count = tampered.counterpoint_note_count.saturating_sub(1);
        assert!(validate_preview(&project, &tampered).is_err());

        project.sections[1].design.seed += 11;
        let reseeded = generate(&project, &cp_settings).unwrap();
        assert_ne!(
            reseeded.tracks[3].clips[1].effective_notes(),
            with_cp.tracks[3].clips[1].effective_notes()
        );
    }
}
