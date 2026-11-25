# Project documents and musical data

The working-title application uses a versioned UTF-8 JSON project document.
The extension is a user-interface convention; the parser checks the JSON
structure and `version`, rather than trusting the filename. Ordinary projects
use format version **1**. Creating a shared external drum kit upgrades that
project to format version **3**, supported by application 0.19.0. Format 2
describes the older 0.18 per-pad instance model; valid MT racks migrate in
memory on load, without rewriting the source file. Shared kits without audio
routing save format 3; subgroup audio routing requires **format 4**, supported
by application 0.20.0.
Mixer routing/VST3 effects use format **5** (application 0.28.0). An enabled,
positive DAW note hold uses format **6** (application 0.29.0). The optional
track `host_release` stores `enabled` and `hold_ms` (finite 0–5000, default
disabled/500 ms). Bypass retains the chosen duration, preserves legacy source
cache signatures and leaves original MIDI intact; enabling a positive hold
changes the source fingerprint. Default settings are omitted from JSON.
Earlier applications reject unsupported versions instead of ignoring drum
routing. Unrelated projects remain format 1. Documents without a
version, or with version 0, are migrated using additive defaults. A format newer
than the application's supported maximum is rejected rather than rewritten.

The root document contains a UUID, project name, BPM, time signature, master
gain, tracks, song sections, user-authored chord annotations (`harmony`), a `tempo_map` and an optional loop `[start_beat, end_beat]`.
Positions use quarter-note beats. A 7/8 bar contains 3.5 beats. Track, clip and
section identifiers remain stable across save/load and undo snapshots.

The serde-default root `mix_settings` stores `start_beat`, `length_beats`,
optional `selected_track`, and `target_peak_db`. Defaults are beat zero,
16 quarter-note beats, all audible channels, and −6 dBFS sample-peak headroom.
The target is validated from −24 to −1 dBFS; range values must be finite and
positive. Execution additionally bounds analysis to 120 seconds ending within
the first 20 minutes. These work limits do not truncate the saved arrangement.
`selected_track` limits Mix Assistant corrections, not audible context evidence.

The serde-default root `auto_mix_settings` stores an optional section UUID.
Omitting it uses the Mix Assistant range. Auto Mix uses the same peak target
and always considers all audible channels; it does not inherit a single-track
correction scope. Section selection informs analysis while candidate controls
remain global for the entire song. Up to eight intersecting sections may be
measured in one generation job.

Each track's serde-default `mix_locks` and the root `master_mix_locks` store
independent `gain`, `eq`, `compression`, and `pan` booleans, all false by
default. They protect assistant correction categories and do not lock clips.
Reports, LUFS/peak/spectrum evidence, Natural/Punchy/Wide candidates, scores,
checked recommendations, audition graphs, cancellation state and the last
assistant Reset checkpoint are transient. Applying an assistant changes only
ordinary saved gain/pan/effect settings as one Undo; Reset preserves subsequent
clip/note edits and refuses to overwrite later mixer/lock edits. Existing
version1 projects load with additive defaults and no automatic corrections.
See [Mix Assistant and Auto Mix](MIX_ASSISTANT.md) for measurement boundaries
and review behavior.

The serde-default `master_settings` stores `start_beat`, `length_beats`,
`target` (Dynamic/Balanced/Loud/Aggressive), optional saturation intent,
stereo-control intent, and six category locks (gain/EQ/compression/saturation/
stereo/limiter). Its range defaults to 16 beats from zero and its target to
Balanced. Master reports, candidates and reset history are transient; Apply
appends ordinary master effects without changing stored track audio/MIDI.
Track `generated_part` is an optional Harmony/Bass/Rhythm/Interpretation marker
for exports; old documents default to no marker. Render quality is a transient
export preference. See [Mastering and export](MASTERING_EXPORT.md).

Each chord annotation stores `id`, `name`, `start_beat`, and `length_beats`.
These are manual musical labels in the harmony lane. They do not generate notes,
infer chords from recordings, or imply an analysis result. Earlier version1
documents default to an empty harmony lane; annotation UUIDs and timing are validated.

## Tracks, clips and edits

The serde-default `harmony_generation` object stores mode, source selection,
range/section, key, genre/mood, complexity/creativity, exact u64 seed, chord span
and optional interpreted-part creation. Candidate previews and worker state
are transient. Harmony events additionally store `locked` (default false) and
optional typed `chord` data: root/quality, MIDI voicing, Roman numeral,
explanation and seed. Typed labels and voicing must agree. Manual renaming
clears typed data; old free-text annotations continue to load normally.

The optional root `raw_ideas` array defaults to empty for existing version1
documents. Each record references one audio clip on an Idea track and stores
interpretation strength, whole/pitch/rhythm locks, optional section context and
an optional analysis snapshot. Evidence includes raw detected notes, per-note
frequency/periodicity and phrase ranges; interpreted notes remain separate.
Optional `locked_notes` stores ordered unique interpreted-note indices and
`locked_phrases` stores finite source-relative spans. They default to empty for
older sessions. Locks and corrections are validated against the saved analysis
span, so stale evidence can remain saveable after a source trim.
Source-window/role/tempo signatures guard stale results. Snapshot length permits
old evidence to remain saveable after source trim while requiring re-analysis
before Apply. Portable asset relocation rebases only previously current
signatures. Source or section deletion prunes its associated references.

Application 0.21 adds `Pretty` interpretation strength and a defaulted `pretty`
settings object: `scale` (Auto/Chromatic/Major/Minor), MIDI pitch-class `key`
(0..11), `grid` (Eighth/Sixteenth/ThirtySecond), `simplify`, and
`normalize_velocity`. Missing settings retain legacy behavior. Pretty is an
editable MIDI interpretation; source audio, raw detector notes and acoustic
observations remain unchanged. Saved Pretty strength requires application 0.21
or later. Idea detector version 3 invalidates older evidence for Apply/Preview,
while preserving the saved evidence and locks for review and re-analysis.

Application 0.21.2 adds optional `Track.idea_preview_owner`, an Idea track UUID
on an empty MIDI instrument track reserved for Raw Idea audition. It defaults
to absent for older projects and is cleared when the track receives MIDI clips
or its Idea owner is removed. Explicit ownership allows the first Apply to
reuse the sampler after reopening without replacing existing MIDI alternatives.

Tracks may contain an ordered `effects` array; the root may contain
`master_effects`. Both default to empty for existing version1 documents. Each
processor stores a stable UUID, enabled/bypass flag and tagged settings for
EQ, Reverb, Delay, Chorus, Compressor, Saturation, Distortion, Overdrive, Fuzz,
SuperThin, GuitarFocus, GuitarDenoise, PitchShift, StereoWidth, Limiter or Gain. Guitar settings include
tone and output/mix plus voice-specific tightness/presence/gate, bite,
bias/sag or cut/focus/resonance/edge.
Factory presets save as these ordinary parameter values; no preset name or
runtime DSP buffers are required to reproduce a saved setting. SuperThin
requires low_cut_hz < high_cut_hz. EQ stores
eight bands with filter type, frequency in Hz, gain in dB, Q and band enable.
GuitarFocus stores `low_cut_hz` (30–200), `body_hz` (150–700), `body_db`
(−9–3), `definition` (0–1), `input_trim_db` (−18–6) and `mix` (0–1).
It is an optional processor in the ordinary ordered chain; existing projects
are not assigned one automatically. Shoegaze Clarity saves its three effects
as normal settings, so the recipe is editable and reproducible without a
separate preset identifier. Replacing a rack changes only that track's effects.
GuitarDenoise stores `noise_floor_db` (−100–−25, default −70),
`reduction_db` (0–30, default 16), `sensitivity` (0.5–3, default 1),
`transient_protect` (0–1, default 0.8), `release_ms` (20–500, default 120),
`hum_hz` (exactly 0, 50 or 60, default 0) and `mix` (0–1, default 1).
Hum 0 disables the notch stage; 50 or 60 selects one narrow fundamental
notch. Higher harmonics are not automatically notched because they can
overlap guitar notes. These are ordinary optional effect settings;
older projects are not assigned GuitarDenoise automatically. FFT/overlap-add
buffers, per-bin gain history and automatic quiet-input noise estimates are
runtime state, not saved noise profiles. Adding Guitar Denoise first inserts
one processor without replacing the existing rack; selecting an existing one
does not duplicate it. Source clips, WAV bytes and master settings are retained.
PitchShift stores `quality` (`Quick`, `Live` or `Detail`, default `Live` when omitted),
`semitones` (−24–12, default −12), `cents` (−100–100, default 0),
`tone_preserve` (0–1, default 0.7), `transient_protect` (0–1, default 0.85),
`output_db` (−24–12, default 0) and `mix` (0–1, default 1). Its phase history,
spectral envelope and overlap buffers are runtime state. Quick uses 1280 frames,
Live uses 2304 frames, and Detail uses 4096 frames of algorithmic latency when
pitch is nonzero and mix is positive. Neutral pitch has no FFT latency;
output gain can still apply. Mix 0
and disabled effects preserve dry samples exactly. Quality/pitch topology
changes re-prime the stream rather than playing queued audio from the old
setting. Old projects do not receive this effect automatically. Add Clear
Octave before drive preserves the existing rack and source; the new settings
are ordinary editable effect values, without a special recipe identifier.
Quick analyzes 2048 frames with a centered 512-frame synthesis crop; Live
analyzes 4096 frames with the same crop; Detail uses full 4096-frame synthesis.
Parameter bounds, finite values, duplicate IDs within a chain and the limit of
24 processors per chain are validated before project save/render. DSP buffers,
delay history and compressor envelopes are runtime state and are not serialized.
Freeze caches remain pre-effect; effects are reapplied during playback/export.
Source signatures therefore exclude track/master effect settings.

Each track has a kind (`Audio`, `Midi`, or `Idea`), name, mute, solo, arm and
monitor flags, linear gain, pan in `[-1, 1]`, optional musical role, optional
VST3 assignment and clips. An idea track stores original recorded audio and a
user-supplied purpose such as humming, bass or rhythm. No generated material is
inserted into new projects.

Version 0.18.0 added three optional, serde-default track fields requiring
format version 2 when present. `external_drum_rack` stores `enabled` and bindings containing
`input_note`, `output_note`, `name` and pad `track_id`. `external_drum_pad`
stores `source_track` and `input_note`; `midi_input_note` limits live/captured
MIDI input to one pitch. All default to absent for older format 1 projects,
which current versions continue to load and save. Rack bindings
have unique input pitches and track UUIDs, pitches 0–127 and bounded nonempty
names; a pad cannot contain a nested rack. A deleted pad reference remains
saveable, while ownership/type/identity checks prevent rack operations from
editing an unrelated replacement track.

Version 0.19 adds serde-default `external_drum_rack.shared_instance` (false for
legacy documents) and optional `external_drum_legacy_plugin` recovery metadata.
Either new field in use requires format 3. New racks set shared mode and create
17 default voice lanes plus additional pitches used by source MIDI. The source
keeps its original clips, VST3 state and mixer/effects; it owns the only active
MT instance. Owned children are MIDI tracks without a plugin/native instrument.
Copied clips retain geometry/source offsets and provenance, with new clip UUIDs
and `source_clip` references. Pad taps do not create lanes or plugin instances.

Live playback assembles owned child patterns for the one parent instrument,
without rewriting archived source MIDI. Every lane uses its mapped drum voice;
raw note pitches edited in earlier versions remain serialized. Child mute/solo
determines sent MIDI, while the parent gain/pan/effects process the shared kit.
Configured format-4 audio owners process one MT output through their gain,
pan and effect chain before the shared parent chain. Unconfigured lane settings
remain recovery metadata. Rebuild explicitly
replaces lane patterns, honors locks/replacement guards and retains older
mixer/effect metadata. Per-pad genre tone presets are deferred.

Loading a valid legacy MT rack archives each proven owned child's exact plugin
reference/state, removes its active plugin, preserves edited clip IDs/timing,
locks and mixer/effect/cache metadata, and clears the old root cache. Replaced
independent tracks are not modified or adopted. Missing default lanes are added;
Auto-Freeze is disabled on the kit and owned lanes. Migration is atomic and
does not write the original file. Ordinary save/Undo retains archived metadata.

The parent render signature depends on its instrument, tempo/meter, owned lane
MIDI, binding mapping and child mute/solo. Archived parent clips and child audio
effects/faders do not affect that pre-effect signature unless the lane owns a
format-4 audio route. Each routed binding stores optional `audio_output`
(auxiliary bus 1–7) and zero-based `mixer_channel` (0–12). Both are required
together for an active route; bus and mixer ownership are unique. The subgroup
cache fingerprint includes routing and owner effects/gain/pan, since freeze
bakes that audio mix before parent effects/faders. Save As uses the same
project-aware signature after copying assets. Recording places takes on owned
lanes and retains source MIDI; arming parent and child is deduplicated, and the
captured batch is one Undo. Vendor mapping files and runtime SKIP/activation UI
state are not edited by this model. See [external drum pads](EXTERNAL_DRUM_PADS.md).

Clips contain their arrangement start, visible length, source offset and lock
flag. An audio clip points to a source WAV, retains the original source duration
in seconds and has a cached array of display peaks. That duration makes the
waveform cache map correctly after splitting or trimming. A MIDI clip has notes with pitch `0–127`, source-local start and duration
in beats, and velocity `0–1`.

Noctave tracks can also store an optional `string_layout` containing open-string
MIDI `tuning` pitches from lowest to highest and `max_fret`. A note can retain
optional `string_position` (`string`, zero-based from the lowest string, and
`fret`). Layouts allow 1–16 strings and 0–48 frets within MIDI pitch bounds.
Earlier projects omit both fields and remain readable. MIDI pitch remains the
playback source; fingering metadata does not create a second sequencer or change
velocity. Exported MIDI retains sounding pitches; standard MIDI does not carry
these project-specific string/fret annotations.

Splitting or trimming a clip changes its visible bounds and source offset.
An optional audio edit stores clip gain and fade endpoints in source seconds.
Edit **Clip Gain**, **Fade In**, and **Fade Out** in the Clip panel, or overlap
two clips on the same track and choose **Crossfade with Previous Clip** on the
second clip. The overlap uses complementary linear fades. A split inside a
fade retains its existing envelope on both pieces.
The original WAV and original MIDI note list remain intact. `effective_notes`
returns only notes in the visible interval, cropped and shifted into clip-local
coordinates. Duplication uses a new clip UUID while referencing the same source.
A clip lock prevents movement, trimming, splitting and deletion. Undo/redo uses
cloned project snapshots; media is immutable and therefore safe to reference
from multiple snapshots.

Save As keeps the active saved project portable. Earlier undo snapshots resolve
their media against the original session directory, whose immutable files are
preserved. Keep those files while working with undo history; only the current
saved project and its copied assets are needed when reopening the portable project.

An optional `source_clip` UUID links an interpreted MIDI clip to its original
Raw Idea clip. This is provenance rather than a playback dependency: removing
the source track does not invalidate the MIDI document, and source media stays
on disk.

Audio/idea tracks accept WAV clips; MIDI tracks accept MIDI clips. Moving a
clip checks track compatibility. Validation rejects duplicate identifiers,
non-finite numeric data, invalid meter/tempo/pan/gain, invalid notes and invalid
VST3 references before saving. BPM is between 20 and 400. Clip positions are
in beats; there are no warp markers or per-note expression.

`tempo_map` defaults to an empty list for earlier projects. Each point stores
`id`, `beat`, `bpm`, and outgoing `curve` (`Step` or `Linear`). Points have
finite, nonnegative, distinct, ascending beats. Base `bpm` applies before the
first point; the final point continues at its BPM. Linear curves interpolate
BPM in beat space. Beat/second conversion uses the analytic logarithmic
integral and its inverse, so seeks, loops and exports use the same timing.

Tempo edits through `set_bpm` and `set_tempo_map` preserve WAV duration and trimmed source position
in seconds. Audio clip starts and MIDI notes remain attached to the beat grid.
Audio plays at its source speed by default. To adapt a WAV to a new tempo,
right-click it and choose **Fit Audio to Tempo**, set a target length in beats,
and click **Fit and keep pitch**. This uses waveform-similarity overlap-add on
the visible source range and writes a derived WAV. The start position stays on
the beat grid. Time fitting supports 0.5× to 2× the original duration, from 40 ms
to two minutes. The source link supports repeated fits from the original
material and portable Save As. Undo restores the previous clip.
Use **Add Warp Marker** to pin a source time to a beat offset within the clip.
**Snap to Transient** moves the marker to a nearby attack in the original WAV.
Each interval between markers supports a 0.5× to 2× duration change. Saved
markers keep their source positions when a fitted clip is trimmed or fitted again.
For audio, `source_offset_beats` encodes source seconds at the base `bpm`, not
the local automated BPM. Trims and splits use elapsed musical time to advance
the source offset; moves and pastes preserve the visible duration in seconds.

## Audio sources and portable saving

**Import Audio** accepts WAV and MP3. Imported MP3 is decoded into a float
WAV project asset with gapless trimming when the encoder provides delay and
padding metadata. The asset takes the same playback, effects, editing and
Save As paths as imported WAV. The decoder is [Symphonia](https://docs.rs/symphonia/0.5.5/).

WAV import reads mono/stereo integer PCM up to 32 bits or 32-bit float, retains
the source sample rate and duplicates mono into stereo playback frames. It
rejects unsupported layouts, incomplete frames and non-finite sample values.
The playback engine performs the required sample-rate conversion; display
peaks never substitute for source samples.

Import copies the file byte-for-byte into `assets/audio/<uuid>.wav` under the
active project directory. It uses `create_new`, so an existing file cannot be
overwritten. Each import has a distinct filename. Audio capture must likewise
write to a fresh filename before `add_recorded_audio` adds the finalized take.
Deleting a clip does not delete its media: the file may still be referenced by
another clip or by undo history.

Version 0.16.0 adds a manual residual audio take-placement correction. The
device-local `AudioSettings.recording_offset_ms` defaults to zero and accepts
finite values from −500 to +500 ms; it is not a project field. A recording batch
latches this setting before capture. After Stop, a positive offset places its
new audio clips earlier and a negative offset places them later. Conversion
uses elapsed seconds across the project tempo map. At song zero, the portion
that would precede the timeline is hidden through `source_offset_beats`, using
the base-BPM encoding described above; the playable visible length is reduced
accordingly. If the whole take would precede song zero, insertion fails while
retaining its WAV. Existing clips, WAV bytes and MIDI placement remain unchanged.
Device/backend, channel mapping, sample rate, device buffer, RAW or low-latency
mode changes reset the correction. This is measured residual correction, not
an automatic use of the monitoring-latency estimate.

The device-local `AudioSettings.playback_buffer_periods` also defaults to zero:
Auto chooses two output packet quanta for WASAPI and eight periods for ASIO; explicit values 1–4
select render scheduling headroom. The queue target respects ring capacity and
the minimum 128-frame render block. Dry callback monitoring bypasses this queue;
live instruments and wet monitoring use it.
Since 0.21.4, WASAPI allocates the ring after stream negotiation and uses the
larger of the actual engine period and maximum endpoint packet as its quantum.
An ASIO-sized request no longer truncates the WASAPI playback reserve.
Queue occupancy/target, monitoring
route and graph latency diagnostics are runtime state, not project document
fields. See [Audio input](AUDIO_INPUT.md) for tradeoffs and manual calibration.

Version 0.17.0 adds device-local `AudioSettings.auto_low_latency_recording`,
defaulting to `false` when omitted. It is an opt-in live-engine preference,
not a project field, and can be changed without Apply or hardware stream
reinitialization. The application locks this preference during count-in,
capture and pending take finalization.

When enabled and any track is armed, the live engine temporarily bypasses
enabled PitchShift with positive mix and a non-neutral combined semitone/cents
interval, and enabled GuitarDenoise with positive mix. The policy spans every
track and the master, including unarmed backing tracks whose latency would
otherwise affect graph compensation. EQ, drive, reverb and other native
processors remain active according to their saved settings. Runtime bypass
entries use `(track_id, effect_id)`, with an absent track ID identifying the
master, because effect UUIDs are unique within each rack rather than globally.
The effective graph and actual bypass list are runtime state and are never
serialized into the project.

Saved effect enabled flags, UUIDs, parameters, rack order and Undo snapshots
are unchanged. Disarming every track or disabling the preference rebuilds the
effective graph from the latest saved settings, preserving manual edits made
while active. Transitions re-prime FFT/output state and guard per-source
monitor handoff; a brief monitoring gap remains possible. Pre-effect caches
for unarmed backing remain valid. Armed/monitored MIDI uses the existing live
instrument/cache policy below. Recording source samples are not printed
through the temporary track/master graph.

Offline export, analysis and measured mix/master candidate A/B use the full
saved racks even when the project contains armed tracks. Automatic recording
bypass does not alter hardware buffers, render headroom or residual placement
correction. External VST3 latency may still require compensation; this mode
does not establish a physical round-trip calibration or close the paused
AUDIO-001 investigation.

Recording Stop publishes a capture timestamp cutoff and keeps accepting delayed
callback samples captured at or before it. Finalization waits asynchronously
for the input clock to confirm the boundary, with a bounded two-second fallback
when the stream/worker does not do so. Finalized source samples do not depend on
monitoring interpolation, render headroom, or later manual placement metadata.

The normal `save` operation preserves relative audio paths, and converts
absolute paths located within the destination directory into relative paths.
The application must use `save_as(destination, original_project_directory)`
when moving a project to a new directory. This operation consolidates referenced
audio into destination assets, reuses shared copies for split/duplicated clips,
and returns the rebased project only after a successful document write. If a
source is missing, the save fails with the source path. Source assets are never
modified or removed. To transfer a project, copy its document **and** its asset
directory together.

## Atomic save and recovery

Saving writes a fresh temporary document beside the destination, flushes and
syncs it, preserves the previous document as `<project>.bak`, then renames the
temporary file into place. An unsuccessful write leaves the prior primary
document available. Recovery snapshots use `<project>.recovery` and the same
temporary-file procedure. The application controls when to write recovery
snapshots; this is separate from an explicit save.

`load` reads exactly the requested document and reports errors. The optional
`load_with_recovery` tries the primary, then recovery, then backup document and
returns the actual path loaded so the UI can report recovery explicitly. No
recovery silently overwrites the primary file. JSON documents are limited to
256 MiB. These operations protect against partial application writes; they do
not replace an operating-system or external backup.

## MIDI interchange and devices

MIDI import accepts standard metrical type 0/type 1 files. It preserves note
positions, duration, pitch and velocity, including sustain-pedal note length.
Unfinished notes are closed at track end and reported as a warning. Type 2
independent-song files and SMPTE timing require conversion to metrical type
0/type 1 first. The parser reports the source's initial tempo/meter and warns
about multiple tempo/meter events. Import into a session retains that session's
tempo and meter; importing notes does not automatically change playback speed.

MIDI export writes type 1 at 960 ticks per quarter note with project tempo automation
in the conductor track. Steps are exact; ramps use tempo events every 1/64 beat,
including endpoints. It also preserves
meter, track names and clip-visible notes at their arrangement positions.
Mute/solo are playback controls: export includes all MIDI arrangement tracks.
Velocity-zero notes are omitted. Note-offs precede note-ons at a shared tick.
An explicit `drums` role uses channel 10; melodic tracks use the other 15
channels. More than 15 melodic tracks produces a clear export error. Audio,
gain/pan, effects and plugin state require the project or rendered audio and
are not encoded as MIDI notes.

File interchange currently does **not** retain arbitrary controller automation,
program/bank changes, pitch bend, poly/channel pressure or automatic adoption of the source
tempo map into an existing session. A single imported source track's channels are combined as editable
notes. Preserve the original `.mid` file when those features matter.

Real MIDI input/output is available through `midir`. Device discovery returns
indices and names; connection errors request a refresh when a device disappears.
Input decodes note-on/off, control change, signed pitch bend and program change.
Its callback uses a bounded queue of 4096 events and counts dropped events
instead of blocking a device callback. The app drains the queue for monitoring
and capture. Output validates messages and sends all-notes-off when disconnected.

## External instruments

A `PluginRef` stores the VST3 bundle path, 32-digit hexadecimal class identifier,
display name, opaque byte state, and an ordered map of normalized parameter
overrides made after the last state snapshot. Parameter values must be finite
and within `[0,1]`. The overrides permit undo/redo and cache invalidation without
depending on a plugin's binary state layout. Multiple instrument classes may share a
bundle, so the class ID is needed alongside the path. Saving retains the state
bytes; the native plugin host supplies and restores those bytes. A project does
not bundle or redistribute a user's external plugin. Missing instruments need
an explicit UI error while audio assets and MIDI notes remain editable.

## Derived track renders

Version 0.9 adds serde-default `bass_generation`, `cache_settings`, per-track
`auto_freeze_allowed`, and section `locked`/`design` metadata. Section design
stores intent, ending, parent/variation and seed; parents must refer to existing
sections without cycles. Bass section/target references are pruned on deletion.
Legacy caches default to Persistent; new Auto-Freeze defaults off.

An optional `render_cache` holds a WAV path, visible rendered length in beats,
storage lifetime (Session/Persistent),
and a fingerprint of the original clips, plugin state/parameter overrides,
base tempo, tempo-map beats/BPM/curves and meter. Point IDs do not affect audio. Mix gain/pan, mute/solo and arm/monitor are omitted from the
fingerprint because they remain live controls. A changed fingerprint makes the
cached audio stale; the original editable material is retained. The fingerprint
is a cache key, not a cryptographic integrity check, and may change with future
application versions. Save As copies valid render WAVs alongside source assets
and updates their fingerprints after rebasing paths. Stale or missing derived
caches are discarded from the saved copy so they can be rendered again.

In the live engine, an armed or monitored frozen MIDI track temporarily uses
its original native/VST3 instrument so controller audition and new MIDI capture
remain available. The saved cache metadata, cache WAV and editable clips are
preserved; a still-valid cache can be used again after Arm/Monitor is disabled.
An unavailable original VST3 instrument may retain cached arrangement playback,
but cannot supply live input. This runtime decision does not change the cache
signature or serialized project. Offline analysis/export retain their existing
cache and quality rules, independently of Arm/Monitor flags.

## Local Raw Idea pitch analysis

`analyze_wave` estimates one pitched voice from actual samples. It creates a
cached mono signal at up to 8 kHz using a windowed-sinc low-pass resampler,
removes DC, normalizes analysis amplitude, gates quiet frames, and estimates
pitch with a YIN-family difference function and periodicity threshold. Median
filtering suppresses one-frame pitch jumps; a shorter RMS envelope refines
note boundaries. Original audio is never modified. Stereo cancellation is
detected and reported; the louder channel is used in that case.

The algorithm is an original limited implementation following
[de Cheveigné and Kawahara's YIN paper](https://doi.org/10.1121/1.1458024).
Results are monophonic pitch transcripts, with a mean periodicity confidence
and explicit warnings. Confidence is not a calibrated correctness probability.
Detected timing is preserved rather than snapped to a grid. A bass role folds
detected pitch classes by octaves into MIDI notes 28–55; other roles retain the
detected register. Noise or silence yields no invented notes. Percussion/beatbox
roles return a clear unsupported error because no calibrated drum classifier
exists. Chords, polyphonic separation and full harmony fusion are outside this
analyzer. Takes longer than 10 minutes require splitting before analysis.

## Calibrated rhythm evidence (0.10)

Serde-default `rhythm_settings` and `drum_calibration` are project state.
Optional `RawIdea.rhythm` is separate from pitched `IdeaAnalysis`: immutable
raw hits/bursts/features and PCM fingerprint, with editable corrections/count
and source-local lane/span locks. Source/target references are pruned on delete.
Save As rebases only current source signatures; PCM identity and stale evidence
are preserved. Bass settings add optional `reference_source` and strength;
legacy projects default to no humming reference and an empty calibration bank.
