# Dokumentasi `noctave-lab-gemini`

Dokumentasi ini disalin dari `noctave_lab/docs` dan diperbarui agar mencerminkan status aktual kode **`noctave-lab-gemini`** (`c:\Users\Fara Daud Ibra\Desktop\test`).

## Ringkasan Posisi & Tahap Proyek

- **Posisi saat ini:** Engine backend **Fase 1–24 dari `noctave_lab` v0.30.0** terintegrasi penuh dengan antarmuka **Sky Blue UI** (`src/views/*`, `src/theme.rs`, `src/widgets.rs`, `src/phosphor.rs`, `src/phosphor_codepoints.rs`) serta penyelesaian seluruh fitur roadmap **`Slices 1–9`** (**17 efek native** termasuk `GuitarAmpCab` & `4x True-Peak` Limiter, **Parameter Automation**, **Live Per-Track/Bus Peak Telemetry**, **Clip/Section Auto-Freeze Granularity**, **Loopback Calibration**, **Reference Track + Match Strength**, encoder **24-bit FLAC**, **`Auto Modal`**, **`Structure Curves:`**, dan **`Counterpoint`** + turnaround drum fills).
- **Status UI & Kualitas:** Bahasa UI **100% Inggris**, **0 varian `UiAction` yatim**, `0` warning/error Clippy, meter Mixing berbasis telemetry live atomik dengan fallback jujur `—`, shortcut keyboard/clipboard penuh, dan spesifikasi terbaru [Sky Blue UI](SKY_UI.md).
- **Verifikasi aktual repo ini:**
  - `cargo clippy --all-targets --all-features -- -D warnings`: **0 warning, 0 error**
  - `cargo test --lib -- --test-threads=4`: **763 passed, 0 failed, 21 ignored** (termasuk **12** unit test headless UI di `src/views::tests`)
  - `cargo test --bin noctave-lab -- --test-threads=4`: **149 passed, 0 failed, 9 ignored**
  - **Total tes aktif lulus:** **912 passed, 0 failed** (**30 ignored**)

## Batas Terbuka / Deferred

- **Issue Upstream:** **`AUDIO-001`** (pemisahan input mic/gitar DS-ORCA), **`AUDIO-002`** ([BBC multi-instance](issues/AUDIO-002_BBC_MULTI_INSTANCE.md)), dan **`MIDI-001`** ([akurasi transkripsi audio-to-MIDI](issues/MIDI-001_AUDIO_TO_MIDI_ACCURACY.md)).
- **Sandbox & Hardware/Assets:** Hosting VST3 tetap in-process (out-of-process CLAP / plugin sandbox belum tersedia); **30** tes `ignored` memerlukan hardware audio Windows/loopback fisik, plugin VST3 terpasang, atau aset Python ML. Plan §56 early non-goals (Session View, elastic time-stretch/warping, vocal tuning, take comping, surround/Atmos, video, score editor, cloud/marketplace, non-Windows parity) tetap di luar cakupan.

## Peta Dokumen

- **Status, Desain Sky UI & Shortcut:**
  - [Sky Blue UI Design & Implementation Guide (`noctave-lab-gemini`)](SKY_UI.md)
  - [Status Implementasi & Audit `noctave-lab-gemini`](IMPLEMENTATION_STATUS.md)
  - [Panduan Penggunaan & Shortcut Aktual](SHORTCUTS.md)
  - [Rencana Desain Sky](design/DESIGN_PLAN.md) & [Revisi 02](design/REVISION_02.md)
- **Engine Audio, Plugin & Komposisi:**
  - [ASIO Build](ASIO_BUILD.md) · [Audio Input](AUDIO_INPUT.md) · [Mixer Routing](MIXER_ROUTING.md) · [Project Format](PROJECT_FORMAT.md)
  - [VST3](VST3.md) · [VST3 Multi-Instance](VST3_MULTI_INSTANCE.md) · [Instrument Controls](INSTRUMENT_CONTROLS.md)
  - [Noctave Synth](NATIVE_SYNTH.md) · [Noctave Drums](NATIVE_DRUMS.md) · [External Drum Pads](EXTERNAL_DRUM_PADS.md) · [Drum Research v2](DRUM_RESEARCH_v2.md)
  - [Audio Effects](AUDIO_EFFECTS.md) · [Guitar Effects](GUITAR_EFFECTS.md) · [Guitar Tuner](GUITAR_TUNER.md) · [Mix Assistant](MIX_ASSISTANT.md) · [BBC Auto Mix](BBC_ORCHESTRA_AUTO_MIX.md) · [Mastering & Export](MASTERING_EXPORT.md)
  - [Raw Ideas](RAW_IDEAS.md) · [Audio to MIDI](AUDIO_TO_MIDI.md) · [Panduan Humming](PANDUAN_HUMMING.md) · [Audio Separation](AUDIO_SEPARATION.md)
  - [Harmony](HARMONY.md) · [Chord Map](CHORD_MAP.md) · [Composition](COMPOSITION.md) · [Rhythm](RHYTHM.md) · [Graphics](GRAPHICS.md)
- **Issue Terbuka:**
  - [AUDIO-002: BBC Symphony Orchestra Multi-Instance](issues/AUDIO-002_BBC_MULTI_INSTANCE.md)
  - [MIDI-001: Audio-to-MIDI Accuracy](issues/MIDI-001_AUDIO_TO_MIDI_ACCURACY.md)
