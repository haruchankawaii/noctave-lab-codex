# Master Assistant, Auto Master and offline export

Open **Mix → Master Assistant & Auto Master**. Choose a representative range,
review a target with **Analyze target**, or compare all four with **Generate
four masters**. Dynamic, Balanced, Loud and Aggressive use −18, −14, −11 and
−8 LUFS as starting-point intents. These are selectable starting points, not
platform delivery specifications. Peak margin and dynamics can prevent a
candidate from reaching its loudness intent.

The worker measures the stereo mix after the saved master rack at 48 kHz.
It conditionally proposes a modest corrective EQ, gentle compression, optional
saturation, narrowing of excessive side level, output drive and sample-peak
limiting. Existing effects keep their IDs, order and input drive. New editable
effects are appended. Each complete proposal is actually rendered and measured;
estimated intersample overshoot can trigger a final attenuation and second render.
No processing is manufactured for silence or an insufficient loudness block.

The peak estimate uses the four-phase interpolation FIR published in
[ITU-R BS.1770-5, Annex 2](https://www.itu.int/rec/R-REC-BS.1770-5-202311-I/en).
It retains sample peak as a floor and drains interpolation history. This is
an uncertified estimate. The native limiter itself bounds samples, not true
peaks. Reports also show gated integrated loudness, crest, stereo correlation
and side energy. Coarse spectral bins support a listening hypothesis; they
cannot establish the correct tonal balance for a song. Scores weight peak,
loudness intent and crest; they do not prove subjective translation.

Lock gain, EQ, compression, saturation, stereo or limiter separately. Existing
master Mix Assistant locks are also respected. **A · Original** and **B** use
temporary playback graphs and restore the prior transport. Assistant checkboxes
choose the actual B chain and Apply selection. The displayed After measurements
describe the full proposal; a subset needs analysis after Apply to measure its
result. Auto Master B uses the entire chosen candidate. **Apply** creates one
Undo; **Reset applied** restores only the last master changes, keeping subsequent
track/clip/note edits. Reset refuses to overwrite later master controls or locks.
The selected range guides global mastering; it does not create section automation.

Analysis is limited to 120 seconds ending within the first 20 minutes. A report
becomes stale when its mix, range, settings, locks, plugin state or source/cache
metadata changes. Workers are cancellable. VST state is checked before analysis,
A/B and Apply. Reports and candidates remain transient until explicit Apply.

## Compare to a reference

Load a file or select an audio clip in **Reference Track** in Auto Mix or
Master Assistant. Choose **Compare at matched loudness**. Switch between **A ·
Mix** and **B · Reference** while the excerpt loops. The comparison uses the
timeline loop when set or the assistant's range, limited to the first 30
seconds available on both sides. A clip reference begins at its selected source
offset. The measured excerpts share one monitoring loudness in LUFS. Stop the
comparison to return to the previous transport position.

## Export

**Export → Export Selection** writes the loop range, the selected clip, or
the selected song section as a stereo WAV or FLAC. The range starts at file
time zero, with effect history from earlier in the arrangement. Turn on
**Include effect tail** to let the processors decay after the range ends.
The CLI equivalent is `--export PROJECT OUTPUT --range START_BEAT END_BEAT`.
Add `--tail` to include the decay.

In **File**, select **High quality** or **Draft**, then choose stereo WAV, track
stems or Noctave generated parts. Stereo WAV is PCM24. Stems are stereo float32
WAV to retain isolated headroom. All stems start at song zero, retain absolute
clip timing and include the arrangement's shared render tail. They contain
post-track effects/fader/pan, with master gain and master effects excluded.
Stems honor mute/solo. Summing them reconstructs the unmastered mix, subject to
instrument nondeterminism. Reapply master processing to that sum once.

With mixer routing, **stems are the terminal channels feeding Master**: direct
tracks, groups and effect returns. Grouped children are contained in their bus
stem, rather than exported again. The complete arrangement, shared bus inserts
and sidechain detectors run together in one pass. Each captured channel follows
its actual route delay compensation, so nonlinear shared compressors/saturation
and return tails stay intact. A detector-only track with output set to None is
not an extra stem. The version-2 manifest records `mixer_node` as Track or Bus;
its legacy `track` UUID field identifies that same mixer channel.

Generated-part export identifies Harmony, Bass, Rhythm and interpreted MIDI
tracks using saved generator provenance, which survives renaming. Each part
contains an isolated WAV and editable MIDI carrying the song's tempo/meter.
Muted generated alternatives are included. A part with no sound source exports
MIDI only. Older projects use a conservative name/role/source-evidence fallback;
unidentifiable legacy tracks remain available through normal stem/MIDI export.
Generated-part WAVs are isolated audition renders, not additive routed stems;
use the stem bundle when the original shared group/return processing is needed.

Choose the parent folder for stems/parts. A new UUID-named subfolder receives
the completed bundle and `manifest.json`, with source/clip IDs and processing
details. Existing folders are preserved. Failed/cancelled bundles remove their
owned staging files and are not published. Source WAVs and caches cannot be
chosen as a stereo export destination.

Draft renders at the delivery sample rate and can reuse current frozen caches.
HQ bypasses caches, renders the entire native/VST graph at twice the delivery
rate, and uses a centered 97-tap low-pass FIR to downsample without extra timeline
delay. The native drum resonators respond to the higher internal rate; HQ is
not a separate acoustic model or a guarantee of better plugin sound. Delivery
rates are 8–192 kHz. A cached MIDI track missing its original instrument needs
Draft or that instrument restored. Limiter/meter results can change with render
quality and sample rate; validate the final delivery WAV.

MT external drum kits in 0.20 export one shared parent track as the drum stem.
Its pattern comes from owned MIDI voice lanes; archived source MIDI and child
audio caches are not extra stems. Routed subgroup effects/gain/pan apply before
the parent gain/pan/effects, each once. Generated part MIDI uses the lane pattern
actually sent to the kit. Separate pad WAV stems remain unavailable; voices
share one instrument and MT's finite audio outputs. MT's free
donation screen can block a fresh offline instance, even after SKIP was pressed
in the live kit editor. Triggered MT source silence stops export/Freeze/analysis
with an initialization/mapping error and preserves the existing destination.
Draft can reuse a valid kit cache; its signature includes child MIDI,
mute/solo, configured audio routing and subgroup FX/gain/pan. Auto-Freeze is
disabled by default to retain the initialized live
kit. HQ always requires the original
instrument ready for offline processing. Actual free MT audio after SKIP and
offline initialization remain unverified. See [external drum pads](EXTERNAL_DRUM_PADS.md).

The desktop export menu reports plug-in state capture, rendering, FLAC
encoding and publication. The render and encoding run in a separate process.
**Cancel Active Export** stops that worker even during a stalled plug-in render
call. The editor publishes its staged result only after successful completion.
This isolation covers file export. Live playback and plug-in editors run in
the DAW process.

Right-click an audio clip and choose **Bounce Clip to Audio…** to print its
edits, inserts, fader and tails into a Float32 WAV on a new muted audio track.
Sidechain inputs drive the inserts during the bounce. The bounced track is
editable and can be unmuted to audition the result.

CLI equivalents default to HQ at 48 kHz:

```powershell
DAW-0.17.0.exe --export song.noctave output.wav
DAW-0.17.0.exe --export-stems song.noctave new-stem-folder --draft
DAW-0.17.0.exe --export-parts song.noctave new-part-folder --rate 44100
```

`cargo run --example mastering_fixture -- <new-directory>` creates reproducible
synthetic source audio, measured candidates, Draft/HQ WAVs, aligned stems and
a generated WAV/MIDI part. It verifies that source bytes and the input project
are unchanged; it is engineering evidence, not a listening assessment.
