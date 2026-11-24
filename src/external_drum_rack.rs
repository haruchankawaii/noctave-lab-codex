//! Editable per-note MIDI lanes sharing one MT Power Drum Kit VST3 instance.
//! Source MIDI and opaque instrument state are retained; playback routing
//! belongs to the runtime. Transactions here never modify vendor note mapping.
use crate::effects::{AudioEffect, EffectKind, EffectSettings, EqFilter};
use crate::model::{Clip, ClipContent, Project, Track, TrackKind};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use uuid::Uuid;

pub const MT_CLASS_ID: &str = "E79A02246D7767B26A4FFB0690BFCFC8";
pub const MAIN_PADS: [(u8, &str); 17] = [
    (36, "Kick"),
    (38, "Snare"),
    (37, "Side stick"),
    (42, "Closed hi-hat"),
    (44, "Half-open hi-hat"),
    (46, "Open hi-hat"),
    (65, "Pedal click"),
    (48, "High tom"),
    (45, "Mid tom"),
    (41, "Low tom"),
    (51, "Ride"),
    (53, "Ride bell"),
    (49, "Left crash"),
    (57, "Right crash"),
    (58, "Choked crash"),
    (52, "China"),
    (55, "Splash"),
];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DrumPadBinding {
    pub input_note: u8,
    pub output_note: u8,
    pub name: String,
    pub track_id: Uuid,
    /// Dedicated zero-based VST3 output bus. Bus zero remains the dry kit bus.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_output: Option<u8>,
    /// Zero-based MT mixer strip, selected explicitly for custom articulations.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mixer_channel: Option<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DrumAudioRoute {
    pub lane: Uuid,
    pub bus: usize,
    pub mixer_channel: u8,
}

pub const MT_MIXER_CHANNELS: [&str; 13] = [
    "Kick",
    "Snare",
    "Side stick",
    "Closed hi-hat",
    "Open hi-hat",
    "High tom",
    "Mid tom",
    "Low tom",
    "Ride",
    "Ride bell",
    "Left crash",
    "Right crash",
    "China",
];

pub fn factory_mixer_channel(note: u8) -> Option<u8> {
    Some(match note {
        36 => 0,
        38 => 1,
        37 => 2,
        42 => 3,
        46 => 4,
        48 => 5,
        45 => 6,
        41 => 7,
        51 => 8,
        53 => 9,
        49 => 10,
        57 => 11,
        52 => 12,
        _ => return None,
    })
}

/// Verified normalized MT mixer output parameter value (parameters 40..52).
pub fn mt_output_normalized(bus: usize) -> f64 {
    (bus as f64 + 0.5) / 128.0
}

pub fn audio_routes(project: &Project, source: Uuid) -> Vec<DrumAudioRoute> {
    let Some(parent) = project
        .find_track(source)
        .filter(|track| is_mt_track(track))
    else {
        return Vec::new();
    };
    let Some(rack) = parent
        .external_drum_rack
        .as_ref()
        .filter(|rack| rack.enabled && rack.shared_instance)
    else {
        return Vec::new();
    };
    rack.bindings
        .iter()
        .filter_map(|binding| {
            owned_pad(project, source, binding)?;
            let bus = binding.audio_output?;
            let mixer_channel = binding
                .mixer_channel
                .or_else(|| factory_mixer_channel(binding.output_note))?;
            (bus > 0 && bus < 8 && mixer_channel < 13).then_some(DrumAudioRoute {
                lane: binding.track_id,
                bus: bus as usize,
                mixer_channel,
            })
        })
        .collect()
}

/// Every MT mixer strip has one audio owner, even when several MIDI voices
/// address that strip. Resolve those voices to the owner's one effect chain.
pub fn audio_owner(project: &Project, lane: Uuid) -> Option<DrumAudioRoute> {
    let (source, binding) = shared_lane_source(project, lane)?;
    let channel = binding
        .mixer_channel
        .or_else(|| factory_mixer_channel(binding.output_note))?;
    audio_routes(project, source)
        .into_iter()
        .find(|route| route.mixer_channel == channel)
}

pub fn ensure_audio_route(project: &mut Project, lane: Uuid) -> Result<Uuid, String> {
    project.validate()?;
    let (source, binding) =
        shared_lane_source(project, lane).ok_or("Select an active shared drum MIDI lane")?;
    if !project
        .find_track(source)
        .unwrap()
        .external_drum_rack
        .as_ref()
        .unwrap()
        .enabled
    {
        return Err("Enable the drum kit before routing lane audio".into());
    }
    let channel = binding.mixer_channel.or_else(|| factory_mixer_channel(binding.output_note))
        .ok_or("Choose this voice's MT mixer channel before adding effects; custom articulations cannot be inferred")?;
    let routes = audio_routes(project, source);
    if let Some(route) = routes.iter().find(|route| route.mixer_channel == channel) {
        return Ok(route.lane);
    }
    if project
        .find_track(source)
        .unwrap()
        .external_drum_rack
        .as_ref()
        .unwrap()
        .bindings
        .iter()
        .any(|binding| {
            binding.audio_output.is_some()
                && binding
                    .mixer_channel
                    .or_else(|| factory_mixer_channel(binding.output_note))
                    == Some(channel)
        })
    {
        return Err("This MT mixer channel belongs to a missing or replaced lane; restore that lane or release its saved routing first".into());
    }
    let reserved: Vec<_> = project
        .find_track(source)
        .unwrap()
        .external_drum_rack
        .as_ref()
        .unwrap()
        .bindings
        .iter()
        .filter_map(|binding| binding.audio_output)
        .collect();
    let bus = (1..8).find(|bus| !reserved.contains(&(*bus as u8)))
        .ok_or("All seven MT auxiliary outputs are in use. Voices on the same MT mixer channel share its existing effects")?;
    let parent = project.find_track_mut(source).unwrap();
    let binding = parent
        .external_drum_rack
        .as_mut()
        .unwrap()
        .bindings
        .iter_mut()
        .find(|binding| binding.track_id == lane)
        .unwrap();
    binding.audio_output = Some(bus as u8);
    binding.mixer_channel = Some(channel);
    parent.render_cache = None;
    project.version = project
        .version
        .max(crate::model::DRUM_AUDIO_PROJECT_VERSION);
    Ok(lane)
}

/// Release the canonical channel's dedicated output without discarding its
/// saved effects or faders. Return the actual MT strip to the main output.
pub fn disable_audio_route(project: &mut Project, lane: Uuid) -> Result<bool, String> {
    project.validate()?;
    let Some(route) = audio_owner(project, lane) else {
        return Ok(false);
    };
    let (source, _) =
        shared_lane_source(project, route.lane).ok_or("Drum audio owner no longer exists")?;
    let parent = project.find_track_mut(source).unwrap();
    parent
        .external_drum_rack
        .as_mut()
        .unwrap()
        .bindings
        .iter_mut()
        .find(|binding| binding.track_id == route.lane)
        .unwrap()
        .audio_output = None;
    parent
        .plugin
        .as_mut()
        .unwrap()
        .parameters
        .insert(40 + u32::from(route.mixer_channel), mt_output_normalized(0));
    parent.render_cache = None;
    Ok(true)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExternalDrumRack {
    pub enabled: bool,
    /// False identifies the 0.18 architecture with an instrument per pad. Old
    /// documents are upgraded on load; only the source owns an active plugin.
    #[serde(default)]
    pub shared_instance: bool,
    pub bindings: Vec<DrumPadBinding>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExternalDrumPad {
    pub source_track: Uuid,
    pub input_note: u8,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum PadPreset {
    #[default]
    Dry,
    Metal,
    Shoegaze,
}
impl PadPreset {
    pub const ALL: [Self; 3] = [Self::Dry, Self::Metal, Self::Shoegaze];
    pub fn label(self) -> &'static str {
        match self {
            Self::Dry => "Dry",
            Self::Metal => "Metal",
            Self::Shoegaze => "Shoegaze",
        }
    }
}

pub fn is_mt_track(track: &Track) -> bool {
    track.kind == TrackKind::Midi
        && track.native_instrument.is_none()
        && track
            .plugin
            .as_ref()
            .is_some_and(|plugin| plugin.class_id.eq_ignore_ascii_case(MT_CLASS_ID))
}

pub fn pad_name(note: u8) -> String {
    MAIN_PADS
        .iter()
        .find(|(pitch, _)| *pitch == note)
        .map_or_else(|| format!("MIDI {note}"), |(_, name)| (*name).into())
}

fn role_note(note: u8) -> u8 {
    match note {
        33 | 35 => 36,
        39 | 40 => 38,
        62 | 63 => 42,
        61 => 44,
        60 => 46,
        50 => 48,
        47 => 45,
        43 => 41,
        _ => note,
    }
}

/// Retained rack metadata still identifies owned copies if the source's
/// instrument is removed/replaced, so inactive copies remain suppressed.
/// Source mutation/routing checks separately require the actual MT instrument.
/// Stale/deleted bindings never adopt an unrelated child replacement.
pub fn owned_pad<'a>(
    project: &'a Project,
    source: Uuid,
    binding: &DrumPadBinding,
) -> Option<&'a Track> {
    let track = project.find_track(binding.track_id)?;
    let parent = project.find_track(source)?;
    let shared = parent.external_drum_rack.as_ref()?.shared_instance;
    let correct_source = if shared {
        track.kind == TrackKind::Midi && track.plugin.is_none() && track.native_instrument.is_none()
    } else {
        is_mt_track(track)
    };
    (correct_source
        && track.external_drum_rack.is_none()
        && track.midi_input_note == Some(binding.input_note)
        && track.external_drum_pad
            == Some(ExternalDrumPad {
                source_track: source,
                input_note: binding.input_note,
            }))
    .then_some(track)
}

/// Resolve a lightweight child lane to its one shared instrument, using the
/// same strict ownership checks as playback and rack editing.
pub fn shared_lane_source(project: &Project, lane: Uuid) -> Option<(Uuid, &DrumPadBinding)> {
    let child = project.find_track(lane)?;
    let marker = child.external_drum_pad?;
    let parent = project.find_track(marker.source_track)?;
    let rack = parent.external_drum_rack.as_ref()?;
    if !is_mt_track(parent) || !rack.shared_instance {
        return None;
    }
    let binding = rack
        .bindings
        .iter()
        .find(|binding| binding.track_id == lane)?;
    owned_pad(project, parent.id, binding)?;
    Some((parent.id, binding))
}

pub(crate) fn validate_track(track: &Track) -> Result<(), String> {
    if let Some(note) = track.midi_input_note
        && (track.kind != TrackKind::Midi || note > 127)
    {
        return Err("MIDI input note filters need a MIDI track and pitch 0–127".into());
    }
    if let Some(pad) = track.external_drum_pad
        && (track.kind != TrackKind::Midi
            || pad.input_note > 127
            || pad.source_track == track.id
            || track.external_drum_rack.is_some())
    {
        return Err("Invalid external drum pad ownership".into());
    }
    if track.external_drum_legacy_plugin.is_some()
        && (track.kind != TrackKind::Midi || track.external_drum_pad.is_none())
    {
        return Err("Archived drum instruments need a MIDI pad ownership marker".into());
    }
    if let Some(rack) = &track.external_drum_rack {
        if track.kind != TrackKind::Midi
            || track.external_drum_pad.is_some()
            || track.midi_input_note.is_some()
            || rack.bindings.len() > 128
        {
            return Err(
                "An external drum rack needs an unfiltered source MIDI track and at most 128 pads"
                    .into(),
            );
        }
        let mut notes = HashSet::new();
        let mut tracks = HashSet::new();
        let mut buses = HashSet::new();
        let mut channels = HashSet::new();
        for binding in &rack.bindings {
            if binding.input_note > 127
                || binding.output_note > 127
                || binding.name.trim().is_empty()
                || binding.name.len() > 256
                || binding.track_id == track.id
                || !notes.insert(binding.input_note)
                || !tracks.insert(binding.track_id)
            {
                return Err(
                    "External drum rack bindings need distinct notes/tracks and MIDI pitches 0–127"
                        .into(),
                );
            }
            if binding.mixer_channel.is_some_and(|channel| channel >= 13)
                || binding.audio_output.is_some_and(|bus| bus == 0 || bus >= 8)
            {
                return Err(
                    "Drum audio routing requires MT mixer channels 1–13 and dedicated outputs 2–8"
                        .into(),
                );
            }
            if let Some(bus) = binding.audio_output {
                let channel = binding
                    .mixer_channel
                    .or_else(|| factory_mixer_channel(binding.output_note))
                    .ok_or("A routed drum voice needs an explicit MT mixer channel")?;
                if !rack.shared_instance || !buses.insert(bus) || !channels.insert(channel) {
                    return Err("Each shared drum audio output and MT mixer channel needs one effect-chain owner".into());
                }
            }
        }
    }
    Ok(())
}

fn source_track(project: &Project, source: Uuid) -> Result<&Track, String> {
    let track = project
        .find_track(source)
        .ok_or("Drum rack source track no longer exists")?;
    if !is_mt_track(track) {
        return Err("Select a MIDI track using MT Power Drum Kit".into());
    }
    if track.external_drum_pad.is_some() || track.midi_input_note.is_some() {
        return Err("A drum pad cannot contain another external drum rack".into());
    }
    Ok(track)
}

fn used_notes(track: &Track) -> Vec<u8> {
    let mut notes: Vec<_> = track
        .clips
        .iter()
        .flat_map(Clip::effective_notes)
        .filter(|note| note.velocity > 0.0)
        .map(|note| note.pitch)
        .collect();
    notes.sort_unstable();
    notes.dedup();
    notes
}

fn pad_clips(source: &Track, input_note: u8, output_note: u8) -> Vec<Clip> {
    source
        .clips
        .iter()
        .filter_map(|original| {
            let ClipContent::Midi { notes } = &original.content else {
                return None;
            };
            if !original
                .effective_notes()
                .iter()
                .any(|note| note.pitch == input_note && note.velocity > 0.0)
            {
                return None;
            }
            let filtered = notes
                .iter()
                .filter(|note| note.pitch == input_note)
                .map(|note| {
                    let mut copied = note.clone();
                    copied.pitch = output_note;
                    copied
                })
                .collect();
            let mut clip = original.clone();
            clip.id = Uuid::new_v4();
            clip.name = format!("{} · {}", original.name, pad_name(input_note));
            clip.source_clip = Some(original.id);
            clip.content = ClipContent::Midi { notes: filtered };
            Some(clip)
        })
        .collect()
}

fn add_pad_inner(project: &mut Project, source: Uuid, note: u8) -> Result<Uuid, String> {
    if note > 127 {
        return Err("Drum pad pitch must be between 0 and 127".into());
    }
    let parent = source_track(project, source)?.clone();
    let rack = parent
        .external_drum_rack
        .as_ref()
        .ok_or("Create the external drum rack first")?;
    if let Some(binding) = rack
        .bindings
        .iter()
        .find(|binding| binding.input_note == note)
    {
        if owned_pad(project, source, binding).is_some() {
            return Ok(binding.track_id);
        }
        if project.find_track(binding.track_id).is_some() {
            return Err("This pad track was replaced or its input filter changed; restore its ownership before editing the rack".into());
        }
    }
    let mut child = Track::new(TrackKind::Midi);
    child.name = format!("{} · {}", parent.name, pad_name(note));
    child.plugin = if rack.shared_instance {
        None
    } else {
        parent.plugin.clone()
    };
    child.gain = 1.0;
    child.pan = 0.0;
    child.effects = if rack.shared_instance {
        Vec::new()
    } else {
        parent.effects.clone()
    };
    child.generated_part = parent.generated_part;
    child.role = Some("drums".into());
    child.auto_freeze_allowed = false;
    child.midi_input_note = Some(note);
    child.external_drum_pad = Some(ExternalDrumPad {
        source_track: source,
        input_note: note,
    });
    child.clips = pad_clips(&parent, note, note);
    let id = child.id;
    project.tracks.push(child);
    let rack = project
        .find_track_mut(source)
        .unwrap()
        .external_drum_rack
        .as_mut()
        .unwrap();
    rack.bindings.retain(|binding| binding.input_note != note);
    rack.bindings.push(DrumPadBinding {
        input_note: note,
        output_note: note,
        name: pad_name(note),
        track_id: id,
        audio_output: None,
        mixer_channel: None,
    });
    rack.bindings.sort_by_key(|binding| binding.input_note);
    Ok(id)
}

/// Create the complete default pad layout and any additional pitches used by
/// the source. Every child is a MIDI lane; the source remains the only VST3.
pub fn create(project: &mut Project, source: Uuid) -> Result<bool, String> {
    project.validate()?;
    let track = source_track(project, source)?;
    if let Some(rack) = &track.external_drum_rack {
        return if rack.shared_instance {
            Ok(false)
        } else {
            upgrade_shared_racks(project)
        };
    }
    let mut notes = used_notes(track);
    notes.extend(MAIN_PADS.iter().map(|(note, _)| *note));
    notes.sort_unstable();
    notes.dedup();
    let mut candidate = project.clone();
    candidate.version = candidate
        .version
        .max(crate::model::SHARED_DRUM_PROJECT_VERSION);
    candidate.find_track_mut(source).unwrap().external_drum_rack = Some(ExternalDrumRack {
        enabled: true,
        shared_instance: true,
        bindings: Vec::new(),
    });
    candidate.find_track_mut(source).unwrap().render_cache = None;
    candidate
        .find_track_mut(source)
        .unwrap()
        .auto_freeze_allowed = false;
    for note in notes {
        add_pad_inner(&mut candidate, source, note)?;
    }
    candidate.validate()?;
    *project = candidate;
    Ok(true)
}

/// Upgrade only proven 0.18 rack ownership. Edited MIDI, clip identities and
/// pad mixer/effect/cache metadata are retained for recovery; independent
/// replacements are not adopted or stripped of their instruments.
pub fn upgrade_shared_racks(project: &mut Project) -> Result<bool, String> {
    project.validate()?;
    let sources: Vec<_> = project
        .tracks
        .iter()
        .filter(|track| {
            is_mt_track(track)
                && track
                    .external_drum_rack
                    .as_ref()
                    .is_some_and(|rack| !rack.shared_instance)
        })
        .map(|track| track.id)
        .collect();
    if sources.is_empty() {
        return Ok(false);
    }
    let mut candidate = project.clone();
    candidate.version = candidate
        .version
        .max(crate::model::SHARED_DRUM_PROJECT_VERSION);
    for source in sources {
        let bindings = candidate
            .find_track(source)
            .unwrap()
            .external_drum_rack
            .as_ref()
            .unwrap()
            .bindings
            .clone();
        let owned: Vec<_> = bindings
            .iter()
            .filter_map(|binding| owned_pad(&candidate, source, binding).map(|track| track.id))
            .collect();
        for id in owned {
            let child = candidate.find_track_mut(id).unwrap();
            // Keep exact opaque bytes and pending normalized edits without
            // allowing a normal renderer to create another sample engine.
            child.external_drum_legacy_plugin = child.plugin.take();
            child.auto_freeze_allowed = false;
        }
        let parent = candidate.find_track_mut(source).unwrap();
        parent.render_cache = None;
        parent.auto_freeze_allowed = false;
        parent.external_drum_rack.as_mut().unwrap().shared_instance = true;
        // Fill missing default lanes without replacing stale/unrelated tracks.
        for (note, _) in MAIN_PADS {
            let present = candidate
                .find_track(source)
                .unwrap()
                .external_drum_rack
                .as_ref()
                .unwrap()
                .bindings
                .iter()
                .any(|binding| binding.input_note == note);
            if !present {
                add_pad_inner(&mut candidate, source, note)?;
            }
        }
    }
    candidate.validate()?;
    *project = candidate;
    Ok(true)
}

pub fn add_pad(project: &mut Project, source: Uuid, note: u8) -> Result<Uuid, String> {
    project.validate()?;
    let mut candidate = project.clone();
    let id = add_pad_inner(&mut candidate, source, note)?;
    candidate.validate()?;
    *project = candidate;
    Ok(id)
}

/// Explicit MIDI rebuild replaces pad clips and retains every mixer/instrument
/// setting. Source edits are not propagated until this transaction is invoked.
pub fn rebuild(project: &mut Project, source: Uuid) -> Result<bool, String> {
    project.validate()?;
    let parent = source_track(project, source)?.clone();
    let rack = parent
        .external_drum_rack
        .as_ref()
        .ok_or("Create the external drum rack first")?;
    for binding in &rack.bindings {
        if let Some(child) = project.find_track(binding.track_id) {
            if owned_pad(project, source, binding).is_none() {
                return Err(format!(
                    "Pad {} was replaced; MIDI rebuild cancelled",
                    binding.name
                ));
            }
            if child.clips.iter().any(|clip| clip.locked) {
                return Err(format!(
                    "Unlock clips in {} before rebuilding its MIDI",
                    child.name
                ));
            }
        }
    }
    let mut candidate = project.clone();
    for note in used_notes(&parent) {
        add_pad_inner(&mut candidate, source, note)?;
    }
    let bindings = candidate
        .find_track(source)
        .unwrap()
        .external_drum_rack
        .as_ref()
        .unwrap()
        .bindings
        .clone();
    let mut changed = false;
    for binding in bindings {
        if owned_pad(&candidate, source, &binding).is_some() {
            let clips = pad_clips(&parent, binding.input_note, binding.output_note);
            let child = candidate.find_track_mut(binding.track_id).unwrap();
            child.clips = clips;
            child.render_cache = None;
            changed = true;
        }
    }
    candidate.validate()?;
    *project = candidate;
    Ok(changed)
}

fn effect(settings: EffectSettings) -> AudioEffect {
    let mut effect = AudioEffect::new(settings.kind());
    effect.settings = settings;
    effect
}

fn preset_settings(note: u8, preset: PadPreset) -> (f32, f32, Vec<AudioEffect>) {
    let note = role_note(note);
    if preset == PadPreset::Dry {
        return (1.0, 0.0, Vec::new());
    }
    let kick = note == 36;
    let snare = matches!(note, 38 | 37);
    let tom = matches!(note, 48 | 45 | 41);
    let pan = match note {
        48 => -0.3,
        45 => 0.0,
        41 => 0.3,
        49 => -0.45,
        57 => 0.45,
        51 | 53 => 0.2,
        42 | 44 | 46 | 65 => -0.15,
        _ => 0.0,
    };
    let gain = if kick {
        0.7
    } else if snare {
        0.65
    } else if tom {
        0.6
    } else {
        0.4
    };
    let mut eq = EffectSettings::new(EffectKind::Eq);
    if let EffectSettings::Eq { bands } = &mut eq {
        bands[0].enabled = true;
        bands[0].filter = EqFilter::HighPass;
        bands[0].frequency_hz = if kick {
            30.0
        } else if snare || tom {
            65.0
        } else {
            180.0
        };
        bands[2].frequency_hz = if kick { 300.0 } else { 450.0 };
        bands[2].gain_db = if preset == PadPreset::Metal {
            -3.0
        } else {
            -1.5
        };
    }
    let mut effects = vec![effect(eq)];
    if kick || snare || tom {
        effects.push(effect(EffectSettings::Compressor {
            threshold_db: if kick { -16.0 } else { -18.0 },
            ratio: if preset == PadPreset::Metal { 3.0 } else { 2.0 },
            attack_ms: if kick { 8.0 } else { 15.0 },
            release_ms: if kick { 70.0 } else { 120.0 },
            knee_db: 6.0,
            makeup_db: 0.0,
        }));
    }
    if !kick && (preset == PadPreset::Shoegaze || snare) {
        effects.push(effect(EffectSettings::Reverb {
            mix: if preset == PadPreset::Shoegaze {
                if snare || tom { 0.2 } else { 0.12 }
            } else {
                0.06
            },
            size: if preset == PadPreset::Shoegaze {
                0.7
            } else {
                0.25
            },
            damping: 0.6,
            predelay_ms: 18.0,
            decay_seconds: None,
        }));
    }
    effects.push(effect(EffectSettings::Limiter {
        ceiling_db: -3.0,
        release_ms: 80.0,
        true_peak: false,
    }));
    (gain, pan, effects)
}

/// Genre starting points replace owned pad gain/pan/native racks explicitly.
/// Plugin state/mapping and MIDI stay intact; missing children are skipped and
/// an existing replacement aborts the whole transaction before any edits.
pub fn preset(project: &mut Project, source: Uuid, selected: PadPreset) -> Result<bool, String> {
    project.validate()?;
    let rack = source_track(project, source)?
        .external_drum_rack
        .as_ref()
        .ok_or("Create the external drum rack first")?
        .clone();
    if rack.shared_instance {
        return Err("Per-pad effects are unavailable while MIDI lanes share one drum kit".into());
    }
    for binding in &rack.bindings {
        if project.find_track(binding.track_id).is_some()
            && owned_pad(project, source, binding).is_none()
        {
            return Err(format!(
                "Pad {} was replaced; preset cancelled",
                binding.name
            ));
        }
    }
    let mut candidate = project.clone();
    let mut changed = false;
    for binding in &rack.bindings {
        if owned_pad(&candidate, source, binding).is_none() {
            continue;
        }
        let (gain, pan, effects) = preset_settings(binding.output_note, selected);
        let track = candidate.find_track_mut(binding.track_id).unwrap();
        let same_effects = track.effects.len() == effects.len()
            && track.effects.iter().zip(&effects).all(|(left, right)| {
                left.enabled == right.enabled && left.settings == right.settings
            });
        if track.gain == gain && track.pan == pan && same_effects {
            continue;
        }
        changed = true;
        track.gain = gain;
        track.pan = pan;
        track.effects = effects;
    }
    candidate.validate()?;
    *project = candidate;
    Ok(changed)
}

#[cfg(test)]
mod audio_routing_tests {
    use super::*;
    use crate::model::PluginRef;

    fn kit() -> (Project, Uuid) {
        let mut project = Project::new();
        let source = project.add_track(TrackKind::Midi);
        project.find_track_mut(source).unwrap().plugin = Some(PluginRef {
            path: "MT.vst3".into(),
            class_id: MT_CLASS_ID.into(),
            name: "MT".into(),
            state: vec![1, 2],
            parameters: Default::default(),
        });
        create(&mut project, source).unwrap();
        (project, source)
    }
    fn lane(project: &Project, source: Uuid, note: u8) -> Uuid {
        project
            .find_track(source)
            .unwrap()
            .external_drum_rack
            .as_ref()
            .unwrap()
            .bindings
            .iter()
            .find(|binding| binding.output_note == note)
            .unwrap()
            .track_id
    }

    #[test]
    fn routes_one_owner_per_mixer_channel_and_requires_explicit_custom_mapping() {
        let (mut project, source) = kit();
        let closed = lane(&project, source, 42);
        let half = lane(&project, source, 44);
        assert_eq!(ensure_audio_route(&mut project, closed).unwrap(), closed);
        assert_eq!(
            audio_routes(&project, source)[0],
            DrumAudioRoute {
                lane: closed,
                bus: 1,
                mixer_channel: 3
            }
        );
        let before = serde_json::to_vec(&project).unwrap();
        assert!(
            ensure_audio_route(&mut project, half)
                .unwrap_err()
                .contains("Choose")
        );
        assert_eq!(before, serde_json::to_vec(&project).unwrap());
        project
            .find_track_mut(source)
            .unwrap()
            .external_drum_rack
            .as_mut()
            .unwrap()
            .bindings
            .iter_mut()
            .find(|binding| binding.track_id == half)
            .unwrap()
            .mixer_channel = Some(3);
        assert_eq!(ensure_audio_route(&mut project, half).unwrap(), closed);
        assert_eq!(audio_routes(&project, source).len(), 1);
        assert_eq!(audio_owner(&project, half).unwrap().lane, closed);
        assert_eq!(project.version, crate::model::DRUM_AUDIO_PROJECT_VERSION);
        project.validate().unwrap();
    }

    #[test]
    fn release_preserves_channel_settings_returns_strip_to_main_and_reuses_output() {
        let (mut project, source) = kit();
        let kick = lane(&project, source, 36);
        let snare = lane(&project, source, 38);
        ensure_audio_route(&mut project, kick).unwrap();
        project
            .find_track_mut(kick)
            .unwrap()
            .effects
            .push(AudioEffect::new(EffectKind::Reverb));
        project.find_track_mut(kick).unwrap().gain = 0.5;
        project.find_track_mut(kick).unwrap().pan = -0.3;
        let effects = project.find_track(kick).unwrap().effects.clone();
        assert!(disable_audio_route(&mut project, kick).unwrap());
        assert!(audio_routes(&project, source).is_empty());
        assert!(!disable_audio_route(&mut project, kick).unwrap());
        let parent = project.find_track(source).unwrap();
        assert_eq!(
            parent.plugin.as_ref().unwrap().parameters[&40],
            mt_output_normalized(0)
        );
        let binding = parent
            .external_drum_rack
            .as_ref()
            .unwrap()
            .bindings
            .iter()
            .find(|binding| binding.track_id == kick)
            .unwrap();
        assert_eq!(binding.audio_output, None);
        assert_eq!(binding.mixer_channel, Some(0));
        assert_eq!(project.find_track(kick).unwrap().effects, effects);
        assert_eq!(project.find_track(kick).unwrap().gain, 0.5);
        assert_eq!(project.find_track(kick).unwrap().pan, -0.3);
        ensure_audio_route(&mut project, snare).unwrap();
        assert_eq!(audio_routes(&project, source)[0].bus, 1);
        ensure_audio_route(&mut project, kick).unwrap();
        assert_eq!(audio_owner(&project, kick).unwrap().bus, 2);
        project.validate().unwrap();
    }

    #[test]
    fn eighth_distinct_audio_channel_fails_without_mutating_or_loading_a_plugin() {
        let (mut project, source) = kit();
        for note in [36, 38, 37, 42, 46, 48, 45] {
            let id = lane(&project, source, note);
            ensure_audio_route(&mut project, id).unwrap();
        }
        let before = serde_json::to_vec(&project).unwrap();
        let low = lane(&project, source, 41);
        assert!(
            ensure_audio_route(&mut project, low)
                .unwrap_err()
                .contains("seven")
        );
        assert_eq!(before, serde_json::to_vec(&project).unwrap());
        assert_eq!(
            project
                .tracks
                .iter()
                .filter(|track| track.plugin.is_some())
                .count(),
            1
        );
        let routes = audio_routes(&project, source);
        assert_eq!(
            routes
                .iter()
                .map(|route| route.bus)
                .collect::<HashSet<_>>()
                .len(),
            7
        );
    }

    #[test]
    fn enabling_drum_audio_route_preserves_newer_mixer_format_and_existing_bus() {
        let (mut project, source) = kit();
        let bus = crate::routing::add_bus(&mut project, "Whole kit").unwrap();
        crate::routing::set_track_output(
            &mut project,
            source,
            crate::routing::RoutingDestination::Bus(bus),
        )
        .unwrap();
        let saved_routing = project.routing.clone();
        let version = project.version;
        let kick = lane(&project, source, 36);
        ensure_audio_route(&mut project, kick).unwrap();
        assert_eq!(project.version, version);
        assert_eq!(project.routing, saved_routing);
        project.validate().unwrap();
    }

    #[test]
    fn routed_effects_invalidate_shared_cache_but_parent_faders_and_archives_do_not() {
        let (mut project, source) = kit();
        let kick = lane(&project, source, 36);
        let snare = lane(&project, source, 38);
        let old = project.render_signature(project.find_track(source).unwrap());
        project
            .find_track_mut(kick)
            .unwrap()
            .effects
            .push(AudioEffect::new(EffectKind::Reverb));
        assert_eq!(
            old,
            project.render_signature(project.find_track(source).unwrap())
        );
        ensure_audio_route(&mut project, kick).unwrap();
        let routed = project.render_signature(project.find_track(source).unwrap());
        assert_ne!(old, routed);
        project.find_track_mut(kick).unwrap().gain = 0.5;
        let changed = project.render_signature(project.find_track(source).unwrap());
        assert_ne!(routed, changed);
        project.find_track_mut(source).unwrap().gain = 0.7;
        project
            .find_track_mut(source)
            .unwrap()
            .effects
            .push(AudioEffect::new(EffectKind::Delay));
        project
            .find_track_mut(snare)
            .unwrap()
            .effects
            .push(AudioEffect::new(EffectKind::Delay));
        assert_eq!(
            changed,
            project.render_signature(project.find_track(source).unwrap())
        );
        project.find_track_mut(kick).unwrap().effects[0].enabled = false;
        assert_ne!(
            changed,
            project.render_signature(project.find_track(source).unwrap())
        );
    }

    #[test]
    fn routing_round_trips_and_rejects_invalid_bus_channel_or_old_format() {
        let (mut project, source) = kit();
        let kick = lane(&project, source, 36);
        ensure_audio_route(&mut project, kick).unwrap();
        let saved = serde_json::to_vec(&project).unwrap();
        let restored: Project = serde_json::from_slice(&saved).unwrap();
        restored.validate().unwrap();
        assert_eq!(
            audio_routes(&project, source),
            audio_routes(&restored, source)
        );
        project.version = crate::model::SHARED_DRUM_PROJECT_VERSION;
        assert!(project.validate().unwrap_err().contains("format 4"));
        project.version = crate::model::DRUM_AUDIO_PROJECT_VERSION;
        let binding = project
            .find_track_mut(source)
            .unwrap()
            .external_drum_rack
            .as_mut()
            .unwrap()
            .bindings
            .iter_mut()
            .find(|binding| binding.track_id == kick)
            .unwrap();
        binding.audio_output = Some(0);
        assert!(project.validate().is_err());
        project
            .find_track_mut(source)
            .unwrap()
            .external_drum_rack
            .as_mut()
            .unwrap()
            .bindings
            .iter_mut()
            .find(|binding| binding.track_id == kick)
            .unwrap()
            .audio_output = Some(1);
        project
            .find_track_mut(source)
            .unwrap()
            .external_drum_rack
            .as_mut()
            .unwrap()
            .bindings
            .iter_mut()
            .find(|binding| binding.track_id == kick)
            .unwrap()
            .mixer_channel = Some(13);
        assert!(project.validate().is_err());
    }

    #[test]
    fn stale_audio_owner_cannot_create_a_second_channel_claim() {
        for replaced in [false, true] {
            let (mut project, source) = kit();
            let kick = lane(&project, source, 36);
            let snare = lane(&project, source, 38);
            ensure_audio_route(&mut project, kick).unwrap();
            if replaced {
                project.find_track_mut(kick).unwrap().native_instrument = Some(
                    crate::synth::NativeInstrument::Synth(crate::synth::SynthSettings::default()),
                );
            } else {
                project.tracks.retain(|track| track.id != kick);
            }
            project
                .find_track_mut(source)
                .unwrap()
                .external_drum_rack
                .as_mut()
                .unwrap()
                .bindings
                .iter_mut()
                .find(|binding| binding.track_id == snare)
                .unwrap()
                .mixer_channel = Some(0);
            project.validate().unwrap();
            let before = serde_json::to_vec(&project).unwrap();
            assert!(
                ensure_audio_route(&mut project, snare)
                    .unwrap_err()
                    .contains("missing or replaced")
            );
            assert_eq!(serde_json::to_vec(&project).unwrap(), before);
            project.validate().unwrap();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Note, PluginRef};
    fn source() -> (Project, Uuid) {
        let mut project = Project::new();
        let id = project.add_track(TrackKind::Midi);
        let track = project.find_track_mut(id).unwrap();
        track.plugin = Some(PluginRef {
            path: "MT.vst3".into(),
            class_id: MT_CLASS_ID.into(),
            name: "MT-PowerDrumKit".into(),
            state: vec![8, 7, 6],
            parameters: std::collections::BTreeMap::from([(53, 0.6)]),
        });
        let mut clip = Clip::midi(
            "Source",
            7.0,
            2.0,
            vec![
                Note {
                    pitch: 36,
                    start_beat: 0.0,
                    length_beats: 0.25,
                    velocity: 0.6,
                    string_position: None,
                },
                Note {
                    pitch: 36,
                    start_beat: 1.0,
                    length_beats: 0.25,
                    velocity: 0.7,
                    string_position: None,
                },
                Note {
                    pitch: 38,
                    start_beat: 1.5,
                    length_beats: 0.5,
                    velocity: 0.8,
                    string_position: None,
                },
            ],
        );
        clip.source_offset_beats = 0.5;
        track.clips.push(clip);
        (project, id)
    }
    #[test]
    fn split_preserves_original_mapping_state_timing_and_independent_notes() {
        let (mut project, id) = source();
        assert_eq!(project.version, crate::model::PROJECT_VERSION);
        let original = project.find_track(id).unwrap().clone();
        create(&mut project, id).unwrap();
        assert_eq!(project.version, crate::model::SHARED_DRUM_PROJECT_VERSION);
        assert_eq!(project.tracks.len(), 18);
        assert_eq!(
            project
                .tracks
                .iter()
                .filter(|track| track.plugin.is_some())
                .count(),
            1
        );
        let rack = project
            .find_track(id)
            .unwrap()
            .external_drum_rack
            .as_ref()
            .unwrap();
        assert!(rack.shared_instance);
        assert_eq!(rack.bindings.len(), MAIN_PADS.len());
        for binding in &rack.bindings {
            let child = owned_pad(&project, id, binding).unwrap();
            assert!(child.plugin.is_none());
            assert!(child.native_instrument.is_none());
            assert!(child.effects.is_empty());
            assert!(!child.auto_freeze_allowed);
            assert!(!child.armed);
            assert_eq!(child.gain, 1.0);
            if child.clips.is_empty() {
                continue;
            }
            assert_eq!(child.clips[0].start_beat, 7.0);
            assert_eq!(child.clips[0].source_offset_beats, 0.5);
            assert_ne!(child.clips[0].id, original.clips[0].id);
            assert!(
                child.clips[0]
                    .effective_notes()
                    .iter()
                    .all(|note| note.pitch == binding.output_note)
            );
        }
        assert_eq!(
            serde_json::to_vec(&project.find_track(id).unwrap().clips).unwrap(),
            serde_json::to_vec(&original.clips).unwrap()
        );
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("rack.noctave");
        project.save(&path).unwrap();
        let loaded = Project::load(&path).unwrap();
        assert_eq!(loaded.version, crate::model::SHARED_DRUM_PROJECT_VERSION);
        let mut unsupported_legacy = loaded.clone();
        unsupported_legacy.version = crate::model::PROJECT_VERSION;
        assert!(
            unsupported_legacy
                .validate()
                .unwrap_err()
                .contains("format 2")
        );
        assert_eq!(
            loaded.find_track(id).unwrap().external_drum_rack,
            project.find_track(id).unwrap().external_drum_rack
        );
        assert_eq!(
            serde_json::to_vec(&project.find_track(id).unwrap().plugin).unwrap(),
            serde_json::to_vec(&original.plugin).unwrap()
        );
        assert!(!create(&mut project, id).unwrap());
    }
    #[test]
    fn rebuild_is_explicit_preserves_pad_edits_and_rejects_replaced_or_locked_tracks() {
        let (mut project, id) = source();
        create(&mut project, id).unwrap();
        let child = project
            .find_track(id)
            .unwrap()
            .external_drum_rack
            .as_ref()
            .unwrap()
            .bindings[0]
            .track_id;
        project.find_track_mut(child).unwrap().gain = 0.23;
        project
            .find_track_mut(child)
            .unwrap()
            .effects
            .push(AudioEffect::new(EffectKind::Reverb));
        project.find_track_mut(child).unwrap().clips[0].name = "Edited pad copy".into();
        let instrument = serde_json::to_vec(&project.find_track(child).unwrap().plugin).unwrap();
        let effects = project.find_track(child).unwrap().effects.clone();
        rebuild(&mut project, id).unwrap();
        assert_eq!(project.find_track(child).unwrap().gain, 0.23);
        assert_eq!(project.find_track(child).unwrap().effects, effects);
        assert_eq!(
            serde_json::to_vec(&project.find_track(child).unwrap().plugin).unwrap(),
            instrument
        );
        project.find_track_mut(child).unwrap().clips[0].locked = true;
        let before = serde_json::to_vec(&project).unwrap();
        assert!(rebuild(&mut project, id).unwrap_err().contains("Unlock"));
        assert_eq!(serde_json::to_vec(&project).unwrap(), before);
        project.find_track_mut(child).unwrap().clips[0].locked = false;
        project.find_track_mut(child).unwrap().midi_input_note = Some(127);
        let before = serde_json::to_vec(&project).unwrap();
        assert!(preset(&mut project, id, PadPreset::Metal).is_err());
        assert_eq!(serde_json::to_vec(&project).unwrap(), before);
    }
    #[test]
    fn default_layout_is_complete_and_shared_pad_effects_are_deferred() {
        let (mut project, id) = source();
        create(&mut project, id).unwrap();
        let pad = add_pad(&mut project, id, 46).unwrap();
        assert!(project.find_track(pad).unwrap().clips.is_empty());
        assert_eq!(add_pad(&mut project, id, 46).unwrap(), pad);
        assert!(create(&mut project, pad).is_err());
        let saved = serde_json::to_vec(&project).unwrap();
        for selected in [PadPreset::Metal, PadPreset::Shoegaze, PadPreset::Dry] {
            assert!(
                preset(&mut project, id, selected)
                    .unwrap_err()
                    .contains("share one drum kit")
            );
            assert_eq!(serde_json::to_vec(&project).unwrap(), saved);
        }
    }

    fn legacy_source() -> (Project, Uuid) {
        let (mut project, source) = source();
        create(&mut project, source).unwrap();
        let plugin = project.find_track(source).unwrap().plugin.clone();
        let mut children = Vec::new();
        let parent = project.find_track_mut(source).unwrap();
        let rack = parent.external_drum_rack.as_mut().unwrap();
        rack.shared_instance = false;
        rack.bindings
            .retain(|binding| matches!(binding.input_note, 36 | 38));
        children.extend(rack.bindings.iter().map(|binding| binding.track_id));
        project
            .tracks
            .retain(|track| track.id == source || children.contains(&track.id));
        for child in project.tracks.iter_mut().filter(|track| track.id != source) {
            child.plugin = plugin.clone();
        }
        project.version = crate::model::EXTERNAL_DRUM_PROJECT_VERSION;
        project.validate().unwrap();
        (project, source)
    }

    #[test]
    fn legacy_upgrade_keeps_edited_notes_clip_identity_and_archived_pad_state() {
        let (mut project, source) = legacy_source();
        let child = project
            .find_track(source)
            .unwrap()
            .external_drum_rack
            .as_ref()
            .unwrap()
            .bindings[0]
            .track_id;
        let track = project.find_track_mut(child).unwrap();
        track.clips[0].name = "Edited kick lane".into();
        track.clips[0].locked = true;
        if let ClipContent::Midi { notes } = &mut track.clips[0].content {
            notes[0].velocity = 0.29;
        }
        track.gain = 0.43;
        track.pan = -0.12;
        track.effects.push(AudioEffect::new(EffectKind::Reverb));
        track.plugin.as_mut().unwrap().state = vec![1, 2, 3, 4];
        track.render_cache = Some(crate::model::TrackRenderCache {
            path: "pad-cache.wav".into(),
            signature: "legacy-pad".into(),
            length_beats: 9.0,
            storage: crate::cache::CacheStorage::Persistent,
        });
        let child_before = track.clone();
        let root_before = project.find_track(source).unwrap().clone();
        project.find_track_mut(source).unwrap().render_cache = child_before.render_cache.clone();
        assert!(upgrade_shared_racks(&mut project).unwrap());
        assert_eq!(project.version, crate::model::SHARED_DRUM_PROJECT_VERSION);
        assert_eq!(
            project
                .tracks
                .iter()
                .filter(|track| track.plugin.is_some())
                .count(),
            1
        );
        let child_after = project.find_track(child).unwrap();
        assert_eq!(
            serde_json::to_vec(&child_after.clips).unwrap(),
            serde_json::to_vec(&child_before.clips).unwrap()
        );
        assert_eq!(
            serde_json::to_vec(&child_after.external_drum_legacy_plugin).unwrap(),
            serde_json::to_vec(&child_before.plugin).unwrap()
        );
        assert_eq!(
            serde_json::to_vec(&child_after.render_cache).unwrap(),
            serde_json::to_vec(&child_before.render_cache).unwrap()
        );
        assert_eq!(
            (child_after.gain, child_after.pan),
            (child_before.gain, child_before.pan)
        );
        assert_eq!(child_after.effects, child_before.effects);
        let root_after = project.find_track(source).unwrap();
        assert!(root_after.render_cache.is_none());
        assert_eq!(
            serde_json::to_vec(&root_after.plugin).unwrap(),
            serde_json::to_vec(&root_before.plugin).unwrap()
        );
        assert_eq!(
            serde_json::to_vec(&root_after.clips).unwrap(),
            serde_json::to_vec(&root_before.clips).unwrap()
        );
        assert_eq!(shared_lane_source(&project, child).unwrap().0, source);
        let snapshot = serde_json::to_vec(&project).unwrap();
        assert!(!upgrade_shared_racks(&mut project).unwrap());
        assert_eq!(serde_json::to_vec(&project).unwrap(), snapshot);
    }

    #[test]
    fn load_upgrades_v2_but_preserves_the_original_file_and_replaced_pad() {
        let (mut project, source) = legacy_source();
        let replaced = project
            .find_track(source)
            .unwrap()
            .external_drum_rack
            .as_ref()
            .unwrap()
            .bindings[1]
            .track_id;
        project
            .find_track_mut(replaced)
            .unwrap()
            .plugin
            .as_mut()
            .unwrap()
            .class_id = "00000000000000000000000000000000".into();
        let replacement_before = serde_json::to_vec(project.find_track(replaced).unwrap()).unwrap();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("legacy.noctave");
        project.save(&path).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        let loaded = Project::load(&path).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        assert_eq!(loaded.version, crate::model::SHARED_DRUM_PROJECT_VERSION);
        assert_eq!(
            serde_json::to_vec(loaded.find_track(replaced).unwrap()).unwrap(),
            replacement_before
        );
        let binding = loaded
            .find_track(source)
            .unwrap()
            .external_drum_rack
            .as_ref()
            .unwrap()
            .bindings
            .iter()
            .find(|binding| binding.track_id == replaced)
            .unwrap();
        assert!(owned_pad(&loaded, source, binding).is_none());
        assert!(shared_lane_source(&loaded, replaced).is_none());
        let mut invalid = loaded.clone();
        invalid.version = crate::model::EXTERNAL_DRUM_PROJECT_VERSION;
        assert!(invalid.validate().unwrap_err().contains("format 3"));
        invalid.version = crate::model::PROJECT_VERSION;
        assert!(invalid.validate().unwrap_err().contains("format 2"));
    }

    #[test]
    fn shared_cache_signature_tracks_lane_midi_and_audibility_without_pad_effects() {
        let (mut project, source) = source();
        create(&mut project, source).unwrap();
        let child = project
            .find_track(source)
            .unwrap()
            .external_drum_rack
            .as_ref()
            .unwrap()
            .bindings[0]
            .track_id;
        let signature = project.render_signature(project.find_track(source).unwrap());
        let track = project.find_track_mut(child).unwrap();
        track.gain = 0.5;
        track.pan = 0.2;
        track.effects.push(AudioEffect::new(EffectKind::Reverb));
        assert_eq!(
            project.render_signature(project.find_track(source).unwrap()),
            signature
        );
        project.find_track_mut(source).unwrap().clips[0].name = "Archived arrangement only".into();
        assert_eq!(
            project.render_signature(project.find_track(source).unwrap()),
            signature
        );
        project.find_track_mut(child).unwrap().muted = true;
        assert_ne!(
            project.render_signature(project.find_track(source).unwrap()),
            signature
        );
        project.find_track_mut(child).unwrap().muted = false;
        project.find_track_mut(child).unwrap().solo = true;
        assert_ne!(
            project.render_signature(project.find_track(source).unwrap()),
            signature
        );
        project.find_track_mut(child).unwrap().solo = false;
        let ClipContent::Midi { notes } =
            &mut project.find_track_mut(child).unwrap().clips[0].content
        else {
            panic!()
        };
        notes[0].velocity = 0.2;
        assert_ne!(
            project.render_signature(project.find_track(source).unwrap()),
            signature
        );
    }

    #[test]
    fn legacy_json_defaults_to_old_mode_and_non_mt_racks_are_not_migrated() {
        let (mut project, source) = legacy_source();
        let mut value = serde_json::to_value(&project).unwrap();
        value["tracks"][0]["external_drum_rack"]
            .as_object_mut()
            .unwrap()
            .remove("shared_instance");
        let legacy: Project = serde_json::from_value(value).unwrap();
        assert!(
            !legacy
                .find_track(source)
                .unwrap()
                .external_drum_rack
                .as_ref()
                .unwrap()
                .shared_instance
        );
        project
            .find_track_mut(source)
            .unwrap()
            .plugin
            .as_mut()
            .unwrap()
            .class_id = "00000000000000000000000000000000".into();
        let snapshot = serde_json::to_vec(&project).unwrap();
        assert!(!upgrade_shared_racks(&mut project).unwrap());
        assert_eq!(serde_json::to_vec(&project).unwrap(), snapshot);
    }

    #[test]
    fn save_as_keeps_shared_kit_cache_valid_against_child_lanes() {
        let (mut project, source) = source();
        create(&mut project, source).unwrap();
        let original = tempfile::tempdir().unwrap();
        let destination = tempfile::tempdir().unwrap();
        let path = original.path().join("kit.wav");
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 8000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::create(&path, spec).unwrap();
        for _ in 0..8000 {
            writer.write_sample(1000_i16).unwrap();
        }
        writer.finalize().unwrap();
        let signature = project.render_signature(project.find_track(source).unwrap());
        project.find_track_mut(source).unwrap().render_cache =
            Some(crate::model::TrackRenderCache {
                path: "kit.wav".into(),
                signature: signature.clone(),
                length_beats: 9.0,
                storage: crate::cache::CacheStorage::Persistent,
            });
        let saved = project
            .save_as(destination.path().join("portable.noctave"), original.path())
            .unwrap();
        let root = saved.find_track(source).unwrap();
        let cache = root.render_cache.as_ref().unwrap();
        assert!(Project::resolve_audio_path(&cache.path, destination.path()).is_file());
        assert_eq!(cache.signature, saved.render_signature(root));
        assert_eq!(cache.signature, signature);
        assert!(!root.auto_freeze_allowed);
    }

    #[test]
    fn inactive_legacy_source_retains_copy_ownership_and_exports_only_independent_parts() {
        let (mut project, source) = legacy_source();
        for track in &mut project.tracks {
            track.generated_part = Some(crate::export::GeneratedPartKind::Rhythm);
        }
        let bindings = project
            .find_track(source)
            .unwrap()
            .external_drum_rack
            .as_ref()
            .unwrap()
            .bindings
            .clone();
        let replacement = PluginRef {
            path: "Other.vst3".into(),
            class_id: "00000000000000000000000000000000".into(),
            name: "Other instrument".into(),
            state: Vec::new(),
            parameters: Default::default(),
        };
        for instrument in [None, Some(replacement.clone())] {
            project.find_track_mut(source).unwrap().plugin = instrument;
            for binding in &bindings {
                assert!(owned_pad(&project, source, binding).is_some());
                assert!(shared_lane_source(&project, binding.track_id).is_none());
            }
            assert_eq!(
                crate::export::generated_parts(&project)
                    .iter()
                    .map(|part| part.track)
                    .collect::<Vec<_>>(),
                vec![source]
            );
            let saved = serde_json::to_vec(&project).unwrap();
            assert!(create(&mut project, source).is_err());
            assert_eq!(serde_json::to_vec(&project).unwrap(), saved);
        }
        // A child replacement is independent even though its old marker is
        // retained, and must remain eligible rather than being suppressed.
        let child = bindings[0].track_id;
        project.find_track_mut(child).unwrap().plugin = Some(replacement);
        assert!(owned_pad(&project, source, &bindings[0]).is_none());
        assert_eq!(
            crate::export::generated_parts(&project)
                .iter()
                .map(|part| part.track)
                .collect::<Vec<_>>(),
            vec![source, child]
        );
    }
}
