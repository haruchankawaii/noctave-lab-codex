# Instrument controls — 0.29.0

The Instrument tab now separates common performance, space/stereo and tone
controls from advanced plug-in parameters. Native formatted values are shown
prominently; normalized 0–1 values and parameter IDs are optional. Declared
discrete controls use their actual steps, read-only controls stay disabled,
and search reaches the entire list. Pending edits show **Applying…** until
the plug-in reports its formatted value, without increasing the existing
background parameter polling rate.

The complete body scrolls below a compact header. Main controls remain usable
on short panes; thousands of advanced MIDI/CC slots are virtualized. Group and
individual resets use the plug-in's declared defaults, which may differ from
the selected preset's original values. Sound edits invalidate the source
Freeze cache; changes to mixer effects retain the pre-mixer source.

Explicitly opened Instrument and Effects editors remain visible on laptop
viewports below 650 logical pixels. The layout was checked at desktop and
1024×640 logical sizes, including access by scrolling.

![Instrument controls on a laptop](design/native-instrument-laptop-v0290.png)

## Why BBC sliders can change without changing a sound

A writable VST3 parameter is not a promise that every preset, edition and
articulation uses it. BBC exposes 2,126 parameters in the installed Discover
version: 46 named controls and 2,080 generic MIDI/CC slots. The panel puts
the latter and microphone controls in Advanced.

The vendor describes Release as a release-trigger control for Long techniques,
Tightness as a short-sample attack adjustment, and Vibrato as applicable only
where recorded material supports it. See the
[BBC user manual](https://support.spitfireaudio.com/en/articles/16390288-bbc-symphony-orchestra-core-user-manual).
Piano intensity also depends on note velocity and its selected dynamics mode;
moving a dynamics knob during a fixed piano note need not change its sound.
See [BBC Piano dynamics](https://support.spitfireaudio.com/en/articles/11815604-dynamics-in-bbc-symphony-orchestra-piano).

Actual installed-preset offline tests confirmed that Piano Release at 0 and 1
produced identical audio despite distinct values in the native saved state.
The same control changed the release of Violins I Long and Flutes Long. These
are tests of the named presets and conditions, not a blanket unsupported flag
for every articulation. The UI retains native controls and explains their
scope instead of disabling a potentially valid setting from a stale preset
name.

The complete audit rendered 285 cases: both extremes of all 46 named controls
on three presets, two repeat baselines per preset, and three piano pedal
probes. All readbacks matched their requested values and repeated baselines
were sample-identical. Seven named controls changed the fixed piano probe;
eight changed each Long strings/flute probe. All 28 microphone controls were
audio-identical in these installed Discover presets. This is evidence about
these presets, not an assertion that microphone controls never work in other
editions. Pedal Volume made a small measurable difference when CC64 was
actually used; a note-only test would miss it. Global gain/pan/tuning and
Stereo Flip responded, so the parameter connection itself was working.

## DAW alternatives

**DAW note hold** adds 0–5,000 ms after a key's ordinary note-off. Enable its
checkbox and try 1,500 ms for piano. The host delays the actual note-off sent
to the sampler; original MIDI geometry and the plug-in's own Release remain
unchanged. This keeps an existing sampler voice alive, rather than applying
an envelope to output that has already become silent. A naturally exhausted
sample cannot be reconstructed by this control.

Unchecking it bypasses the delay and preserves the chosen duration. Pending
tails are released immediately; still-held keys are not cut. Repeated pitches
release the old delayed tail before the next attack. Stop, seek, panic and
preset restoration clear pending events. Live keyboard audition with stopped
transport uses an independent processed-frame clock. Clip edits cancel only
the affected identified voices.
Changing an enabled duration retimes pending tails from their original key
release; shortening an overdue tail releases it at the next processing block.

The same setting is used by playback, offline render, Freeze and export.
Render tails include the extra hold before the vendor/effect release, subject
to the existing 30-second total-tail ceiling. Enabling a positive hold requires
project format 6; older applications reject that format instead of silently
playing different note lengths. Disabled or zero-duration hold preserves the
legacy source-cache fingerprint. Changing a value while both old and new
settings are bypassed retains a valid cache.

**Add DAW reverb** opens the existing native Reverb effect, with wet mix and
bypass independent of the vendor's Reverb parameter. An existing Reverb is
reused, including a bypassed one; repeated clicks do not add duplicates.
Track gain and pan remain available in the Mixer.

## Reproduce the audio checks

Two examples create private evidence without an audio device or editor:

```powershell
. .\scripts\asio-build-env.ps1
cargo build --offline --all-features --example bbc_parameter_audit --example bbc_host_release_check
$bbcModule = 'C:\Program Files\Common Files\VST3\BBC Symphony Orchestra (64 Bit).vst3'
$bbcNks = 'C:\path\to\Spitfire Audio - BBC Symphony Orchestra\NKS'
& .\target\debug\examples\bbc_parameter_audit.exe $bbcModule $bbcNks .validation/new-bbc-audit --all-named
& .\target\debug\examples\bbc_host_release_check.exe $bbcModule .validation/new-bbc-audit/piano/baseline-a.state.bin .validation/new-host-hold-check
```

Use new output directories and an installed, accessible BBC library. The audit
inventories all parameters, renders extrema for all writable named controls
on Piano, Violins I and Flutes, and separately tests Piano Pedal Volume with
CC64. Generic MIDI/CC slots are inventoried rather than all rendered. Each
case restores a complete native snapshot, including JUCE's wrapper Bypass
state, so one case cannot leave the following case bypassed. Original NKS
and module hashes are checked.

Readback and saved-state acceptance are recorded separately from audio
differences. One fixed-velocity note does not establish behavior across every
articulation, velocity, pedal gesture or live process mode. Extreme-value
audits may intentionally mute a source or raise its level. No audit audio is
sent to hardware. Raw vendor state and audio remain local.

The host regression compares 1,500 ms hold with a genuinely later MIDI
note-off, compares bypass during a tail with an earlier physical note-off,
and repeats the timing check with a stopped transport clock. A second
regression uses the actual renderer with 5,000 ms hold, verifies the extended
export tail, saves/reopens a persistent Freeze and checks Draft float/PCM
exports against the cache. These tests keep one BBC instance at a time.
They do not close [AUDIO-002](issues/AUDIO-002_BBC_MULTI_INSTANCE.md).

The real-piano hold, bypass and stopped-audition comparisons were
sample-identical to their corresponding physical note-off references. The
renderer retained the full 8.5-second cache for a 1.5-second clip plus
5-second hold and sampler tail; reopened Freeze and float/PCM exports
preserved the audible tail. Host regression outputs were finite and below
full scale. The separate extrema audit deliberately includes extreme gain
settings: one violin case exceeded full scale in its float capture, and
these audit files are not listening masters.

Validation for this change: the serial all-target/all-feature suite passed
1,230 tests (39 opt-in tests ignored). Final duration-edit and Instrument UI
checks passed 12 and 11 tests respectively, including the later laptop and
generic-instrument guidance refinements. Clippy passed across all targets
and features with warnings denied. The installed-BBC comparisons above are
additional opt-in offline checks, separate from those suite counts.
