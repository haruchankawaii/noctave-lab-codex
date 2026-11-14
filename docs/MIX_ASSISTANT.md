# Mix Assistant and Auto Mix

Mix Assistant (Phase 19) measures an existing mix and offers explained,
individually selectable corrections. Auto Mix (Phase 20) renders three starting
mixes—Natural, Punchy and Wide—and measures each result. Both use the actual
audio, native instruments, VST3 instruments and valid frozen sources through
the existing track/master effects. They preserve source WAV files, clips,
notes, instrument assignments and arrangement boundaries.

## Choose the evidence window

In Mix Assistant, choose a song section, enter **From bar** and **Length**, or
copy the current loop with **Use loop**. Editing the bars returns the selector
to **Custom range**. Beat-to-second conversion follows the project's tempo map.
The default range is 16 quarter-note beats from beat zero.

**Scope** controls which channels may receive Mix Assistant corrections: one
track or **All audible channels**. Measurements still include the audible
context and master; mute and solo are respected. A track scope cannot apply a
master correction or change another track. **Peak target** is sample-peak
headroom from −24 to −1 dBFS, default −6 dBFS. Gain recommendations only attenuate.

Auto Mix takes the Mix Assistant range and peak target, or the section selected
under **Analysis focus**. It always works on **all audible channels**, regardless
of Mix Assistant's single-track scope. A selected section changes the evidence
window, while applied mixer controls affect the whole song. There is no
section gain/pan automation or generated arrangement edit.

The range must be positive, no longer than **120 seconds**, and end within the
first **20 minutes**. Analysis supports projects with at most **128 tracks**.
Auto Mix accepts at most **eight intersecting sections**; shorten the range or
choose one section if there are more. These are render-work bounds, not musical
restrictions on the saved song.

## What the measurements mean

The app renders offline at **48 kHz**. Track evidence is measured after track
FX, fader and pan; master evidence follows the master FX and precedes the output
safety clamp. A sample peak above 0 dBFS is therefore visible. **Peak is sample
peak, not true peak**; intersample peaks are not estimated.

Projects with mixer routing measure the actual terminal channels feeding Master,
including group buses and effect returns. All sources and detector signals stay
active during the same render; grouped children are not counted a second time.
Bus UUIDs resolve to their saved channel names. Bus measurements and masking
are diagnostic; automatic bus corrections are not offered. Existing track locks
still govern direct-track proposals, and master proposals retain their own
locks. Routing edits and VST3 insert module metadata invalidate previous evidence.

- **RMS** covers the rendered measurement span, including silent arrangement
  gaps. **Active RMS** uses 100 ms windows above −65 dBFS and within 25 dB of the
  loudest window. A single sample cannot set this activity gate.
- **Integrated LUFS** uses stereo K weighting, overlapping complete 400 ms
  blocks at 100 ms steps, the −70 LUFS absolute gate and a −10 LU relative gate.
  This follows ITU-R BS.1770-5 Annex 1 at 48 kHz; it is not a certified EBU-mode
  meter. The analyzer omits LUFS at other sample rates. Silence, ranges shorter
  than one complete block, and material below the gate have no LUFS value.
- **Crest** is sample peak minus full-span RMS. **Correlation** highlights
  possible mono cancellation; panning does not repair source polarity.
  **Stereo width** is side energy divided by total mid/side energy.
- **Spectrum** uses eight coarse filter-bank bands: below 80 Hz, 80–200 Hz,
  200–500 Hz, 500–1200 Hz, 1.2–3 kHz, 3–6 kHz, 6–12 kHz and above 12 kHz.
  Its normalized display is not a calibrated FFT analyzer.
- **Possible masking** requires comparable, concurrent 100 ms band energy.
  It is a coarse overlap diagnostic, not proof of perceptual masking. Locks
  protect corrections without hiding the measured overlap.

Main-range measurements include only instrument/FX tails actually supplied by
the renderer, up to 30 seconds after the selected range. Unobserved tails are
not invented. Auto Mix section reports crop those same rendered callbacks to
each section intersection. Every section has its own fresh analysis filters
and loudness gate; K-filter history does not cross a section boundary. Section
LUFS can therefore differ from a slice of the full-range meter, especially for
short sections. The audio graph itself retains its actual rendered FX state.

## Review, locks and Apply

Use **Analyze mix**, inspect the track/master evidence and explanations, then
check the suggestions to keep. Corrections are conservative hypotheses:
headroom attenuation, a small subtractive EQ for overlap, optional gentle
compression for qualifying sustained material, and tentative placement of
qualifying narrow centered pairs. Existing effect settings remain intact;
new EQ/compression processors append to the track rack. Master attenuation
appends an output Gain after the existing master rack, preserving its input
drive. Full racks or invalid changes fail atomically.

Set **Mix locks** per track or master for **Gain**, **EQ**, **Compression** and
**Pan**. These categories are separate from clip locks. Both assistants honor
them during generation and recheck them before Apply. Changing controls,
locks, source/cache/plugin file metadata, range or tempo invalidates old
evidence. Auto Mix also checks section identity and design intent. Generate or
analyze again before previewing/applying a stale result.

**Original** and **Suggested** in Mix Assistant, or **A · Original** and
**B · Selected mix** in Auto Mix, audition temporary graphs for the measured
range. The project mixer is committed only by Apply. **Stop / bypass** restores
normal playback and its saved position/playing state. Audible A/B needs an
active audio engine; analysis, candidate generation and Apply work offline.

**Apply selected** or **Apply selected mix** commits the reviewed mixer changes
as **one Undo**. An Auto Mix candidate with no applicable changes does not
create an Undo checkpoint. Reanalyze or regenerate after Apply to refresh the
baseline.

**Reset applied**, available in the assistant panels, restores the last
assistant mixer changes as another single Undo while preserving clip/note
edits made afterward. It restores track gain, pan and effects plus master gain
and effects. If mixer controls or mix locks have changed since Apply, Reset
refuses to overwrite them and reports the reason in both panels; use Undo to
review the history. Reset state is session-only.

Background work is cancellable. Cancelled, superseded or stale jobs do not
publish over a newer result or commit partial changes. Cancelling candidate
generation keeps the current mix and previously available alternatives.

## The three Auto Mix starting points

- **Natural** keeps gain corrections and smaller subtractive EQ cuts. It does
  not add the proposed compression or pan changes.
- **Punchy** keeps gain/EQ corrections and qualifying 2:1 compression without
  makeup gain. Section energy informs a slow attack and release timing. If the
  measurements do not justify compression, none is added.
- **Wide** keeps gain/EQ corrections and gentle pan changes for suitable narrow,
  concurrent, unlocked pairs. Section energy informs placement depth. If no
  qualifying pair exists, current placement is kept.

Each candidate is built from the current project, rendered through the complete
DSP graph, then measured again. Reported output measurements and scores describe
that rendered candidate, not an estimated sum of corrections. If the first
render still exceeds headroom and master Gain is unlocked, Auto Mix can append
or refine one post-master trim, bounded to −24 dB total attenuation, and perform
another actual render. Refining an existing proposed trim uses the same rack
slot. Locks, rack
capacity and conservative attenuation bounds can leave a risk; the explanations
and score report it. Candidates may be identical when the evidence or locks
permit no style-specific correction.

## Scores and section intent

Scores run from 0 to 100 and are transparent engineering heuristics. They do
not predict musical taste or certify mix quality. The components are:

- **Headroom**: track/master sample-peak excess above the chosen target.
- **Masking**: measured concurrent band overlap, including protected pairs.
- **Dynamics**: master crest deviation from the baseline; Punchy uses a
  baseline-derived crest target bounded to 9–18 dB.
- **Phase**: negative track/master stereo correlation.
- **Intent**: changes to the relative active track levels; turning audible
  baseline material into silence gives zero intent and total score.

The total combines headroom at 35%, masking at 20%, and dynamics, phase and
intent at 15% each. When section evidence exists, the final components and
total blend **60% full-range score with 40% section score**. Section scores are
weighted by `0.5 + section energy`. Energy also informs style settings using
the duration-weighted mean of audible sections. These are limited context
rules, not a learned style model, reference-mix comparison or section optimizer.

Listen in stereo and mono before choosing a starting point. Live per-track
meters, true-peak metering, mastering targets, reference comparison, mix
automation, learned style models and iterative perceptual optimization remain
future work. Saved controls and transient analysis state are described in
[Project format](PROJECT_FORMAT.md).

## Reproduce the validation fixture

An original seven-part arrangement rendered through installed BBC Symphony
Orchestra Discover now exercises the actual Auto Mix workflow on musical audio.
It includes portable frozen MIDI projects, unchanged original/candidate WAVs,
independent measurements and explicitly labelled listening copies. See the
[BBC orchestral study](BBC_ORCHESTRA_AUTO_MIX.md) for reproduction and limits.
Natural uses six modest EQ cuts; Punchy and Wide legitimately produce identical
audio on this source. This study does not establish subjective superiority.

Run `cargo run --example auto_mix_fixture -- .validation/auto-mix` to create a
synthetic two-channel session, source WAV, three applied candidate sessions,
stereo exports and `measurements.json`. The tool checks that the source project
and original WAV remain identical. This fixture exercises concurrent overlap,
transient peaks and two section energy settings; it does not assess musical
taste or acoustic realism.

Native panel previews: [desktop](design/native-auto-mix-v0140.png) and
[laptop](design/native-auto-mix-laptop-v0140.png).
