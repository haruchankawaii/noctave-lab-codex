# Noctave Forge 1.2

Open **My rigs** to save a named sound, search, archive or restore it. Files live in %LOCALAPPDATA%/Noctave Lab/Forge Rigs. **Import** loads a .nforge file for auditioning. Save it under a new name to keep a local copy. Export embeds both IRs, any neural capture and the MIDI assignments. Only distribute content you can share. The original Save button still stores a scene.

**A/B** keeps the current rig as A and opens a copy as B. Edit it and switch back to compare. Reset A/B keeps the current side. Comparison memory lasts for this editor session. Save both tones separately for later use.

Under **Live → MIDI Learn**, select one of 32 targets, click Learn and move a control within 12 seconds. Use Assign to enter CC 0–119 directly. Assigning a used CC moves it from its previous target. Unassign clears one slot. Restore defaults restores the table below. Each rig has its own assignments. VST3 hosts must forward IMidiLearn for automatic capture and support IMidiMapping for CC control.

Rust guitar effect for Noctave Lab and Windows x64 VST3. The two builds share the editor, factory library and stereo processor. This is an audio insert. Use the clean signal of an electric guitar or the dry output of a guitar sampler.

## Playing

- Noctave Lab native — Effects → Guitar & Drive → Noctave Forge → Open Noctave Forge. The rack menu provides one starting point per genre. The editor contains the entire collection.
- VST3 — copy the complete Noctave Forge.vst3 folder to a VST3 search location and rescan. Mono DI and stereo inputs are supported. Use a stereo output to hear the full width. Avoid stacking both editions unless intentionally reamping twice.
- Start with Input at 0 dB and DI peaks around −12 dBFS. Clean picking should still be audible. If a quiet note cuts off, lower the Gate threshold and increase Release. Wet at 0% returns the input, Output controls the processed signal.
- Quick — drag knobs vertically, hold Shift for fine moves, double-click a knob to return to the factory setting or click its number to type. The amp's Gain follows the quick Gain control. Live, Studio and Ultra select 2×, 4× or 8× internal sampling in the nonlinear preamp and power section.
- Guitar DI — select a Strat phrase, palm mutes, chords or harmonics and click Audition. The six previews are independent of the project signal. For VST3, stop the transport and enable live processing on the track. Some hosts suspend silent inserts. The editor needs a local processor connection for previews, meters and loading files.
- Rig → Pedalboard — click a footswitch to bypass a pedal. Drag the body to swap the effect, amount and bypass. Before amp places the first N pedals before the two heads. For reverse ambience feeding fuzz, enable Pre reverb and choose Reverse in Studio.
- Rig → Guitar — dial in pickup colour, position, cable loading, palm control, harmonic lift, attack response and feedback. Drop Tune shifts down by up to 12 semitones. Pitch tracking and feedback work best on clear, single notes. Dense chords can smear. The pitch effect adds audible delay to the processed part.
- Rig → Input — click Learn input and play for four seconds, including loud attacks and a short quiet gap. Review the trim and gate estimate before clicking Apply. Use DI measures the selected audition recording. GR shows gain reduction from gating and peak protection.
- Amp — Blend selects between paths A and B. Morph moves the remaining balance towards B. Gain, cabinet, pan and mic settings differ per path. Tone and power controls are shared. Check Phase B in mono. Raise Blend to hear B.
- Amp → Neural — select Clean, Driven or Load .nam to replace the amp on path A. Auto skips the cabinet when the capture reports a full rig. Override the setting if the metadata is missing. Switch back to Forge to use the tube controls. Live can use a smaller variant when supplied. The two included captures run at 48 kHz. Other rates can add host-reported conversion latency. Supported files are at most 4 MiB, trained at 32–96 kHz, and must fit the supported nam-rs architecture and complexity limits. ConvNet is unsupported.
- Cab — drag the microphone horizontally to set placement across the cone and vertically to adjust distance. The stock list contains 15 recorded responses, 16 modelled cabinets and Direct. Source adds six recorded Greenback responses. Load IR imports a mono or stereo PCM or float WAV per path, up to 250 ms and 2 MiB at 8–384 kHz. Choose a flat mic to minimise additional coloration. A recorded response already includes its recording microphone.
- Studio — click the rack power buttons to bypass individual units. Select Free to use Time directly. Synced times use the transport tempo, falling back to Tempo when unavailable. Enhance shapes the guitar tone. Doubler Pro spaces multiple virtual takes across the stereo field. Check the result in mono.
- Match — click Capture rig to process the selected DI with the match curve disabled, or load a Source WAV. Load an isolated Reference WAV and click Match tone. Adjust Strength and the ten EQ bands. Use the same phrase and pickup for closer results. Matching spectral balance cannot recreate the dynamics of another amp.
- A recalls the base tone. B, C and D start with alternate clean, tight and lead settings. Save stores the current program and scene in the user library. Choose the scene then Saved to recall a custom program. Save again to replace that slot. Switching without saving discards unsaved edits. The active sound is also stored in the project.
- The Windows library lives under %LOCALAPPDATA%/Noctave Lab/forge-user-v1.json. Close other editors before updating saved settings in the same library.

## Live control

Enable MIDI in Live, select a channel or Omni, and route the controller to the effect. Noctave Lab sends the selected MIDI input to enabled Forge instances on tracks, buses and the master. No track arming is required. In other hosts, MIDI mapping depends on VST3 controller assignment support. Use values 0 and 127 for switches. The legacy VST3 mappings for CC 1 and 11 remain available with Live disabled.

| CC | Function |
|---|---|
| 1, 7, 11 | Morph, volume, wet |
| 20, 21, 22 | Scene selector, drop tune, feedback |
| 23 | +3 dB boost |
| 24–27 | Bypass pedals 1–4 |
| 28, 29 | Bypass Forge, space |
| 80–83 | Recall factory scenes A–D. Click an on-screen switch to recall a saved scene. |

## Contents

480 original recipes in 24 genres. Each bank starts with a hand-defined rig and develops 20 playing roles. The presets share a modular signal path. Factory output trims use two different DI fixtures. Check levels with your own pickup. Model names describe voicings. Custom IR and neural files travel with saved patches and projects. Only share captures you have permission to redistribute.

## Development

Run scripts/build-forge.ps1 from the repository root. Native builds use the library with default features disabled. The VST3 build includes its own HWND editor. Build the desktop binary separately with cargo build --release --bin noctave-lab.

Run cargo test --release --manifest-path plugins/noctave-forge/Cargo.toml --lib. The audit example accepts a mono 48 kHz 16-bit WAV and an output filename. It writes successive full-length stereo float32 renders in factory order. Allow 480 × frames × 8 bytes. Use a short fixture and a fresh output path.

The performance example reports callback timing, allocations and latency. The showcase example renders a stereo demo and individual WAV files. Set FORGE_CAPTURE to a writable PNG path when running the view test to save editor images. For the desktop integration tests set FORGE_BUNDLE to the complete bundle path, FORGE_DI to a 48 kHz mono 16-bit WAV file and FORGE_EDITOR_TEST to 1. Run cargo test --test forge -- --include-ignored --test-threads=1.

See [sources and licence notices](IR-SOURCES.md) for recording and model credits, edits and redistribution conditions. Ship those credits and all three bundled licence and notice files with the software. The hardware artwork is generated for Forge. The six excerpts play only on request.
