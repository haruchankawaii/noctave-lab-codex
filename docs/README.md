# Dokumentasi `noctave-lab-gemini`

Dokumentasi ini disalin dari `noctave_lab/docs` dan diperbarui agar mencerminkan status aktual kode **`noctave-lab-gemini`** (`c:\Users\Fara Daud Ibra\Desktop\test`).

## Ringkasan Posisi & Tahap Proyek

- **Posisi saat ini:** Engine backend **Fase 1–24 dari `noctave_lab` v0.30.0** terintegrasi penuh dengan antarmuka **Sky Blue UI** (`src/views/*`, `src/theme.rs`, `src/widgets.rs`, `src/phosphor.rs`, `src/phosphor_codepoints.rs`).
- **Status UI & Kualitas:** Seluruh audit gap antarmuka telah diselesaikan: **0 varian `UiAction` yatim**, bahasa UI **100% Inggris**, meter Mixing jujur, lane Tempo Automation interaktif, sidechain routing UI, status count-in & low-latency recording, shortcut keyboard/clipboard penuh, dan spesifikasi baru [Sky Blue UI](SKY_UI.md).
- **Verifikasi aktual repo ini:**
  - `cargo clippy --all-targets --all-features -- -D warnings`: **0 warning, 0 error**
  - `cargo test --lib -- --test-threads=4`: **737 passed, 0 failed, 21 ignored** (termasuk 5 unit test headless UI di `src/views/mod.rs`)
  - `cargo test --bin noctave-lab -- --test-threads=4`: **147 passed, 0 failed, 9 ignored**
  - **Total tes aktif lulus:** **884 passed, 0 failed** (**30 ignored**)

## Issue Upstream yang Masih Terbuka

- **AUDIO-001** (pemisahan input mic/gitar DS-ORCA), **`AUDIO-002`** ([BBC multi-instance](issues/AUDIO-002_BBC_MULTI_INSTANCE.md)), dan **`MIDI-001`** ([akurasi transkripsi audio-to-MIDI](issues/MIDI-001_AUDIO_TO_MIDI_ACCURACY.md)) tetap berstatus **Open / Deferred**.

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
