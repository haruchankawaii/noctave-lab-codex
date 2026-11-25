# External VST3 instruments and effects

The application hosts installed **64-bit VST3 instruments** through the native `vst3-host` library. It loads the selected audio processor class, initializes it at the engine sample rate and block size, sends MIDI note events, and mixes the plugin's main audio output. This is native plugin processing; an installed file is not merely listed in the browser.

Version 0.28 adds a separate **VST3 audio-effect** wrapper. Effects receive actual
audio in track, bus/return or Master insert racks; they do not occupy instrument
slots. Native and VST3 inserts share the saved left-to-right rack order. See
[mixer routing](MIXER_ROUTING.md) for grouping, sends and sidechain controls.

No third-party instruments or sample libraries are bundled. Install a Windows x64 VST3 instrument with the vendor's installer, then scan the normal VST3 folder or a custom folder. Plugin factories with multiple audio processor classes produce separate entries identified by class ID. Project state stores the path, class ID and opaque component/controller state, so reopening the project can restore the instrument and its patch.

## Discovery

- Default Windows locations include `C:\Program Files\Common Files\VST3`, `CommonProgramFiles\VST3`, and `LOCALAPPDATA\Programs\Common\VST3`. A custom folder or a direct `.vst3` file/bundle is accepted.
- A validated `Contents/Resources/moduleinfo.json` (or its legacy location) is read without executing native plugin code.
- Older plugins without this metadata are inspected by a hidden child executable using `--vst3-probe PATH`. Each child has a 10-second timeout. Factory crashes and failed license checks are recorded as scan issues while the application continues.
- Scan traversal avoids duplicate directories and symlink cycles. Plugin bundles are treated as candidates and not recursively scanned for duplicate inner binaries.
- A failed scan is available as `PluginScanReport.issues`. Failed or timed-out plugin files are not advertised as successfully loaded instruments.
- Startup reuses the last scan. Use **Rescan VST3 plugins** in the Library to find
  newly installed plugins or to refresh the list after removal.

## Native processing and parameters

The 0.29 Instrument panel groups common controls, respects discrete steps and
read-only metadata, and keeps native display units separate from optional
normalized values. Its bypassable host note hold and native Reverb shortcut
provide explicit alternatives to preset-dependent vendor controls. See
[instrument controls](INSTRUMENT_CONTROLS.md) for the BBC measurements and
sample-accurate note-off behavior.

`PluginInstrument` owns reusable per-bus audio buffers and note state on the render worker. Each instrument initializes its controller and native window on a separate control-owner thread. DSP runs on the render worker with serialized access to the native processor. The hardware audio callback consumes already-rendered audio and does not call VST3 code.

MIDI note-on/note-off events use sample offsets within the upcoming block and a quarter-note position. Stop/panic explicitly releases held notes and sustain. The host sets tempo, playing state, time signature and absolute project sample position. A small, documented local patch to upstream VST3 hosting makes seeks and loop wrap points visible to the plugin. Continuous device sample time remains monotonic.

The generic parameter editor reads the plugin's actual controller parameters, including their names, units, normalized values, read-only flags, automation support and discrete step count. Display strings come from the plugin itself. Values are normalized from 0 to 1; units such as Hz or dB are formatted by the plugin, since their conversion is private to its controller. MIDI CC and 14-bit pitch bend are forwarded through the plugin's MIDI mapping.

On Windows, the native editor opens in its own window, allowing access to the instrument's preset browser and custom controls. Its control-owner thread creates, pumps and closes the window. Message dispatch runs outside the processor mutex: a synchronous vendor paint/timer callback must not monopolize the render worker. Normal title-bar close requests detach the VST3 view before destroying its parent. Closing the app or removing the instrument also closes the editor. The audio device callback never acquires the plugin mutex.

Drag a browser instrument onto a MIDI header/lane, or drop it into empty arrangement space to create a new MIDI track. Double-clicking its row also loads it. The render worker acknowledges a successfully initialized instrument before the app requests its native editor, avoiding an editor-open request racing plugin initialization. The selected track is armed and audible from piano/keyboard/controller input while transport is stopped. Instruments without an editor still expose the generic controls.

Saving plugin state calls the actual VST3 component/controller state interfaces. Restoring the state first releases held notes, restores the state, and refreshes bus buffer layout. Latency and tail values are exposed to the engine through `latency_samples()` and `tail_samples()`.

## Instrument multi-output

Choose the output for each sound in the instrument's native mixer. Then open
**Instrument → Instrument Outputs** and assign each mono/stereo auxiliary output
to a Mixer bus. Use **Create Mixer Bus…** to give that output its own fader,
inserts, pan, mute and solo. The main output still uses the instrument track.
One MIDI track and one VST3 instance drive all of its assigned outputs. The
bindings are saved with the project, and terminal buses are included in stem
export.

Right-click the instrument track and choose **Freeze Track**, or use the button
in the Instrument panel. The render worker writes the main and assigned outputs
to a Float32 cache before the track and Mixer inserts and faders. The track is
disarmed after a successful Freeze so the native sampler can release its RAM.
The remaining mixer controls and routing stay live. **Unfreeze Track** reloads
the saved MIDI instrument and preset. Whole-track Freeze can be reopened and
carried to another project folder via **Save As**.

## Audio-effect insert hosting (0.28)

Scan results distinguish instrument classes from `Fx` classes using the VST3
category metadata. The browser lists effects in **VST3 Effects**. Drag an effect
onto a track, bus/return, Master or an insert rack; double-click adds it to the
selected rack. The selected effect exposes its actual controller parameters
and **Open plugin editor**, independently of the track instrument's controls.
Native effects remain available without an external plugin.

`PluginEffect` supplies a mono/stereo main input and consumes a mono/stereo main
output. Mono input receives the left/right average; mono output is duplicated
to stereo. The wrapper supports one mono/stereo auxiliary input, explicitly
activated for a sidechain. Disconnected auxiliary input is zeroed, and detector
audio is never implicitly copied into the main mix. Layouts requiring surround,
multiple active auxiliary inputs or additional active outputs are rejected.
The instrument wrapper remains output-only.

Insert loading/restoring and native resource lifetime use a control-owner thread.
Live loading passes dry audio through the affected insert until ready; other
rack entries continue processing. A failed live insert is bypassed with a
message. Offline rendering instead fails if an enabled insert cannot load or
process, preserving the existing destination. Native DLL execution still occurs
inside the DAW process. A plugin stall/crash is not contained by the loader thread.

The project saves each insert's stable ID, path, class ID, opaque component/
controller state, normalized parameter values and bypass state. Editor/state
queries are asynchronous and results are checked against the current project,
effect and instance. Existing instance IDs survive ordinary rack updates and
same-rack reordering. A seek resets processing history on its owner without
restoring a factory preset. Select **Automate Parameter…** on a VST3 insert to
keyframe a supported parameter at the playhead. Track lanes are editable in
Arrange. Bus and Master points are editable from their Mixer channel automation
menu. Automation uses normalized values and the plugin's reported parameter IDs.

The Guitar tone library saves VST3 inserts with their captured settings and rack
order. Recall a saved rack in another session on the same computer while the
required plug-ins are installed.

Mixer routing aligns insert latency along main outputs and sends, including the
insert-prefix delay before a sidechain target. Compensation is bounded to two
seconds and 64 MiB of delay storage. There are at most 32 VST3 inserts per project
and 24 total native/VST3 inserts per rack. The effect implementation is separate
from the open BBC multi-instance issue; these routing changes do not close it.

## BBC Symphony Orchestra offline rendering (0.21)

Fresh BBC Piano instances load sample content asynchronously in real-time
mode. A fast export could finish before the first notes sounded. Export,
Freeze and mix analysis now switch audible, uncached BBC instances to the
supported VST3 Offline mode before MIDI processing, on their native owner
thread. Buffers and latency/tail metadata refresh before rendering. Live
playback and other instruments keep their existing mode; no fixed wait or
extra instrument instance is added. A triggered BBC source that remains silent
fails before replacing an existing export/cache. Installed licensed content
is still required; no samples or licenses are bundled.

## MT-PowerDrumKit external pads

Version 0.20.0 recognizes the installed MT processor class
`E79A02246D7767B26A4FFB0690BFCFC8` and offers **Instrument → Create drum MIDI
lanes**. All pads and editable voice sublanes share the original track's one
MT instance. Sublanes contain MIDI without their own instrument/sample engine;
pad taps never add tracks or reload MT. **Edit MIDI lane** opens one drum row.
The original source MIDI/state stays saved; lane patterns are assembled into
the parent's playback MIDI. The parent processes all audio outputs once per
block. Configured auxiliary owners process their output through sublane effects,
gain and pan before the kit's parent effects/faders. Up to seven dedicated
owners use MT's eight stereo outputs; remaining voices feed Out 1. Articulations
sharing an MT mixer strip use one owner chain. Old settings remain archived
until routing is enabled. Voices retain MT's internal hi-hat/cymbal choke state.

The MT free instance used here requires **SKIP** on its donation screen before
audio starts. Use **Open MT kit** once for the shared live instance; every pad
uses that same initialized kit. Reload and offline rendering can create fresh
instances, so initializing the live editor does not establish initialized
offline audio. Auto-Freeze is disabled by default for this kit to keep the live
instance ready. A triggered MT instance that
produces no source audio causes a clear render/analysis error rather than a
silent successful file. The DAW manages MT output selectors while sublane
audio routing is active; custom MIDI-to-piece mapping still needs the matching
MT mixer-strip selection. See [external drum pads](EXTERNAL_DRUM_PADS.md).

The control-owner Windows thread initializes OLE before loading vendor code.
This resolved the installed MT native editor's initialization crash. The host
explicitly activates its selected primary event input and audio output buses
before processing. MT load, 2,295 parameters, a 704-byte opaque state round trip
and editor opening were verified; the audio probe before SKIP remained silent.
No audible MT or free-plugin offline-render claim follows from those checks.

Format-2 racks created by 0.18 migrate in memory on load. Edited MIDI remains
stored and each valid owned old pad's exact plugin reference/state is archived
in `external_drum_legacy_plugin`, never loaded as an active child instrument.
The source file is unchanged until Save writes format 3. The per-pad architecture
caused excessive RAM/underruns in the user's session; the single-instance change
addresses that cause, without claiming a measured device RAM/underrun result.

## Noctave string roll

Noctave is identified by the actual processor class ID, rather than a substring
in a vendor/display name. The verified Bass v0.1.2 default is five strings
`[23, 28, 33, 38, 43]` (B0/E1/A1/D2/G2); Guitar v0.1.4 uses seven strings
`[31, 38, 43, 48, 53, 57, 62]` (Drop G). Both have 24 frets. Captured native
state supplies tuning through the versioned `bass-session-v1` or `performance-v1`
field; unknown or malformed state retains a known profile or editor layout.

The DAW string roll edits the existing MIDI notes. It resolves playable
string/fret positions without discarding out-of-range notes, retains explicit
fingerings, and offers piano roll for notes without a playable position. MIDI
controller highlights, recording previews and playhead use the same engine
events as piano roll. No second playback loop is created.

The inspected Noctave MIDI protocol accepts sounding pitch and automatically
allocates a voice/string. It exposes no verified MIDI channel or keyswitch for
forcing a physical string. Project string/fret metadata preserves editing
intent, but does not force the plugin's automatic DSP string choice. Custom
articulations, bends and direct native-session editing need a defined plugin
protocol before the host can synchronize them safely.

## Current limits

- General instruments use their main active output bus and duplicate mono to stereo. Shared MT kits sum each output once and support configured sublane audio FX without creating another instrument.
- Instruments use the output-only wrapper. Audio effects use the separate mono/stereo insert wrapper, with one optional mono/stereo sidechain input. Standard mono/stereo instrument outputs can feed Mixer buses. MIDI output routing, MIDI-effect chains and multichannel surround remain outside this host path.
- DSP currently runs in the application process. Scan crashes are contained in child processes; a native plugin crash during playback can still terminate the app. Full plugin process isolation requires audio IPC and the same absolute-position patch in the helper protocol.
- Native editors use each vendor's window/UI implementation. Dexed and Vital attach/pump/detach/reopen passed on this Windows machine, but this does not certify every vendor UI, all interactions, or other platforms. The generic parameter editor remains available when a plugin has no editor or native attachment fails.
- Musical position comes from the integrated project tempo map, independently of the elapsed sample clock. Tempo updates at render-block boundaries, and blocks split at authored tempo points. Cycle-range flags and MPE are not implemented. Sequencer events have stable note IDs within clip geometry; live notes use a separate ID range so edits can reconcile timeline voices without discarding audition input.
- Presets and third-party sample paths remain managed by each instrument. A plugin may require its vendor installer, activation or content installation before it can produce sound.

## Verification

The Noctave Bass editor regression was reproduced with the installed v0.1.2
binary. In the previous host, one editor-service batch took **4,267 ms** while
the render worker was responsible for replenishing the audio queue. The same
96,000-frame DSP stage produced a peak of 0.134097 with the editor closed or
open: the silence was caused by missed delivery deadlines, rather than a
missing instrument or a gain adjustment. The revised host moves editor
dispatch to the control owner, bounds each message batch, polls parameter/state
replies without waiting on the render worker, and registers that worker with
Windows MMCSS `Pro Audio`. Registration failure falls back to normal scheduling.
Initialization, explicit state restore and a vendor call holding the processor
lock can still cause transient latency; a hung/crashed native DLL is not fully
isolated by this threading change.

With the revised host, a real WASAPI test at 48 kHz (actual 480-frame callbacks)
ran five-second closed/open/closed stages. Output remained audible in all three;
steady-state underruns were **1 / 0 / 1**, with 7 transient underruns during the
initial editor attachment. Each stage completed five parameter queries and
three state snapshots while audio continued. These are measured results on the
development machine, not a zero-dropout guarantee for all hardware or loads.
The repeatable probe is `examples/vst3_editor_profile.rs`, including its
audio-device mode.

Noctave Bass and Guitar also passed actual offline MIDI/DSP, queued parameter
edit, and original state restore. Bass exposed 2,144 parameters and a 5,791-byte
state; Guitar exposed 2,124 parameters and a 6,404-byte state. The smoke check
processes a block after setting a parameter: an active NIH-plug instrument
publishes that queued value at the DSP boundary, before controller readback.

The installed-instrument tests require `DAW_TEST_VST3`. Run each case in its own executable invocation, for example `cargo test --lib --all-features audio::tests::stopping_playback_releases_notes_without_a_volume_spike -- --ignored --exact --test-threads=1`. The live test checks stopped-transport sound, Note Off, native editor and shutdown; the state test checks a representative parameter and undo. Two additional cases check low-volume/expression stop and repeated notes during clip edits. All four cases passed separately on Dexed and Vital for revision 0.2.1.

A combined Vital test process aborted while opening its editor after another test had loaded/disposed that DLL on a different control thread. Windows reported `FAST_FAIL_FATAL_APP_EXIT`; this does not prove stack-buffer corruption. The underlying cause has not been symbolically resolved. Fresh-process cases and the normal native-app workflow with a Vital editor plus live MIDI take passed. These scopes do not certify arbitrary vendor-editor lifecycle/reconfiguration.

`--vst3-smoke PATH` runs an offline native-DSP check without opening an audio device or an editor. The check loads the actual VST3 class, sends an offset note-on and note-off, renders approximately one second, verifies nonzero audio, edits a real automatable parameter, then restores and checks the saved state. Use it in a separate executable invocation so a native plugin failure does not affect an existing session.

The local dependency patch also has a regression test for absolute sample position, musical bar position in 7/8, and continuous-clock preservation across a seek. See [the patch record](../vendor/vst3-host/PATCHES.md).

Verified on this Windows machine with the installed Dexed and Vital VST3s: both rendered 48,128 frames at 48 kHz with nonzero output (peaks approximately 0.132 and 0.359). The check enumerated 2,238 Dexed and 2,855 Vital parameters and restored their real state blobs (6,156 and 174,937 bytes) after an actual parameter edit. This verifies these two installed instruments; it is not a compatibility claim for every VST3.

Both instruments also passed hidden native-editor attach, message pump, detach, reattach and close tests without an audio device or a visible host window. A full scan after the controller-migration metadata correction found 23 audio classes in the installed folders; the x86-only Bertom Denoiser was correctly skipped by this x64 host. Cold initialization of another vendor plugin previously hit the bounded 10-second probe timeout and was reported as a skip; a later scan completed successfully.

The installed Spitfire BBC Symphony Orchestra and LABS also passed actual plugin load, parameter enumeration, state capture and restore after the metadata correction. They exposed 2,126 and 2,134 parameters respectively. These additional checks did not assert audible output, since their selected content/preset is managed by the vendor instrument.

An additional BBC check on 0.3.0 used an unopened instance without selected
content. Its 320-byte state contained JUCE `<empty/>` and bypass metadata,
without the edited Expression value. Reapplying that empty state retained
Expression 0.863 in the existing instance; a fresh instance read back 1.
Controller/DSP on one SDK thread and the new controller-owner split produced
the same result. This probe therefore does not verify BBC Expression
persistence across fresh instances or describe the state of a fully loaded
preset. Its factory preset was silent in this offline check; no new audible
BBC claim is made without its selected content loaded.

Primary implementation references: [vst3-host 0.9.0 API](https://docs.rs/vst3-host/0.9.0/vst3_host/), [upstream source and platform limits](https://github.com/HelgeSverre/rust-vst3-host), and [Steinberg VST3 SDK](https://github.com/steinbergmedia/vst3sdk).
