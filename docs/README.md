# Dokumentasi `noctave-lab-gemini`

Dokumentasi ini disalin dari `noctave_lab/docs` dan diperbarui agar mencerminkan status aktual kode **`noctave-lab-gemini`** (`c:\Users\Fara Daud Ibra\Desktop\test`).

## Ringkasan Posisi & Tahap Proyek

- **Posisi saat ini:** Engine backend **Fase 1–24 dari `noctave_lab` v0.30.0** sudah lengkap di repo ini (**80 file backend identik** di `src/`), dipasangkan dengan **UI Sky Blue baru** di `src/views/*`, `src/theme.rs`, `src/widgets.rs`, `src/phosphor.rs`, dan `src/phosphor_codepoints.rs` (serta 4 file penghubung: `src/lib.rs`, `src/audio.rs`, `src/main.rs`, `src/ui.rs`).
- **Tahap pengembangan:** **Tahap Integrasi UI Baru (Sky UI Port Phase)** di atas backend 0.30.0 — aplikasi utama dapat dibangun dan dijalankan serta workflow inti Arrange, Piano Roll, Mixing, Instrument, dan Effects berfungsi, **tetapi belum mencapai parity UI penuh ataupun tahap release-hardening 0.30.0**.
- **Verifikasi aktual repo ini:**
  - `cargo test --lib -- --test-threads=4`: **732 passed, 0 failed, 21 ignored**
  - `cargo test --bin noctave-lab`: **147 passed, 0 failed, 9 ignored**
  - Unit test di `src/views/*.rs`: **0**
  - `cargo clippy --bin noctave-lab`: `lib` menghasilkan **216 warning** (`bin` tanpa warning); `cargo clippy --all-targets --all-features` **gagal kompilasi** (`E0061` di `src/humming_guide_ui.rs:53`)

## Gap & Kekurangan Utama yang Tercatat

1. **Build `--all-features` / `ui-screenshot` gagal kompilasi** (`prepare_library_search_screenshot("BBC")` vs definisi 0-argumen di `src/ui.rs:1780`).
2. **Belum ada test regresi UI (`0` tes di `src/views/*`)** serta **216 warning Clippy** pada target `lib` (+ *future-incompat* `f32: From<f64>`).
3. **Meter non-Master Mixing (`src/views/mixing.rs:903-909`) bersifat sintetis** (diskalakan dari peak Master), bukan telemetry per channel maupun tanda `—`.
4. **10 `UiAction` backend belum dipanggil UI** (`ImportSeparationResults`, `AddIdeaPreviewInstrument`, `AddExternalDrumPad`, `Panic`, `AnalyzeIdeaStack`, `ResetRhythmEdits`, `StopAutoMixPreview`, `StopMasterPreview`, `ApplyAutoMaster`, `ResetMaster`).
5. **Fitur/kontrol `noctave_lab` yang belum terporting ke `src/views/*`:** tombol tambah layer `+ Idea` dan *Harmony Fusion* (`AnalyzeIdeaStack`), **Tempo Automation Lane** & **Song Overview**, **MT-PowerDrumKit Timeline Pad Sublanes**, kontrol **Sidechain Routing**, status **count-in & low-latency recording**, shortcut clipboard (`Ctrl+C/X/V`, `Ctrl+D`, `Ctrl+E`, `Ctrl+A`, `Ctrl+O`, `Ctrl+N`, `Ctrl+K`, `R`, `Home`, `Esc`, `- / +` oktav — plus mismatch teks modal Help `"Z..M & Q..U"` vs mapping aktual `A..K`), koreksi timing audio clip, serta slider lanjutan `Song` dan kontrol stop/apply/reset `Auto-Mix`/`Master Assistant`.
6. **Issue upstream yang masih berstatus Open/Deferred:** `AUDIO-001`, `AUDIO-002`, dan `MIDI-001`.

## Peta Dokumen

- **Status, Audit & Roadmap:**
  - [Status Implementasi & Audit `noctave-lab-gemini`](IMPLEMENTATION_STATUS.md)
  - [Sky UI Native — Delta Implementasi & Revisi PDF](SKY_UI.md)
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
