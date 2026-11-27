//! Standard MIDI files and real MIDI devices. No synthesized placeholder sound.
use crate::midi_expression::{self, MidiControl, MidiControlPoint};
use crate::model::{ClipContent, Note, Project, TrackKind, atomic_write};
use crate::tempo::{TempoCurve, TempoPoint};
use midly::{
    Format, Header, MetaMessage, MidiMessage as FileMessage, Smf, Timing, TrackEvent,
    TrackEventKind,
    num::{u4, u7, u14, u15, u24, u28},
};
use std::collections::{HashMap, VecDeque};
use std::fs;
use std::path::Path;
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
    mpsc::{Receiver, sync_channel},
};

const TICKS_PER_BEAT: u16 = 960;
const MAX_MIDI_FILE_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Clone, Debug)]
pub struct ImportedMidiTrack {
    pub name: String,
    pub notes: Vec<Note>,
    pub controls: Vec<MidiControlPoint>,
    pub length_beats: f64,
}

#[derive(Clone, Debug)]
pub struct MidiImport {
    pub tracks: Vec<ImportedMidiTrack>,
    /// Initial tempo and meter. The app can offer to adopt them explicitly.
    pub bpm: Option<f64>,
    /// All supported SMF tempo events, as step points on the original grid.
    pub tempo_map: Vec<TempoPoint>,
    pub time_signature: Option<[u8; 2]>,
    pub warnings: Vec<String>,
}

#[derive(Clone, Copy)]
struct ActiveNote {
    tick: u64,
    velocity: u8,
}

pub fn import_file(path: impl AsRef<Path>) -> Result<MidiImport, String> {
    let path = path.as_ref();
    let metadata =
        fs::metadata(path).map_err(|e| format!("Cannot open MIDI {}: {e}", path.display()))?;
    if metadata.len() > MAX_MIDI_FILE_BYTES {
        return Err("MIDI file exceeds the 64 MiB import limit".into());
    }
    let bytes = fs::read(path).map_err(|e| format!("Cannot read MIDI file: {e}"))?;
    let smf = Smf::parse(&bytes).map_err(|e| format!("Invalid MIDI file: {e}"))?;
    if smf.header.format == Format::Sequential {
        return Err(
            "Sequential (type 2) MIDI contains independent songs; export type 0 or type 1 first"
                .into(),
        );
    }
    let ticks_per_beat =
        match smf.header.timing {
            Timing::Metrical(ticks) if ticks.as_int() > 0 => ticks.as_int() as f64,
            Timing::Metrical(_) => return Err("MIDI ticks per beat must be nonzero".into()),
            Timing::Timecode(_, _) => return Err(
                "SMPTE/timecode MIDI has no musical beat grid; export a metrical MIDI file first"
                    .into(),
            ),
        };
    let mut imported = MidiImport {
        tracks: Vec::new(),
        bpm: None,
        tempo_map: Vec::new(),
        time_signature: None,
        warnings: Vec::new(),
    };
    let mut imported_tempos = std::collections::BTreeMap::new();
    let mut unsupported_tempo = false;
    let mut meter_count = 0;
    let mut first_meter_tick = u64::MAX;
    let mut has_expression = false;
    for (track_index, events) in smf.tracks.iter().enumerate() {
        let mut name = format!("MIDI {}", track_index + 1);
        let mut tick = 0_u64;
        let mut active: HashMap<(u8, u8), VecDeque<ActiveNote>> = HashMap::new();
        let mut sustained: HashMap<u8, Vec<(u8, ActiveNote)>> = HashMap::new();
        let mut pedal = [false; 16];
        let mut notes = Vec::new();
        let mut controls = Vec::new();
        let note_channels = events.iter().fold(0_u16, |channels, event| match event.kind {
            TrackEventKind::Midi { channel, message: FileMessage::NoteOn { vel, .. } } if vel.as_int() > 0 => {
                channels | (1 << channel.as_int())
            }
            _ => channels,
        });
        let separate_pedal = note_channels.count_ones() == 1;
        let mut incomplete_count = 0;
        for event in events {
            tick = tick
                .checked_add(event.delta.as_int() as u64)
                .ok_or("MIDI timeline overflow")?;
            match event.kind {
                TrackEventKind::Meta(MetaMessage::TrackName(raw)) if !raw.is_empty() => {
                    name = String::from_utf8_lossy(raw).into_owned()
                }
                TrackEventKind::Meta(MetaMessage::Tempo(tempo)) => {
                    let bpm = 60_000_000.0 / tempo.as_int() as f64;
                    if crate::tempo::validate_bpm(bpm).is_ok() {
                        imported_tempos.insert(tick, bpm);
                    } else {
                        unsupported_tempo = true;
                    }
                }
                TrackEventKind::Meta(MetaMessage::TimeSignature(numerator, exponent, _, _)) => {
                    meter_count += 1;
                    if tick < first_meter_tick && exponent <= 5 && numerator > 0 && numerator <= 32
                    {
                        imported.time_signature = Some([numerator, 1_u8 << exponent]);
                        first_meter_tick = tick;
                    }
                }
                TrackEventKind::Midi { channel, message } => {
                    let channel = channel.as_int();
                    match message {
                        FileMessage::NoteOn { key, vel } if vel.as_int() > 0 => {
                            active
                                .entry((channel, key.as_int()))
                                .or_default()
                                .push_back(ActiveNote {
                                    tick,
                                    velocity: vel.as_int(),
                                });
                        }
                        FileMessage::NoteOff { key, .. } | FileMessage::NoteOn { key, vel: _ } => {
                            if let Some(start) = active
                                .get_mut(&(channel, key.as_int()))
                                .and_then(VecDeque::pop_front)
                            {
                                if pedal[channel as usize] {
                                    sustained
                                        .entry(channel)
                                        .or_default()
                                        .push((key.as_int(), start));
                                } else {
                                    finish_note(
                                        &mut notes,
                                        key.as_int(),
                                        start,
                                        tick,
                                        ticks_per_beat,
                                    );
                                }
                            }
                        }
                        FileMessage::Controller { controller, value }
                            if controller.as_int() == 64 =>
                        {
                            if separate_pedal {
                                controls.push((channel, MidiControlPoint {
                                    beat: tick as f64 / ticks_per_beat,
                                    control: MidiControl::Sustain(value.as_int()),
                                }));
                                continue;
                            }
                            let down = value.as_int() >= 64;
                            if pedal[channel as usize] && !down {
                                for (pitch, start) in sustained.remove(&channel).unwrap_or_default()
                                {
                                    finish_note(&mut notes, pitch, start, tick, ticks_per_beat);
                                }
                            }
                            pedal[channel as usize] = down;
                        }
                        FileMessage::Controller { controller, .. }
                            if matches!(controller.as_int(), 120 | 123) =>
                        {
                            for ((note_channel, pitch), starts) in &mut active {
                                if *note_channel == channel {
                                    for start in starts.drain(..) {
                                        finish_note(
                                            &mut notes,
                                            *pitch,
                                            start,
                                            tick,
                                            ticks_per_beat,
                                        );
                                    }
                                }
                            }
                            for (pitch, start) in sustained.remove(&channel).unwrap_or_default() {
                                finish_note(&mut notes, pitch, start, tick, ticks_per_beat);
                            }
                        }
                        FileMessage::Controller { controller, value } if controller.as_int() == 1 => {
                            controls.push((channel, MidiControlPoint {
                                beat: tick as f64 / ticks_per_beat,
                                control: MidiControl::Modulation(value.as_int()),
                            }));
                        }
                        FileMessage::PitchBend { bend } => {
                            controls.push((channel, MidiControlPoint {
                                beat: tick as f64 / ticks_per_beat,
                                control: MidiControl::PitchBend(bend.0.as_int()),
                            }));
                        }
                        FileMessage::Controller { .. }
                        | FileMessage::ProgramChange { .. }
                        | FileMessage::Aftertouch { .. }
                        | FileMessage::ChannelAftertouch { .. } => {
                            has_expression = true;
                        }
                    }
                }
                _ => {}
            }
        }
        for ((_, pitch), starts) in active {
            for start in starts {
                incomplete_count += 1;
                finish_note(
                    &mut notes,
                    pitch,
                    start,
                    tick.max(start.tick + 1),
                    ticks_per_beat,
                );
            }
        }
        for (_, starts) in sustained {
            for (pitch, start) in starts {
                finish_note(
                    &mut notes,
                    pitch,
                    start,
                    tick.max(start.tick + 1),
                    ticks_per_beat,
                );
            }
        }
        if incomplete_count > 0 {
            imported.warnings.push(format!(
                "{name}: {incomplete_count} unfinished note(s) were closed at the track end"
            ));
        }
        if notes.is_empty() {
            continue;
        }
        let controls = if note_channels.count_ones() == 1 {
            let channel = note_channels.trailing_zeros() as u8;
            controls.into_iter().filter_map(|(ch, point)| (ch == channel).then_some(point)).collect()
        } else {
            if !controls.is_empty() {
                imported.warnings.push(format!(
                    "{name}: pitch bend and modulation on multiple channels require separate MIDI tracks"
                ));
            }
            Vec::new()
        };
        notes.sort_by(|a, b| {
            a.start_beat
                .total_cmp(&b.start_beat)
                .then(a.pitch.cmp(&b.pitch))
        });
        let length_beats = notes
            .iter()
            .map(|n| n.start_beat + n.length_beats)
            .fold(tick as f64 / ticks_per_beat, f64::max)
            .max(1.0 / ticks_per_beat);
        imported.tracks.push(ImportedMidiTrack {
            name,
            notes,
            controls,
            length_beats,
        });
    }
    if let Some((&tick, &bpm)) = imported_tempos.first_key_value() {
        imported.bpm = Some(if tick == 0 { bpm } else { 120.0 });
    }
    imported.tempo_map = imported_tempos
        .into_iter()
        .map(|(tick, bpm)| TempoPoint::new(tick as f64 / ticks_per_beat, bpm, TempoCurve::Step))
        .collect();
    if imported.tempo_map.len() > 1 {
        imported.warnings.push("Source tempo changes are available in MIDI metadata; importing note clips retains the current session tempo".into());
    }
    if unsupported_tempo {
        imported
            .warnings
            .push("MIDI tempo outside the supported 20–400 BPM range was omitted".into());
    }
    if meter_count > 1 {
        imported.warnings.push(
            "Meter changes are not represented; the source note positions are preserved".into(),
        );
    }
    if has_expression {
        imported.warnings.push("Unsupported controller, program change or pressure events were omitted".into());
    }
    Ok(imported)
}

fn finish_note(
    notes: &mut Vec<Note>,
    pitch: u8,
    start: ActiveNote,
    end_tick: u64,
    ticks_per_beat: f64,
) {
    notes.push(Note {
        string_position: None,
        pitch,
        start_beat: start.tick as f64 / ticks_per_beat,
        length_beats: end_tick.saturating_sub(start.tick).max(1) as f64 / ticks_per_beat,
        velocity: start.velocity as f32 / 127.0,
    });
}

/// Exports the MIDI arrangement, including muted tracks, as type 1 SMF.
/// Active drum rack sources are archives; their editable lanes export once.
/// Audio, VST3 state, gain and pan belong to the project and are not MIDI notes.
pub fn export_file(project: &Project, path: impl AsRef<Path>) -> Result<(), String> {
    project.validate()?;
    let midi_tracks: Vec<_> = project
        .tracks
        .iter()
        .filter_map(|track| {
            if track.kind != TrackKind::Midi
                || !track
                    .clips
                    .iter()
                    .any(|clip| matches!(clip.content, ClipContent::Midi { .. }))
            {
                return None;
            }
            if crate::external_drum_rack::is_mt_track(track)
                && track
                    .external_drum_rack
                    .as_ref()
                    .is_some_and(|rack| rack.enabled)
            {
                return None;
            }
            let mut voice_key = None;
            if let Some(marker) = track.external_drum_pad
                && let Some(parent) = project.find_track(marker.source_track)
                && let Some(rack) = &parent.external_drum_rack
                && let Some(binding) = rack.bindings.iter().find(|binding| {
                    binding.track_id == track.id
                        && crate::external_drum_rack::owned_pad(project, parent.id, binding)
                            .is_some()
                })
            {
                if !rack.enabled || !crate::external_drum_rack::is_mt_track(parent) {
                    return None;
                }
                if rack.shared_instance {
                    voice_key = Some(binding.output_note);
                }
            }
            Some((track, voice_key))
        })
        .collect();
    if midi_tracks.is_empty() {
        return Err("Project contains no MIDI clips to export".into());
    }
    // Channel 10 is reserved for percussion. Avoid silently merging >15 instruments.
    let melodic_count = midi_tracks
        .iter()
        .filter(|(track, voice_key)| voice_key.is_none() && track.role.as_deref() != Some("drums"))
        .count();
    if melodic_count > 15 {
        return Err("A MIDI file has 15 melodic channels plus one drum channel; export fewer instrument tracks at once".into());
    }
    let denominator_exponent = project.time_signature[1].trailing_zeros() as u8;
    let mut conductor = vec![
        TrackEvent {
            delta: 0.into(),
            kind: TrackEventKind::Meta(MetaMessage::TrackName(project.name.as_bytes())),
        },
        TrackEvent {
            delta: 0.into(),
            kind: TrackEventKind::Meta(MetaMessage::TimeSignature(
                project.time_signature[0],
                denominator_exponent,
                24,
                8,
            )),
        },
    ];
    let last_tick = beats_to_ticks(project.duration_beats())?;
    let mut previous_tempo_tick = 0;
    for (tick, tempo) in tempo_events(project)? {
        conductor.push(TrackEvent {
            delta: checked_delta(tick - previous_tempo_tick)?,
            kind: TrackEventKind::Meta(MetaMessage::Tempo(u24::new(tempo))),
        });
        previous_tempo_tick = tick;
    }
    conductor.push(TrackEvent {
        delta: checked_delta(last_tick.saturating_sub(previous_tempo_tick))?,
        kind: TrackEventKind::Meta(MetaMessage::EndOfTrack),
    });
    let mut tracks = vec![conductor];
    let mut melodic_channel = 0_u8;
    for (track, voice_key) in midi_tracks {
        let channel = if voice_key.is_some() || track.role.as_deref() == Some("drums") {
            9
        } else {
            if melodic_channel == 9 {
                melodic_channel += 1;
            }
            let channel = melodic_channel;
            melodic_channel += 1;
            channel
        };
        let mut events = Vec::<(u64, u8, TrackEventKind<'_>)>::new();
        events.push((
            0,
            0,
            TrackEventKind::Meta(MetaMessage::TrackName(track.name.as_bytes())),
        ));
        for clip in &track.clips {
            for note in clip.effective_notes() {
                if note.velocity <= 0.0 {
                    continue;
                }
                let start = beats_to_ticks(clip.start_beat + note.start_beat)?;
                let end = beats_to_ticks(clip.start_beat + note.start_beat + note.length_beats)?
                    .max(start + 1);
                let key = u7::new(voice_key.unwrap_or(note.pitch));
                let velocity = u7::new((note.velocity * 127.0).round().clamp(1.0, 127.0) as u8);
                events.push((
                    start,
                    2,
                    TrackEventKind::Midi {
                        channel: u4::new(channel),
                        message: FileMessage::NoteOn { key, vel: velocity },
                    },
                ));
                // Off before on at the same tick prevents a retrigger from sticking.
                events.push((
                    end,
                    1,
                    TrackEventKind::Midi {
                        channel: u4::new(channel),
                        message: FileMessage::NoteOff { key, vel: 0.into() },
                    },
                ));
            }
        }
        for point in midi_expression::schedule(&track.clips) {
            let message = match point.control {
                MidiControl::PitchBend(value) => FileMessage::PitchBend { bend: midly::PitchBend(u14::new(value)) },
                MidiControl::Modulation(value) => FileMessage::Controller { controller: u7::new(1), value: u7::new(value) },
                MidiControl::Sustain(value) => FileMessage::Controller { controller: u7::new(64), value: u7::new(value) },
            };
            events.push((beats_to_ticks(point.beat)?, 1, TrackEventKind::Midi {
                channel: u4::new(channel),
                message,
            }));
        }
        let end = events.iter().map(|e| e.0).max().unwrap_or(0).max(last_tick);
        events.push((end, 3, TrackEventKind::Meta(MetaMessage::EndOfTrack)));
        events.sort_by_key(|event| (event.0, event.1));
        let mut previous_tick = 0;
        let mut output = Vec::with_capacity(events.len());
        for (tick, _, kind) in events {
            output.push(TrackEvent {
                delta: checked_delta(tick - previous_tick)?,
                kind,
            });
            previous_tick = tick;
        }
        tracks.push(output);
    }
    let smf = Smf {
        header: Header::new(Format::Parallel, Timing::Metrical(u15::new(TICKS_PER_BEAT))),
        tracks,
    };
    let mut bytes = Vec::new();
    smf.write_std(&mut bytes)
        .map_err(|e| format!("Cannot encode MIDI: {e}"))?;
    atomic_write(path.as_ref(), &bytes, false)
}

/// SMF encodes instantaneous tempo changes. Smooth curves are represented with
/// a tempo event every 1/64 beat, while jumps and exact endpoints stay explicit.
fn tempo_events(project: &Project) -> Result<Vec<(u64, u32)>, String> {
    let mut events = std::collections::BTreeMap::new();
    let mut insert = |beat: f64, bpm: f64| -> Result<(), String> {
        let tick = beats_to_ticks(beat)?;
        if events.len() >= 1_000_000 && !events.contains_key(&tick) {
            return Err("MIDI tempo map exceeds the one-million-event export limit".into());
        }
        events.insert(tick, (60_000_000.0 / bpm).round() as u32);
        Ok(())
    };
    insert(0.0, project.tempo_at(0.0))?;
    for (index, point) in project.tempo_map.iter().enumerate() {
        insert(point.beat, point.bpm)?;
        if point.curve != TempoCurve::Linear {
            continue;
        }
        let Some(next) = project.tempo_map.get(index + 1) else {
            continue;
        };
        let steps = ((next.beat - point.beat) * 64.0).ceil();
        if steps > 1_000_000.0 {
            return Err("MIDI tempo ramp exceeds the one-million-event export limit".into());
        }
        for step in 1..steps as u64 {
            let beat = point.beat + step as f64 / 64.0;
            if beat >= next.beat {
                break;
            }
            let fraction = (beat - point.beat) / (next.beat - point.beat);
            insert(beat, point.bpm + fraction * (next.bpm - point.bpm))?;
        }
    }
    Ok(events.into_iter().collect())
}

fn beats_to_ticks(beats: f64) -> Result<u64, String> {
    let ticks = (beats * TICKS_PER_BEAT as f64).round();
    if !ticks.is_finite() || ticks < 0.0 || ticks > u64::MAX as f64 - 1.0 {
        return Err("MIDI song position is outside the supported range".into());
    }
    Ok(ticks as u64)
}
fn checked_delta(delta: u64) -> Result<u28, String> {
    if delta > 0x0fff_ffff {
        return Err("MIDI event gap exceeds the standard file limit".into());
    }
    Ok(u28::new(delta as u32))
}

#[derive(Clone, Debug)]
pub struct MidiPort {
    pub index: usize,
    pub name: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MidiMessage {
    NoteOn {
        channel: u8,
        pitch: u8,
        velocity: f32,
    },
    NoteOff {
        channel: u8,
        pitch: u8,
    },
    ControlChange {
        channel: u8,
        controller: u8,
        value: u8,
    },
    PitchBend {
        channel: u8,
        value: i16,
    },
    ProgramChange {
        channel: u8,
        program: u8,
    },
}

#[derive(Clone, Copy, Debug)]
pub struct MidiEvent {
    pub timestamp_micros: u64,
    /// Wall-clock receipt lets the recorder retain timing within a UI-frame batch.
    pub received_at: std::time::Instant,
    pub message: MidiMessage,
}

pub fn decode_message(bytes: &[u8]) -> Option<MidiMessage> {
    let status = *bytes.first()?;
    let channel = status & 0x0f;
    let data1 = *bytes.get(1)?;
    if data1 > 127 {
        return None;
    }
    if status & 0xf0 == 0xc0 {
        return Some(MidiMessage::ProgramChange {
            channel,
            program: data1,
        });
    }
    let data2 = *bytes.get(2)?;
    if data2 > 127 {
        return None;
    }
    match status & 0xf0 {
        0x80 => Some(MidiMessage::NoteOff {
            channel,
            pitch: data1,
        }),
        0x90 if data2 == 0 => Some(MidiMessage::NoteOff {
            channel,
            pitch: data1,
        }),
        0x90 => Some(MidiMessage::NoteOn {
            channel,
            pitch: data1,
            velocity: data2 as f32 / 127.0,
        }),
        0xb0 => Some(MidiMessage::ControlChange {
            channel,
            controller: data1,
            value: data2,
        }),
        0xe0 => Some(MidiMessage::PitchBend {
            channel,
            value: ((data2 as i16) << 7 | data1 as i16) - 8192,
        }),
        _ => None,
    }
}

pub fn input_ports() -> Result<Vec<MidiPort>, String> {
    let input = midir::MidiInput::new("Noctave input discovery")
        .map_err(|e| format!("MIDI input unavailable: {e}"))?;
    input
        .ports()
        .iter()
        .enumerate()
        .map(|(index, port)| {
            input
                .port_name(port)
                .map(|name| MidiPort { index, name })
                .map_err(|e| format!("Cannot read MIDI input name: {e}"))
        })
        .collect()
}
pub fn output_ports() -> Result<Vec<MidiPort>, String> {
    let output = midir::MidiOutput::new("Noctave output discovery")
        .map_err(|e| format!("MIDI output unavailable: {e}"))?;
    output
        .ports()
        .iter()
        .enumerate()
        .map(|(index, port)| {
            output
                .port_name(port)
                .map(|name| MidiPort { index, name })
                .map_err(|e| format!("Cannot read MIDI output name: {e}"))
        })
        .collect()
}

/// Owns the connection so dropping a session disconnects the input. The device
/// callback uses a bounded queue and never waits for the UI/audio control thread.
pub struct MidiInputSession {
    _connection: midir::MidiInputConnection<()>,
    receiver: Receiver<MidiEvent>,
    dropped: Arc<AtomicU64>,
    pub name: String,
}
impl MidiInputSession {
    pub fn connect(index: usize) -> Result<Self, String> {
        let mut input = midir::MidiInput::new("Noctave MIDI input")
            .map_err(|e| format!("MIDI input unavailable: {e}"))?;
        input.ignore(midir::Ignore::None);
        let ports = input.ports();
        let port = ports
            .get(index)
            .ok_or("MIDI device disconnected; refresh device list")?;
        let name = input.port_name(port).map_err(|e| e.to_string())?;
        let (sender, receiver) = sync_channel(4096);
        let dropped = Arc::new(AtomicU64::new(0));
        let callback_dropped = Arc::clone(&dropped);
        let connection = input
            .connect(
                port,
                "Noctave capture",
                move |timestamp_micros, bytes, _| {
                    if let Some(message) = decode_message(bytes)
                        && sender
                            .try_send(MidiEvent {
                                timestamp_micros,
                                received_at: std::time::Instant::now(),
                                message,
                            })
                            .is_err()
                    {
                        callback_dropped.fetch_add(1, Ordering::Relaxed);
                    }
                },
                (),
            )
            .map_err(|e| format!("Cannot connect MIDI input: {e}"))?;
        Ok(Self {
            _connection: connection,
            receiver,
            dropped,
            name,
        })
    }
    pub fn drain(&self) -> Vec<MidiEvent> {
        self.receiver.try_iter().collect()
    }
    pub fn dropped_events(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }
}

pub struct MidiOutputSession {
    connection: midir::MidiOutputConnection,
    pub name: String,
}
impl MidiOutputSession {
    pub fn connect(index: usize) -> Result<Self, String> {
        let output = midir::MidiOutput::new("Noctave MIDI output").map_err(|e| e.to_string())?;
        let ports = output.ports();
        let port = ports
            .get(index)
            .ok_or("MIDI output disconnected; refresh device list")?;
        let name = output.port_name(port).map_err(|e| e.to_string())?;
        let connection = output
            .connect(port, "Noctave playback")
            .map_err(|e| format!("Cannot connect MIDI output: {e}"))?;
        Ok(Self { connection, name })
    }
    pub fn send(&mut self, message: MidiMessage) -> Result<(), String> {
        let (bytes, len) = match message {
            MidiMessage::NoteOn {
                channel,
                pitch,
                velocity,
            } => {
                if !velocity.is_finite()
                    || !(0.0..=1.0).contains(&velocity)
                    || channel > 15
                    || pitch > 127
                {
                    return Err("Invalid MIDI note".into());
                }
                ([0x90 | channel, pitch, (velocity * 127.0).round() as u8], 3)
            }
            MidiMessage::NoteOff { channel, pitch } => {
                if channel > 15 || pitch > 127 {
                    return Err("Invalid MIDI note off".into());
                }
                ([0x80 | channel, pitch, 0], 3)
            }
            MidiMessage::ControlChange {
                channel,
                controller,
                value,
            } => {
                if channel > 15 || controller > 127 || value > 127 {
                    return Err("Invalid MIDI controller".into());
                }
                ([0xb0 | channel, controller, value], 3)
            }
            MidiMessage::PitchBend { channel, value } => {
                if channel > 15 || !(-8192..=8191).contains(&value) {
                    return Err("Invalid pitch bend".into());
                }
                let value = (value + 8192) as u16;
                ([0xe0 | channel, (value & 127) as u8, (value >> 7) as u8], 3)
            }
            MidiMessage::ProgramChange { channel, program } => {
                if channel > 15 || program > 127 {
                    return Err("Invalid MIDI program".into());
                }
                ([0xc0 | channel, program, 0], 2)
            }
        };
        self.connection
            .send(&bytes[..len])
            .map_err(|e| format!("MIDI output failed: {e}"))
    }
    pub fn all_notes_off(&mut self) -> Result<(), String> {
        for channel in 0..16 {
            self.send(MidiMessage::ControlChange {
                channel,
                controller: 123,
                value: 0,
            })?;
        }
        Ok(())
    }
}
impl Drop for MidiOutputSession {
    fn drop(&mut self) {
        let _ = self.all_notes_off();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Clip;

    #[test]
    fn shared_drum_midi_exports_each_edited_voice_once_and_retains_muted_lanes() {
        use crate::external_drum_rack as drums;
        use crate::model::PluginRef;
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("shared.mid");
        let mut project = Project::new();
        let source = project.add_track(TrackKind::Midi);
        let track = project.find_track_mut(source).unwrap();
        track.name = "Drum group".into();
        track.plugin = Some(PluginRef {
            path: "not-loaded-MT.vst3".into(),
            class_id: drums::MT_CLASS_ID.into(),
            name: "MT-PowerDrumKit".into(),
            state: vec![1, 2],
            parameters: Default::default(),
        });
        track.clips.push(Clip::midi(
            "Source archive",
            0.0,
            64.0,
            [36, 38]
                .into_iter()
                .enumerate()
                .map(|(index, pitch)| Note {
                    pitch,
                    start_beat: index as f64,
                    length_beats: 0.25,
                    velocity: 0.8,
                    string_position: None,
                })
                .collect(),
        ));
        drums::create(&mut project, source).unwrap();
        let bindings = project
            .find_track(source)
            .unwrap()
            .external_drum_rack
            .as_ref()
            .unwrap()
            .bindings
            .clone();
        let kick = bindings
            .iter()
            .find(|binding| binding.input_note == 36)
            .unwrap()
            .track_id;
        let snare = bindings
            .iter()
            .find(|binding| binding.input_note == 38)
            .unwrap()
            .track_id;
        let track = project.find_track_mut(kick).unwrap();
        track.muted = true;
        track.role = None;
        let clip = &mut track.clips[0];
        clip.start_beat = 2.0;
        clip.length_beats = 1.5;
        clip.source_offset_beats = 0.25;
        clip.content = ClipContent::Midi {
            notes: vec![Note {
                pitch: 90,
                start_beat: 0.5,
                length_beats: 1.0,
                velocity: 0.35,
                string_position: None,
            }],
        };
        let track = project.find_track_mut(snare).unwrap();
        track.solo = true;
        track.clips[0].length_beats = 4.0;
        track.clips[0].content = ClipContent::Midi {
            notes: vec![Note {
                pitch: 76,
                start_beat: 1.0,
                length_beats: 0.5,
                velocity: 0.5,
                string_position: None,
            }],
        };
        let root = project.find_track_mut(source).unwrap();
        root.muted = true;
        root.external_drum_rack
            .as_mut()
            .unwrap()
            .bindings
            .iter_mut()
            .find(|binding| binding.input_note == 38)
            .unwrap()
            .output_note = 40;
        let plain = project.add_track(TrackKind::Midi);
        let track = project.find_track_mut(plain).unwrap();
        track.name = "Muted piano".into();
        track.muted = true;
        track.clips.push(Clip::midi(
            "Piano",
            0.0,
            2.0,
            vec![Note {
                pitch: 60,
                start_beat: 0.0,
                length_beats: 0.5,
                velocity: 0.25,
                string_position: None,
            }],
        ));
        let retained = serde_json::to_vec(&project).unwrap();
        export_file(&project, &path).unwrap();
        assert_eq!(serde_json::to_vec(&project).unwrap(), retained);
        let bytes = fs::read(&path).unwrap();
        let smf = Smf::parse(&bytes).unwrap();
        assert_eq!(
            smf.tracks.len(),
            4,
            "One conductor, two drum lanes and one ordinary MIDI track"
        );
        let hits: Vec<_> = smf
            .tracks
            .iter()
            .flatten()
            .filter_map(|event| match event.kind {
                TrackEventKind::Midi {
                    channel,
                    message: FileMessage::NoteOn { key, vel },
                } if vel.as_int() > 0 => Some((channel.as_int(), key.as_int())),
                _ => None,
            })
            .collect();
        assert_eq!(hits, [(9, 36), (9, 40), (0, 60)]);
        let imported = import_file(&path).unwrap();
        assert_eq!(imported.tracks.len(), 3);
        assert_eq!(imported.tracks[0].name, "Drum group · Kick");
        assert_eq!(imported.tracks[1].name, "Drum group · Snare");
        assert_eq!(imported.tracks[2].name, "Muted piano");
        let kick = &imported.tracks[0].notes[0];
        assert_eq!(kick.pitch, 36);
        assert_eq!(kick.start_beat, 2.25);
        assert_eq!(kick.length_beats, 1.0);
        assert!((kick.velocity - 0.35).abs() <= 1.0 / 127.0);
        assert_eq!(imported.tracks[1].notes[0].pitch, 40);
        assert_eq!(imported.tracks[1].notes[0].start_beat, 1.0);
        assert_eq!(imported.tracks[1].notes[0].length_beats, 0.5);
        assert!(
            imported
                .tracks
                .iter()
                .all(|track| track.length_beats == 4.0)
        );

        // The legacy per-pad contract keeps authored MIDI pitches but still
        // omits the retained source archive instead of duplicating its notes.
        let mut legacy = project.clone();
        let reference = legacy.find_track(source).unwrap().plugin.clone();
        legacy
            .find_track_mut(source)
            .unwrap()
            .external_drum_rack
            .as_mut()
            .unwrap()
            .shared_instance = false;
        for binding in &bindings {
            legacy.find_track_mut(binding.track_id).unwrap().plugin = reference.clone();
        }
        export_file(&legacy, &path).unwrap();
        let imported = import_file(&path).unwrap();
        let pitches: Vec<_> = imported
            .tracks
            .iter()
            .flat_map(|track| &track.notes)
            .map(|note| note.pitch)
            .collect();
        assert_eq!(pitches, [90, 76, 60]);

        // Disabling the shared rack restores only the original source MIDI;
        // its now inactive owned copies must not appear as duplicate lanes.
        project
            .find_track_mut(source)
            .unwrap()
            .external_drum_rack
            .as_mut()
            .unwrap()
            .enabled = false;
        export_file(&project, &path).unwrap();
        let imported = import_file(&path).unwrap();
        assert_eq!(imported.tracks.len(), 2);
        assert_eq!(imported.tracks[0].name, "Drum group");
        let pitches: Vec<_> = imported
            .tracks
            .iter()
            .flat_map(|track| &track.notes)
            .map(|note| note.pitch)
            .collect();
        assert_eq!(pitches, [36, 38, 60]);

        // Retained enabled metadata also becomes inactive if the parent's MT
        // instrument is removed or replaced. Export its archive once, matching
        // playback, rather than including the hidden owned voice copies too.
        let mut replacement = reference.unwrap();
        replacement.class_id = "00000000000000000000000000000000".into();
        project
            .find_track_mut(source)
            .unwrap()
            .external_drum_rack
            .as_mut()
            .unwrap()
            .enabled = true;
        for plugin in [None, Some(replacement)] {
            project.find_track_mut(source).unwrap().plugin = plugin;
            export_file(&project, &path).unwrap();
            let imported = import_file(&path).unwrap();
            assert_eq!(imported.tracks.len(), 2);
            assert_eq!(imported.tracks[0].name, "Drum group");
            let pitches: Vec<_> = imported
                .tracks
                .iter()
                .flat_map(|track| &track.notes)
                .map(|note| note.pitch)
                .collect();
            assert_eq!(pitches, [36, 38, 60]);
        }
    }
    #[test]
    fn midi_round_trip_preserves_offsets_lengths_and_velocity() {
        let mut project = Project::new();
        project.bpm = 96.0;
        project.time_signature = [7, 8];
        let id = project.add_track(TrackKind::Midi);
        let mut clip = Clip::midi(
            "Piano",
            4.0,
            2.0,
            vec![Note {
                string_position: None,
                pitch: 64,
                start_beat: 1.0,
                length_beats: 4.0,
                velocity: 0.75,
            }],
        );
        clip.source_offset_beats = 2.0;
        project.find_track_mut(id).unwrap().clips.push(clip);
        let path = std::env::temp_dir().join(format!("noctave-midi-{}.mid", uuid::Uuid::new_v4()));
        export_file(&project, &path).unwrap();
        let imported = import_file(&path).unwrap();
        assert_eq!(imported.bpm, Some(96.0));
        assert_eq!(imported.time_signature, Some([7, 8]));
        assert_eq!(imported.tracks.len(), 1);
        let note = &imported.tracks[0].notes[0];
        assert_eq!(note.pitch, 64);
        assert_eq!(note.start_beat, 4.0);
        assert_eq!(note.length_beats, 2.0);
        assert!((note.velocity - 0.75).abs() < 1.0 / 127.0);
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn midi_exports_tempo_jumps_and_smooth_ramps_as_conductor_events() {
        let mut project = Project::new();
        project
            .set_tempo_map(vec![
                TempoPoint::new(0.0, 80.0, TempoCurve::Linear),
                TempoPoint::new(16.0, 120.0, TempoCurve::Step),
                TempoPoint::new(20.0, 100.0, TempoCurve::Step),
            ])
            .unwrap();
        let track = project.add_track(TrackKind::Midi);
        project
            .find_track_mut(track)
            .unwrap()
            .clips
            .push(Clip::midi(
                "Bass",
                0.0,
                24.0,
                vec![Note {
                    string_position: None,
                    pitch: 40,
                    start_beat: 0.0,
                    length_beats: 24.0,
                    velocity: 0.7,
                }],
            ));
        let path = std::env::temp_dir().join(format!("noctave-tempo-{}.mid", uuid::Uuid::new_v4()));
        export_file(&project, &path).unwrap();
        let bytes = fs::read(&path).unwrap();
        let smf = Smf::parse(&bytes).unwrap();
        let mut tick = 0_u64;
        let mut tempos = Vec::new();
        for event in &smf.tracks[0] {
            tick += event.delta.as_int() as u64;
            if let TrackEventKind::Meta(MetaMessage::Tempo(tempo)) = event.kind {
                tempos.push((tick, 60_000_000.0 / tempo.as_int() as f64));
            }
        }
        assert_eq!(tempos[0], (0, 80.0));
        assert!(tempos.len() > 1000);
        assert!(
            tempos
                .iter()
                .any(|(tick, bpm)| *tick == 16 * TICKS_PER_BEAT as u64 && *bpm == 120.0)
        );
        assert!(
            tempos
                .iter()
                .any(|(tick, bpm)| *tick == 20 * TICKS_PER_BEAT as u64 && *bpm == 100.0)
        );
        let imported = import_file(&path).unwrap();
        assert_eq!(imported.bpm, Some(80.0));
        let imported_timing = crate::tempo::TempoTimeline::new(80.0, &imported.tempo_map).unwrap();
        assert!(
            (imported_timing.seconds_at_beat(24.0) - project.seconds_at_beat(24.0)).abs() < 0.01
        );
        assert!(
            imported
                .tempo_map
                .iter()
                .all(|point| point.curve == TempoCurve::Step)
        );
        fs::remove_file(path).unwrap();
    }
    #[test]
    fn midi_file_round_trip_retains_bend_and_modulation_on_one_held_note() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("expression.mid");
        let mut project = Project::new();
        let id = project.add_track(TrackKind::Midi);
        let mut clip = crate::model::Clip::midi("Held A", 1.0, 2.0, vec![Note {
            pitch: 69, velocity: 42.0 / 127.0, start_beat: 0.0, length_beats: 1.0, string_position: None,
        }]);
        clip.midi_controls = vec![
            MidiControlPoint { beat: 0.5, control: MidiControl::PitchBend(14310) },
            MidiControlPoint { beat: 0.75, control: MidiControl::Modulation(98) },
            MidiControlPoint { beat: 0.875, control: MidiControl::Sustain(127) },
            MidiControlPoint { beat: 1.75, control: MidiControl::Sustain(0) },
        ];
        project.find_track_mut(id).unwrap().clips.push(clip);
        export_file(&project, &path).unwrap();
        let read = import_file(path).unwrap();
        let track = &read.tracks[0];
        assert_eq!(track.notes.len(), 1);
        assert_eq!(track.notes[0].velocity, 42.0 / 127.0);
        assert_eq!(track.notes[0].length_beats, 1.0);
        assert_eq!(track.controls[..4], [
            MidiControlPoint { beat: 1.5, control: MidiControl::PitchBend(14310) },
            MidiControlPoint { beat: 1.75, control: MidiControl::Modulation(98) },
            MidiControlPoint { beat: 1.875, control: MidiControl::Sustain(127) },
            MidiControlPoint { beat: 2.75, control: MidiControl::Sustain(0) },
        ]);
    }

    #[test]
    fn midi_zero_velocity_is_note_off_and_bend_is_signed() {
        assert_eq!(
            decode_message(&[0x92, 60, 0]),
            Some(MidiMessage::NoteOff {
                channel: 2,
                pitch: 60
            })
        );
        assert_eq!(
            decode_message(&[0xe0, 0, 64]),
            Some(MidiMessage::PitchBend {
                channel: 0,
                value: 0
            })
        );
        assert_eq!(
            decode_message(&[0xe0, 0, 0]),
            Some(MidiMessage::PitchBend {
                channel: 0,
                value: -8192
            })
        );
        assert_eq!(decode_message(&[0x90, 255, 64]), None);
        assert_eq!(decode_message(&[0x90, 60]), None);
    }
    #[test]
    fn malformed_midi_returns_error() {
        let path =
            std::env::temp_dir().join(format!("noctave-bad-midi-{}.mid", uuid::Uuid::new_v4()));
        fs::write(&path, b"not midi").unwrap();
        assert!(import_file(&path).is_err());
        fs::remove_file(path).unwrap();
    }
}
