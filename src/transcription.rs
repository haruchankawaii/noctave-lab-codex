//! Validated offline polyphonic transcription, independent of Raw Idea interpretation.
use crate::model::{Clip, Note, Project, Track, TrackKind};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

pub const ROLES: [&str; 4] = ["piano", "strings", "flute", "vocal"];
const MAX_BYTES: u64 = 32 * 1024 * 1024;
const MAX_NOTES: usize = 100_000;

#[derive(Clone, Debug, Deserialize)]
pub struct TranscriptSource {
    pub sha256: String,
    pub file_name: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct TranscriptNote {
    pub start_seconds: f64,
    pub duration_seconds: f64,
    pub pitch: u8,
    pub velocity: f32,
    pub confidence: f32,
    #[serde(default)]
    pub channels: Vec<u8>,
    #[serde(default)]
    pub key_offset_seconds: Option<f64>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Transcript {
    pub schema_version: u32,
    pub engine_version: String,
    pub role: String,
    pub duration_seconds: f64,
    pub source: TranscriptSource,
    pub notes: Vec<TranscriptNote>,
    #[serde(default)]
    pub warnings: Vec<String>,
    #[serde(default)]
    pub pedal_events: Vec<PedalEvent>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct PedalEvent {
    pub start_seconds: f64,
    pub duration_seconds: f64,
    #[serde(default)]
    pub channels: Vec<u8>,
    #[serde(default)]
    pub confidence: Option<f32>,
}

fn cancelled(flag: &AtomicBool) -> Result<(), String> {
    if flag.load(Ordering::Relaxed) {
        Err("MIDI conversion cancelled".into())
    } else {
        Ok(())
    }
}

/// Result files are job-owned; the input hash binds notes to the unchanged snapshot.
pub fn validate_transcript(
    result: &Path,
    input: &Path,
    role: &str,
    flag: &AtomicBool,
) -> Result<Transcript, String> {
    cancelled(flag)?;
    let mut file = fs::File::open(result).map_err(|e| format!("Cannot read MIDI result: {e}"))?;
    if file.metadata().map_err(|e| e.to_string())?.len() > MAX_BYTES {
        return Err("MIDI result exceeds the supported size".into());
    }
    let mut bytes = Vec::new();
    Read::by_ref(&mut file)
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err("MIDI result exceeds the supported size".into());
    }
    cancelled(flag)?;
    let transcript: Transcript =
        serde_json::from_slice(&bytes).map_err(|e| format!("Invalid MIDI result: {e}"))?;
    validate_notes(&transcript, role, flag)?;
    let expected = source_hash(input, flag)?;
    cancelled(flag)?;
    if transcript.source.sha256.to_ascii_lowercase() != expected
        || transcript.source.file_name.is_empty()
    {
        return Err("MIDI result belongs to a different audio source".into());
    }
    if input
        .extension()
        .is_some_and(|e| e.to_string_lossy().eq_ignore_ascii_case("wav"))
    {
        let wave = hound::WavReader::open(input)
            .map_err(|e| format!("Cannot verify MIDI source WAV: {e}"))?;
        let spec = wave.spec();
        if spec.sample_rate == 0 || spec.channels == 0 {
            return Err("Invalid MIDI source WAV".into());
        }
        let duration = f64::from(wave.duration()) / f64::from(spec.sample_rate);
        if (duration - transcript.duration_seconds).abs() > 0.02 {
            return Err("MIDI result duration does not match the source audio".into());
        }
    }
    Ok(transcript)
}

fn source_hash(path: &Path, flag: &AtomicBool) -> Result<String, String> {
    let mut file = fs::File::open(path).map_err(|e| e.to_string())?;
    let mut hash = Sha256::new();
    let mut buffer = [0_u8; 65536];
    loop {
        cancelled(flag)?;
        let count = file.read(&mut buffer).map_err(|e| e.to_string())?;
        if count == 0 {
            break;
        }
        hash.update(&buffer[..count]);
    }
    Ok(format!("{:x}", hash.finalize()))
}

pub fn validate_notes(
    transcript: &Transcript,
    role: &str,
    flag: &AtomicBool,
) -> Result<(), String> {
    if transcript.schema_version != 1
        || transcript.engine_version != "1.0.0"
        || !ROLES.contains(&role)
        || transcript.role != role
        || !transcript.duration_seconds.is_finite()
        || !(0.0..=1800.0).contains(&transcript.duration_seconds)
        || transcript.duration_seconds == 0.0
        || transcript.notes.len() > MAX_NOTES
        || transcript.warnings.len() > 128
        || transcript.warnings.iter().any(|v| v.len() > 4096)
        || transcript.pedal_events.len() > MAX_NOTES
        || transcript.pedal_events.iter().any(|event| {
            !event.start_seconds.is_finite()
                || event.start_seconds < 0.0
                || !event.duration_seconds.is_finite()
                || event.duration_seconds <= 0.0
                || event.start_seconds + event.duration_seconds
                    > transcript.duration_seconds + 0.00001
                || event.channels.len() > 2
                || event.channels.iter().any(|v| *v > 1)
                || event.channels.windows(2).any(|v| v[0] >= v[1])
                || event
                    .confidence
                    .is_some_and(|v| !v.is_finite() || !(0.0..=1.0).contains(&v))
        })
    {
        return Err("Unsupported or invalid MIDI transcript".into());
    }
    if transcript.source.sha256.len() != 64
        || !transcript
            .source
            .sha256
            .bytes()
            .all(|b| b.is_ascii_hexdigit())
    {
        return Err("MIDI transcript has an invalid source hash".into());
    }
    let mut previous = None;
    let mut last_end: HashMap<u8, f64> = HashMap::new();
    for (index, note) in transcript.notes.iter().enumerate() {
        if index.is_multiple_of(1024) {
            cancelled(flag)?;
        }
        let end = note.start_seconds + note.duration_seconds;
        if note.pitch > 127
            || !note.start_seconds.is_finite()
            || note.start_seconds < 0.0
            || !note.duration_seconds.is_finite()
            || note.duration_seconds <= 0.0
            || !end.is_finite()
            || end <= note.start_seconds
            || end > transcript.duration_seconds + 0.00001
            || !note.velocity.is_finite()
            || !(0.0..=1.0).contains(&note.velocity)
            || !note.confidence.is_finite()
            || !(0.0..=1.0).contains(&note.confidence)
            || note.channels.len() > 2
            || note.channels.iter().any(|v| *v > 1)
            || note.channels.windows(2).any(|v| v[0] >= v[1])
            || note
                .key_offset_seconds
                .is_some_and(|v| !v.is_finite() || v < note.start_seconds || v > end + 0.00001)
        {
            return Err("MIDI transcript contains invalid note timing or values".into());
        }
        if previous.is_some_and(|(start, pitch)| {
            note.start_seconds < start || (note.start_seconds == start && note.pitch < pitch)
        }) {
            return Err("MIDI notes must be ordered by onset and pitch".into());
        }
        if last_end
            .get(&note.pitch)
            .is_some_and(|end| note.start_seconds < *end - 0.00001)
        {
            return Err("MIDI transcript overlaps two attacks of the same pitch".into());
        }
        previous = Some((note.start_seconds, note.pitch));
        last_end.insert(note.pitch, end);
    }
    cancelled(flag)
}

/// Preserve measured timing through tempo changes, including overlapping voices.
pub fn midi_track(
    transcript: &Transcript,
    project: &Project,
    start_beat: f64,
    name: &str,
    source_clip: Option<uuid::Uuid>,
) -> Result<Track, String> {
    validate_notes(transcript, &transcript.role, &AtomicBool::new(false))?;
    if !start_beat.is_finite() || start_beat < 0.0 {
        return Err("Invalid MIDI destination position".into());
    }
    let length = project.advance_beats(start_beat, transcript.duration_seconds) - start_beat;
    let mut notes = Vec::with_capacity(transcript.notes.len());
    for note in &transcript.notes {
        let absolute_start = project.advance_beats(start_beat, note.start_seconds);
        let absolute_end = project.advance_beats(
            start_beat,
            (note.start_seconds + note.duration_seconds).min(transcript.duration_seconds),
        );
        notes.push(Note {
            pitch: note.pitch,
            start_beat: absolute_start - start_beat,
            length_beats: absolute_end - absolute_start,
            velocity: note.velocity,
            string_position: None,
        });
    }
    let mut track = Track::new(TrackKind::Midi);
    track.name = format!("{} · MIDI · {name}", transcript.role);
    track.role = Some(transcript.role.clone());
    track.native_instrument = Some(crate::synth::NativeInstrument::Synth(Default::default()));
    let mut clip = Clip::midi("Audio transcription", start_beat, length, notes);
    clip.source_clip = source_clip;
    track.clips.push(clip);
    Ok(track)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn transcript() -> Transcript {
        serde_json::from_value(serde_json::json!({
            "schema_version":1,"engine_version":"1.0.0","role":"piano",
            "duration_seconds":2.0,"source":{"sha256":"0".repeat(64),"file_name":"piano.wav"},
            "notes":[
                {"start_seconds":0.0,"duration_seconds":1.0,"pitch":36,"velocity":0.6,"confidence":0.9},
                {"start_seconds":0.0,"duration_seconds":0.4,"pitch":72,"velocity":0.4,"confidence":0.8},
                {"start_seconds":0.5,"duration_seconds":0.4,"pitch":72,"velocity":0.5,"confidence":0.8}
            ]
        })).unwrap()
    }
    #[test]
    fn overlapping_bass_treble_and_repeated_attacks_are_preserved() {
        let source = transcript();
        let project = Project::new();
        let track = midi_track(&source, &project, 8.0, "source", None).unwrap();
        let notes = track.clips[0].effective_notes();
        assert_eq!(
            notes.iter().map(|n| n.pitch).collect::<Vec<_>>(),
            [36, 72, 72]
        );
        assert!(notes[0].length_beats > notes[1].length_beats);
        assert!(notes[2].start_beat > notes[1].start_beat + notes[1].length_beats);
    }
    #[test]
    fn rejects_same_pitch_overlap_unordered_and_invalid_notes() {
        let flag = AtomicBool::new(false);
        let mut source = transcript();
        source.notes[2].start_seconds = 0.2;
        assert!(validate_notes(&source, "piano", &flag).is_err());
        source = transcript();
        source.notes.swap(0, 1);
        assert!(validate_notes(&source, "piano", &flag).is_err());
        source = transcript();
        source.notes[0].confidence = f32::NAN;
        assert!(validate_notes(&source, "piano", &flag).is_err());
        source = transcript();
        source.notes[0].duration_seconds = 3.0;
        assert!(validate_notes(&source, "piano", &flag).is_err());
        flag.store(true, Ordering::Relaxed);
        assert!(validate_notes(&transcript(), "piano", &flag).is_err());
    }
    #[test]
    fn tempo_changes_preserve_elapsed_seconds_without_octave_mapping() {
        let mut project = Project::new();
        project.bpm = 120.0;
        project
            .tempo_map
            .push(crate::tempo::TempoPoint::new(9.0, 60.0, Default::default()));
        let source = transcript();
        let track = midi_track(&source, &project, 8.0, "source", None).unwrap();
        for (actual, expected) in track.clips[0].effective_notes().iter().zip(&source.notes) {
            assert_eq!(actual.pitch, expected.pitch);
            let start = 8.0 + actual.start_beat;
            assert!((project.seconds_between(8.0, start) - expected.start_seconds).abs() < 1e-9);
            assert!(
                (project.seconds_between(start, start + actual.length_beats)
                    - expected.duration_seconds)
                    .abs()
                    < 1e-9
            );
        }
    }

    #[test]
    fn source_hash_duration_and_chord_result_are_verified() {
        let temp = tempfile::tempdir().unwrap();
        let input = temp.path().join("input.wav");
        let mut writer = hound::WavWriter::create(
            &input,
            hound::WavSpec {
                channels: 2,
                sample_rate: 8000,
                bits_per_sample: 32,
                sample_format: hound::SampleFormat::Float,
            },
        )
        .unwrap();
        for _ in 0..32000 {
            writer.write_sample(0.0_f32).unwrap();
        }
        writer.finalize().unwrap();
        let mut document = serde_json::json!({"schema_version":1,"engine_version":"1.0.0","role":"strings","duration_seconds":2.0,
            "source":{"sha256":crate::separation::file_hash(&input).unwrap(),"file_name":"input.wav"},"notes":[
            {"start_seconds":0.2,"duration_seconds":1.0,"pitch":48,"velocity":0.5,"confidence":0.9},
            {"start_seconds":0.2,"duration_seconds":1.0,"pitch":55,"velocity":0.5,"confidence":0.9},
            {"start_seconds":0.2,"duration_seconds":1.0,"pitch":60,"velocity":0.5,"confidence":0.9}]});
        let result = temp.path().join("result.json");
        fs::write(&result, serde_json::to_vec(&document).unwrap()).unwrap();
        assert_eq!(
            validate_transcript(&result, &input, "strings", &AtomicBool::new(false))
                .unwrap()
                .notes
                .len(),
            3
        );
        document["duration_seconds"] = serde_json::json!(2.1);
        fs::write(&result, serde_json::to_vec(&document).unwrap()).unwrap();
        assert!(validate_transcript(&result, &input, "strings", &AtomicBool::new(false)).is_err());
        document["duration_seconds"] = serde_json::json!(2.0);
        document["source"]["sha256"] = serde_json::json!("0".repeat(64));
        fs::write(&result, serde_json::to_vec(&document).unwrap()).unwrap();
        assert!(validate_transcript(&result, &input, "strings", &AtomicBool::new(false)).is_err());
    }
}
