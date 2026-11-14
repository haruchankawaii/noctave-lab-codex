# Status implementasi (`noctave-lab-gemini`)

## Status & Audit `noctave-lab-gemini` (Port Sky UI di atas Backend 0.30.0)

Repository ini (`noctave-lab-gemini`) memadukan **engine audio, DSP, VST3, dan modul komposisi dari `noctave_lab` v0.30.0** dengan **implementasi antarmuka Sky UI baru** di `src/views/*`, `src/theme.rs`, `src/widgets.rs`, `src/phosphor.rs`, dan `src/phosphor_codepoints.rs`.

### 1. Posisi Tahap Pengembangan Saat Ini

Mengacu pada kerangka [Design Plan](design/DESIGN_PLAN.md) dan baseline [Sky UI](SKY_UI.md):

- **Backend / Engine (Fase 1–24 `noctave_lab`):** **Sudah lengkap dan terbawa utuh.** Sebanyak **80 file backend** di `src/` identik byte-for-byte dengan `noctave_lab` (WASAPI/ASIO, hosting VST3, `Noctave Synth`, `Noctave Drums`, 16 efek native, Auto-Freeze/Cache, Raw Ideas, Harmony, Chord Map, Song/Accompaniment, Bass, Rhythm/Rapid Kick, Guitar Focus/Denoise, Pitch Shift, Mixer Routing, Mix/Auto-Mix/Master Assistant, Export, Separation, dan Transcription). Hanya **4 file penghubung** yang disesuaikan (`src/lib.rs`, `src/audio.rs`, `src/main.rs`, `src/ui.rs`).
- **Frontend UI (`src/views/*`):** Berada pada **Tahap Integrasi UI Baru (Sky UI Port Phase)** — menggantikan 34 modul `noctave_lab/src/ui/*.rs` dengan 12 modul UI bertema Sky Blue. Workflow utama DAW sudah berjalan dan dapat dikompilasi (`Arrange`, filter `Ideas`, console `Mixing`, panel `Instrument`, `Effects` stacked cards, `Harmony`/`Bass`/`Song`/`Rhythm` tab bawah, editor Piano Roll dengan draw/trim/marquee/arrow-keys, `Ctrl+scroll` zoom, `time signature` editable, drag-and-drop Library ke track, modal `Chord Map`/`Tuner`/`Export`/`Settings`/`Help`).
- **Yang belum dicapai:** **Parity fitur penuh UI `noctave_lab` 0.30.0** dan **tahap release-hardening** (test UI otomatis, kebersihan Clippy `-D warnings`, kompilasi `--all-features`, serta bundling `dist/`).

### 2. Hasil Verifikasi Aktual `noctave-lab-gemini`

| Pemeriksaan | Hasil Aktual | Pembanding Upstream `noctave_lab` 0.30.0 |
|---|---|---|
| `cargo test --lib -- --test-threads=4` | **732 passed, 0 failed, 21 ignored** (122.09s) | Bagian dari 1.263 tes full suite |
| `cargo test --bin noctave-lab` | **147 passed, 0 failed, 9 ignored** (27.46s) | Bagian dari 1.263 tes full suite |
| Unit test di layer UI (`src/views/*.rs`) | **0 `#[test]`** | 362 tes UI library (`noctave_lab/src/ui/*`) |
| `cargo clippy --bin noctave-lab` | `bin` bersih, **`lib` menghasilkan 216 warning** (+ *future-incompat* `f32: From<f64>`) | Bersih dengan `-D warnings` |
| `cargo clippy --all-targets --all-features` | **Gagal kompilasi (`E0061`)** di `src/humming_guide_ui.rs:53` | Bersih dengan `-D warnings` |

*(Catatan: pada run paralel tanpa `--test-threads=4`, tes `src/audio_chord_preview.rs:540` pernah gagal fluky; dengan `--test-threads=4`, seluruh 879 tes aktif lulus tanpa error.)*

### 3. Kekurangan & Gap yang Ditemukan

1. **Build `--all-features` / `ui-screenshot` Rusak (`src/humming_guide_ui.rs:53`):**
   - `src/humming_guide_ui.rs:53:21` memanggil `self.ui.prepare_library_search_screenshot("BBC")`, sedangkan definisi di `src/ui.rs:1780:12` adalah `pub fn prepare_library_search_screenshot(&mut self)` (0 argumen). Target `--all-features` dan tool screenshot panduan/regresi gagal dikompilasi sebelum ini diperbaiki.
2. **Belum Ada Unit Test UI & 216 Warning Clippy:**
   - `src/views/*.rs` memiliki **0 unit test** (dibanding 289 baris `#[test]` / 362 tes UI di upstream).
   - Target `lib` memicu 216 warning Clippy plus warning *future-incompat* Rust (`float_literal_f32_fallback` `f32: From<f64>` di `src/theme.rs`, dll.).
3. **Meter Non-Master Mixing Bersifat Sintetis (`src/views/mixing.rs:903-909`):**
   - Untuk channel selain `MixerNode::Master`, `src/views/mixing.rs` menghitung `((*gain) * 0.45 * audio.peak_left.max(audio.peak_right)).clamp(0.0, 1.0)` dari peak Master — bukan telemetry playback per channel dan tidak menampilkan tanda `—` seperti kontrak di [Sky UI](SKY_UI.md).
4. **10 Varian `UiAction` Backend Belum Terhubung di `src/views/*.rs`:**
   - Varian `UiAction` berikut sudah didefinisikan di `src/ui.rs` dan ditangani oleh `src/main.rs`, tetapi belum pernah dikonstruksi di UI mana pun:
     `ImportSeparationResults`, `AddIdeaPreviewInstrument`, `AddExternalDrumPad`, `Panic`, `AnalyzeIdeaStack`, `ResetRhythmEdits`, `StopAutoMixPreview`, `StopMasterPreview`, `ApplyAutoMaster`, `ResetMaster`.
5. **Fitur & Kontrol UI `noctave_lab` yang Belum Ada di `src/views/*`:**
   - **Pembuatan Layer Ide (`TrackKind::Idea`) & Idea Stack Fusion:** Toolbar [arrange.rs](../src/views/arrange.rs) hanya memiliki tombol `+ MIDI` dan `+ Audio` (termasuk saat membuka workspace **Ideas**), sehingga user belum bisa membuat track ide kosong dari UI atau memicu `AnalyzeIdeaStack`.
   - **Tempo Automation Lane & Song Overview:** `project.tempo_timeline()` / `tempo_points` ada di [model.rs](../src/model.rs), namun lane tempo dan toggle *Overview and tempo automation* belum tersedia di `src/views/*`.
   - **MT-PowerDrumKit Timeline Pad Sublanes:** Panel drum eksternal di `bottom_dock.rs` baru menyediakan kontrol rack/preset/audisi pad, tanpa sublane pad di Arrange dan tanpa `AddExternalDrumPad`.
   - **Sidechain Routing UI:** `AudioView::effect_sidechain_supported` disiapkan oleh `src/main.rs`, tetapi belum dirender di kartu efek/inspector `src/views/*`.
   - **Status Count-in & Low-Latency Recording:** Field `count_in_beats_remaining`, `low_latency_recording_active`, dan `low_latency_bypassed_effects` diisi di `src/main.rs`, tetapi belum ditampilkan di UI.
   - **Shortcut Keyboard Terbatas & Modal Help Tidak Sinkron:** `handle_shortcuts` di `src/views/mod.rs` hanya mendukung `Ctrl+Z`, `Ctrl+Y`/`Ctrl+Shift+Z`, `Ctrl+S`, `Space`, `Delete`/`Backspace`, panah not, dan QWERTY `A,W,S,E,D,F,T,G,Y,H,U,J,K`. Belum mendukung `Ctrl+O` (yang justru tertulis di label menu `top_bar.rs`), `Ctrl+N`, `Ctrl+Shift+S`, `Ctrl+C`/`X`/`V`, `Ctrl+D`, `Ctrl+E`, `Ctrl+A`, `Ctrl+K`, `R`, `Home`, maupun `Escape`/Panic. Selain itu, modal Help (`src/views/modals.rs:1085`) keliru menyebut `"Z..M & Q..U"` serta `"- / +"` padahal mapping aktual adalah `A..K` dan belum ada shortcut pengubah `keyboard_octave`.
   - **Kontrol Timing Audio Take & Detail Song/Master/AutoMix/Rhythm:** UI koreksi residual timing take per clip (`audio_timing.rs` di `noctave_lab`) belum ada; tab `Song` belum menampilkan slider `complexity` / `familiarity` / `tension` maupun aktivitas bass/drum; panel `Auto-Mix` dan `Master Assistant` kehilangan kontrol stop/apply/reset (`StopAutoMixPreview`, `StopMasterPreview`, `ApplyAutoMaster`, `ResetMaster`).
6. **Issue Open/Deferred Bawaan Engine Tetap Terbuka:**
   - **AUDIO-001** (pemisahan input mic/gitar DS-ORCA), **[AUDIO-002](issues/AUDIO-002_BBC_MULTI_INSTANCE.md)** (BBC Symphony Orchestra multi-instance), dan **[MIDI-001](issues/MIDI-001_AUDIO_TO_MIDI_ACCURACY.md)** (akurasi transkripsi audio-to-MIDI) tetap berstatus terbuka/ditunda.

---

## Catatan Historis Upstream `noctave_lab` (Rilis 0.30.0 dan Sebelumnya)

Catatan revisi UI upstream: tab Sound telah dihapus dan rack kini berada di tab Effects
editor bawah. Lihat [Sky UI native](SKY_UI.md) untuk perbedaan antara kondisi aktual `noctave-lab-gemini` dan baseline 0.30.0. Rincian
0.30.0 di bawah mencatat kondisi saat rilis upstream tersebut dibuat di repository asal `noctave_lab`.

Versi **0.30.0** mengintegrasikan layout Sky ringkas ke aplikasi native.
Navigasi Arrange/Ideas/Mixing/Sound dan transport berada di header; Library
kiri serta inspector kanan dapat disembunyikan secara terpisah. Library
memakai tab All/Instruments/Effects/Media, pencarian lintas nama/vendor/tipe,
dan drag instrumen native/VST3 serta efek ke target proyek yang sesuai.
Pemuatan, pemilihan sumber, checkpoint Undo, parameter, dan routing tetap
menggunakan aksi aplikasi serta engine yang ada.

Mixing kini memakai strip vertikal yang bergeser horizontal dengan Master
tetap terlihat. Inspector Channel/Effects/Routing mengikuti track, bus/return,
atau Master yang dipilih. Sound menempatkan rack dan editor efek di workspace
utama; bypass, urutan insert, preset, kontrol gitar/native, serta parameter
VST3 tetap terhubung ke pemrosesan sesungguhnya. Grafik efek menunjukkan
konfigurasi, bukan analyzer live. Meter native tetap Master dan input live;
telemetry playback per track/bus belum ditambahkan. Alur tiga langkah dan meter
ilustratif HTML tidak dianggap sebagai fungsi engine baru.

Validasi kode 0.30.0: **1.263 tes suite lengkap lulus**, 39 tes khusus tetap
ignored; **349 regresi UI** lulus setelah penyesuaian terakhir Sound. Clippy
bersih dengan `-D warnings`. WAV fixture Draft 48 kHz identik dengan versi
0.29.0, termasuk saat diekspor dari executable release dengan exit code 0.
Preview native sudah diperiksa; build release dan paket lokal
`dist/DAW-0.30.0.exe` sudah diverifikasi. Lihat [Sky UI native](SKY_UI.md) untuk cakupan, perintah,
preview, dan batas verifikasi. AUDIO-001, AUDIO-002, dan MIDI-001 tetap terbuka
serta ditunda; integrasi UI tidak menutup issue tersebut.

Versi 0.29.0 memperbaiki panel Instrument: kelompok kontrol, nilai native,
langkah discrete, pencarian, status readback dan parameter Advanced yang
divirtualisasi. DAW note hold 0–5.000 ms menyediakan bypass untuk menunda
note-off tanpa mengubah MIDI sumber; Reverb DAW dapat dibuka terpisah dari
kontrol BBC. Metadata, cache dan tail ekspor mengikuti pengaturan ini.
Lihat [kontrol instrumen](INSTRUMENT_CONTROLS.md). Keberhasilan pengujian satu
BBC bergantian tidak menutup AUDIO-002.

Studi orisinal **Cahaya Pertama** kini tersedia: 637 nada pada tujuh bagian
BBC Symphony Orchestra Discover, 32 bar / 68,571 detik. Render BBC bergantian
dan cache persisten dipakai untuk uji Auto Mix Natural/Punchy/Wide yang nyata.
Natural memberi enam EQ ringan; Punchy/Wide menghasilkan audio identik.
Pengukuran independen menemukan seluruh hasil finite dan tanpa clipping,
tetapi tidak membuktikan masking selesai atau kualitas subjektif terbaik.
Proyek, MIDI dan audio ada di `dist/experiments/bbc-orchestra-auto-mix`.
Lihat [studi BBC dan Auto Mix](BBC_ORCHESTRA_AUTO_MIX.md). Ini studi dan alat
reproduksi; bukan engine orkestrasi otomatis baru atau penutupan AUDIO-002.

**MIDI-001 terbuka dan pekerjaan ketelitian MIDI lanjutan ditunda** atas
permintaan pengguna pada 17 Oktober 2026. Perbaikan decoder dan hasil Ruu
terakhir dipertahankan, tetapi belum dianggap menutup validasi musikal.
Lihat [issue ketelitian MIDI](issues/MIDI-001_AUDIO_TO_MIDI_ACCURACY.md).

**AUDIO-002 masih terbuka dan investigasinya ditunda.** Setelah paket 0.23.1,
pengguna melaporkan penggunaan BBC multi-instance masih belum sempurna.
Keberhasilan fixture di bawah tidak menutup kasus penggunaan nyata.
Lihat [issue BBC multi-instance](issues/AUDIO-002_BBC_MULTI_INSTANCE.md).

Pembaruan decoder piano 1.0.2 dan sustained 1.2.3 memperbaiki jalur MIDI
yang memiliki reproduksi terkontrol. Piano mempertahankan onset yang diikuti
aktivitas frame pitch yang sama dalam 40 ms, dengan dukungan minimal 50 ms
sebelum serangan berikutnya.
Flute/strings mempertahankan reattack terkonfirmasi ketika release region
sebelumnya bertumpang tindih. Tiupan yang hanya didukung perubahan warna suara
memerlukan onset kuat, sementara interupsi energi pitch dan artikulasi vokal
mempertahankan aturan masing-masing. Threshold pitch piano, probabilitas asli
dan identitas cache inference tidak berubah. Sebanyak **71 tes Python lulus**,
mencakup VAD piano
penerbit, kontrol pitch lain/spike/lag, vibrato dan dua tiupan sampai event MIDI
setelah penggabungan stereo. Replay fixture cache stereo dua detik tetap
16 nada identik, dengan hash NPZ tetap. Lihat [konversi MIDI](AUDIO_TO_MIDI.md).

Uji baru pada seluruh `ruu's melody.mp3` (89,414 detik) menghasilkan empat stem
estimasi dan residual; sumber kelima tidak dipaksakan. Hasil MIDI berisi 590 nada
pada empat jalur. Piano 371→385 pada window yang sama; filter artikulasi wind
36→34, dengan vokal 45 dan strings 126 tetap identik. Semua 364 window neural
revisi dipakai ulang setelah pemeriksaan hash. Proyek, MIDI, render Synth stereo
48 kHz dan empat preview 52–60 detik tersedia di `dist/experiments/ruu-midi-0.28`.
Sumber tetap utuh; hasil finite, berbunyi dan tidak clipping. Ini validasi
integritas dan perbandingan decoder, bukan persentase akurasi musik berlabel.

Versi 0.28.0 menyelesaikan routing mixer: group/bus bertingkat, send pre/post
fader, return, sidechain Compressor dan VST3 FX pada track, bus serta Master.
Feedback ditolak, Undo menjaga transaksi lengkap, dan pemindahan insert
mempertahankan instance serta parameter yang belum disimpan. Loading live
berjalan di background; ekspor menolak efek aktif yang tidak siap. Playback,
monitoring, Freeze, ekspor stem dan analisis mix memakai aturan routing yang
konsisten. Freeze menyimpan sumber sebelum insert dan bus agar FX tidak
diterapkan dua kali. Lihat [routing mixer](MIXER_ROUTING.md) untuk semantik solo,
stem, batas format dan kompensasi latensi.

Verifikasi routing: suite seluruh target/feature lulus **1.199 tes native**,
39 tes hardware/opt-in dilewati; dua regresi Freeze tambahan dan Clippy dengan
`-D warnings` lulus. Uji tambahan
memakai Bertom Denoiser terpasang untuk memeriksa audio, state, parameter,
bypass dan perpindahan instance antar-rak tanpa membuka perangkat audio.
Pengujian DSP mencakup monitoring, mute/solo, send, detector tanpa kebocoran,
alignment jalur paralel, tail serta stem simultan dengan bus nonlinear.
Ini tidak menutup AUDIO-002 atau menyatakan BBC multi-instance telah diperbaiki.

Versi 0.27.0 menambahkan konteks manual Dorian, Mixolydian dan Lydian di Harmony
serta Chord Map. Triad/seventh ditumpuk dari scale bersama; graph modal memakai
hubungan warna/nada bersama dan menjelaskan borrowed/applied chord. Kontrol mode
mematikan Automatic key; Discover otomatis tetap 24 key major/minor. Genre
Japanese math rock pada Harmony memakai graph dan spread voicing Chord Map,
seeded connected walk serta preservasi chord locked. Creativity membuka lingkup
scale, parallel colors, lalu seluruh root/applied dominants secara bertahap.
Mood belum memberi bias pada profil graph ini. Bass memiliki profil pendukung
tersendiri, sementara drum starter dan tapping/melodi gitar tidak dimodelkan.
Section Soft/Strong/Open mengikuti kualitas modal yang dipilih. Guitar tab
memakai pitch chord sebenarnya pada Standard dan Ethereal tuning.
Lihat [Harmony](HARMONY.md) dan [Chord Map](CHORD_MAP.md) untuk riset dan batas.

Verifikasi 0.27.0: **1.126 tes native lulus**, 35 hardware/opt-in dilewati;
Clippy seluruh target/feature dengan `-D warnings` lulus. Cakupan meliputi lima
mode × 12 tonic, chord/extension yang sesuai scale, hubungan graph nyata,
penjelasan setelah perubahan voicing, dua tuning gitar, seed, chord lock,
UI laptop dan ending modal dalam generator section/iringan. Tiga contoh lokal
16-beat menghasilkan MIDI serta audio stereo PCM24 48 kHz yang finite,
berbunyi, tanpa clipping, dengan source tetap utuh dan seed dapat direproduksi.
Artefak berada di `dist/experiments/modal-harmony-0.27`.

Perpindahan dari audition iringan ke Chord Map atau live MIDI meretire request
lama sebelum suara baru dimulai; completion terlambat tidak memotong audition
baru. Tujuh tes integrasi aplikasi untuk iringan lulus. Dua tes worker berwaktu
sempat gagal ketika compiler LTO berjalan bersamaan; suite penuh kemudian
lulus tanpa compiler paralel. Hasil ini tidak menyatakan kualifikasi realtime
pada beban CPU maksimum atau BBC multi-instance.

Versi 0.26.0 menyambungkan Harmony, Bass dan Starter drums melalui **Song →
Accompaniment**. Selected section atau All unlocked memakai key/genre Harmony
manual, batas Bass yang disimpan dan section design. Seed induk Harmony bersama
seed section diturunkan terpisah untuk tiga peran; bass memakai chord yang sama
dan kick dapat mengikuti serangan bass kuat. Energy/complexity/familiarity/activity
memengaruhi bagian aktual; ending membentuk chord baru. Tension memakai bias
scoring heuristik, bukan pengukuran emosi. Drum memakai grid kick/snare/hat dasar,
bukan model genre atau hasil capture. Meter 7/8 dan 7/16 tetap menjaga downbeat.

Chord existing lengkap diikuti; lane parsial/overlap ditolak. Section terkunci
dilewati pada All unlocked dan ditolak pada Selected. Preview terpisah hanya
memakai Noctave Synth/Drums. Apply menambahkan tiga track native dan chord baru
sebagai satu Undo; source WAV, MIDI, chord lama, mixing dan state instrumen tetap
ada. Perubahan dependensi musikal menandai hasil stale; state VST atau mixer tidak
dihash setiap frame. Generator tidak membaca melodi/audio sumber. Batas section,
not, chord dan grid serta Cancel mencegah pekerjaan tanpa batas. Lihat
[komposisi](COMPOSITION.md) untuk cakupan dan batas lanjutan.

Verifikasi 0.26.0: **1.105 tes native lulus**, 35 tes hardware/opt-in dilewati
dalam suite rutin; Clippy semua target/feature dengan `-D warnings` lulus.
Tes memeriksa preservasi WAV/MIDI/chord/state, batas Bass, section lock, seed,
meter, Apply satu Undo, hasil worker stale/cancel serta ekspor tiga part native
yang finite, berbunyi dan sejajar. Worker audition memakai renderer terpisah;
pointer pemilik source asli, proyek, posisi dan FX tetap sama, dengan satu
event completion pada endpoint sampel. Callback perangkat WASAPI dan ASIO diuji
tambahan secara terisolasi dengan output fisik dibisukan: audio DSP terukur,
checkpoint kembali, tanpa perubahan preferensi/input/plugin, dan **0 underrun
tambahan** pada keduanya. Ini bukan pengujian BBC multi-instance.
Screenshot native 1024×640 serta 1280×720 menunjukkan kontrol iringan utuh.

Versi 0.25.0 menambahkan opsi **Separate stereo positions**. Model tetap memakai
empat kategori vocal/piano/flute/strings; tahap spasial mencari dua kelompok pan
yang stabil dan didukung secara bersamaan dalam suatu kategori, dengan batas
lima jalur estimasi total di luar original dan Remaining audio. Gain, fase kedua
kanal dan timing dipertahankan; pan track impor tetap nol karena posisi sudah
terkandung dalam WAV. Bagian ambigu masuk ke residual, bukan instrumen rekaan.
Confidence merupakan skor bukti heuristik dan posisi tidak membuktikan identitas
pemain. Mono, unison, gerakan pan berurutan atau stereo lebar yang ambigu dapat
tetap menghasilkan satu kategori. Lihat [pemisahan audio](AUDIO_SEPARATION.md).

Manifest schema 2 menyimpan kategori, ID instance unik, posisi, nama dan skor;
schema 1 lama tetap diterima. ZIP Colab dapat membawa lima estimasi dan satu
remaining audio, dengan pemeriksaan ukuran, hash, jalur serta akuntansi sampel
sebelum impor atomik. Opsi pekerjaan dan checksum algoritme mengikat Resume;
notebook mandiri menyertakan source spasial yang sama. Analisis spektrum dibatasi
per batch dan output tambahan memakai file pemetaan memori milik pekerjaan.

Uji pada empat stem Ruu full song yang tersimpan (216,131 detik) mempertahankan
empat kategori: bukti stereo koheren belum cukup untuk pembagian konservatif.
Tidak ada instrumen kelima yang dipaksakan. Keempat hash sumber tetap identik,
hasil finite dan galat penjumlahan maksimum nol. Ini memverifikasi fallback dan
integritas pada stem lama, bukan akurasi identitas instrumen atau inferensi model
baru. Uji sintetik dua melodi bertimbre sama pada pan ±0,7 mendukung pembagian
dua kelompok; uji lain mencakup posisi pada sisi yang sama, pertukaran kanal,
ambiguitas, unison, pan bergerak, fase, batas batch serta cancellation.

Verifikasi native 0.25.0: **1.077 tes lulus**, 34 tes hardware/opt-in tidak
dijalankan dalam suite rutin; Clippy seluruh target/feature dengan `-D warnings`
lulus. Suite Python pemisahan mencakup DSP, checkpoint, pembatalan, memmap,
metadata lima estimasi serta notebook mandiri. Source notebook dan checksum
dicocokkan dengan engine lokal; bootstrap diperiksa di luar repository.
Eksekusi pada GPU Colab masih memerlukan perangkat/runtime yang tersedia.
Sesudah perapihan panel, 12 tes UI pemisahan dan Clippy diulang serta lulus;
screenshot native 1024×640 dan 1280×720 menunjukkan tombol impor dan footer utuh.
Suite Python akhir: 49 tes diperiksa, satu tes symlink dilewati karena izin OS.

Perbaikan MIDI 0.25.0 mempertahankan kandidat piano pelan dengan onset dan
dukungan frame pitch yang konsisten serta membedakan tiupan teratur dari vibrato
melalui interupsi energi yang tajam. Sebanyak 62 tes Python transkripsi lulus,
termasuk kontrol harmonik, spike, vibrato dan onset instrumen lain. Replay cache
Ruu terverifikasi menghasilkan piano 1.009→1.011, flute 53→53 dan strings 341→341;
source hash tetap sama. Piano 52–60 detik belum berubah, sehingga masalah treble
tersebut belum dinyatakan selesai. Salinan studi `ruu-midi-0.25` menyimpan 1.435
not pada lima part, pembuka yang disetujui, MIDI CC64, provenance dan render
Noctave Synth finite tanpa clipping. Preview 52–60 identik dengan versi 0.23.
Lihat [konversi MIDI](AUDIO_TO_MIDI.md) untuk mekanisme dan batas hasil.

Versi 0.24.0 menambahkan **Chord Map** di sebelah Tuner, menu View dan pencarian.
Popup menampilkan lingkaran chord dengan hubungan terarah, penjelasan dan jalur
yang dapat kembali ke chord awal. Graph memakai tata letak bergerak, drag node,
pan/zoom dan Fit; panah menyesuaikan posisi node serta menghindari
lingkaran lain. Tampilan Fifths mempertahankan susunan circle of fifths.
Profil General, Japanese Pop / Rock,
Japanese Math Rock (acuan Ichika Nito) dan Shoegaze memiliki kosakata serta
percabangan berbeda. Profil disusun setelah membaca penelitian dan wawancara
primer; sumber serta batas interpretasinya tersedia di
[panduan Chord Map](CHORD_MAP.md).

Audition chord/jalur menggunakan bus Noctave Synth sementara tanpa menambahkan
track atau mengubah MIDI, plugin, transport dan Undo proyek. Penutupan popup
menghentikan suara miliknya saja. Rekaman/count-in dan export membatasi audition.
Diagram tetap tersedia saat engine audio belum aktif.

Verifikasi 0.24.0: suite native mencakup 1.069 tes yang lulus, dengan rerun
terarah setelah perbaikan simulasi penutupan menu; 34 tes perangkat/plugin
tetap opt-in. Tes graph memeriksa drag tanpa audition, pan, zoom bertumpu pada
cursor, collision, posisi finite, settling dan panah di sekitar node.
Profil harmoni diuji pada semua 12 root; tab mencakup semua jenis chord pada
tuning Standard dan Ethereal. Clippy semua target/fitur lulus dengan
`-D warnings`. Audition fisik pada ASIO dan WASAPI menghasilkan tambahan
underrun 0, output perangkat disenyapkan saat pengukuran, tanpa mengubah
project atau preference. Ini menguji bus Chord Map; AUDIO-002 tetap terbuka.

Versi 0.23.1 memperbaiki instance BBC kedua yang tertahan setelah editor pertama
dibuka. Controller/editor/lifecycle memakai satu owner UI native, termasuk pump
ketika editor ditutup. Konstruksi live sampler berlangsung di background sehingga
worker tetap memasok audio ketika transport Stop. Identitas slot dan revisi
menolak hasil loading kedaluwarsa; failure dilaporkan sekali dan drag ulang
memungkinkan retry. State dan instance track yang sudah sehat dipertahankan.
Verifikasi: 1.011 tes native lulus, Clippy `-D warnings`, dua editor BBC asli
berbunyi dan teardown kedua mempertahankan pertama. Callback fisik dua BBC
pada ASIO4ALL 44,1k/128 dan WASAPI 48k/480 menghasilkan tambahan underrun 0
saat load kedua, Stop dan Play. Pengaturan pengguna tidak ditulis ulang.
Paket rilis 0.23.1 berhasil mengekspor dua BBC yang di-solo secara terpisah;
ekspor full song dengan Noctave Synth identik secara byte dengan 0.23.0.
Lihat [BBC dan beberapa instance VST3](VST3_MULTI_INSTANCE.md).

Versi 0.23.0 menambahkan **Convert audio to MIDI…** di File, View dan pencarian.
Model piano membaca 88 tombol secara polifonik; strings memakai bukti tiap pitch
untuk suara yang bertumpuk, dan flute memeriksa serangan ulang serta napas.
Kanal L/R diproses terpisah untuk menghindari pembatalan fase. Timestamp Basic
Pitch memakai offset sampel window aktual; uji 120 window serta fixture 180
detik memeriksa akumulasi drift. Vocal melody menambahkan pYIN untuk menolak
partial penyanyi dan memotong release lama ketika fundamental berikutnya mulai.
Raw Ideas monofonik yang sudah tersimpan tetap tersedia.

Worker model memakai progres, Cancel/Resume, input snapshot dan verifikasi hash.
Clip visible/source offset/tempo map dipetakan ke MIDI tanpa quantize atau
pelipatan oktav. Hasil ditambahkan sebagai track MIDI baru melalui satu Undo;
audio serta MIDI lama tersimpan. Job pemisahan dan MIDI tidak dimulai bersamaan.
Setup menggunakan runtime proyek terisolasi, menjaga Torch/ready pemisahan,
dan mengunduh hanya model MIDI bila fitur pemisahan belum dipasang.

Verifikasi mencakup 1.000 tes native semua target/fitur (29 opt-in), Clippy
`-D warnings`, 57 tes Python, build rilis Windows, dan uji worker aplikasi
dengan model piano CPU asli: progres, hasil polifonik, input utuh, serta satu
Undo. Stereo model pada detik 52–55 memperlihatkan kandidat nada tinggi yang
hilang pada downmix; status kandidat tetap estimasi, bukan ground truth.
Full-song flute memisahkan dua E5 sekitar 55,368/55,728 detik serta satu B5
yang bervibrato; strings mempertahankan suara atas bersama register bawah.
Hasil penuh menyimpan raw transcript dan bukti; pembuka yang sudah disetujui
(vokal40/piano26) dipertahankan pada proyek rekonstruksi yang baru.

GPU belum diuji langsung. Velocity, key release, pedal, harmonic ambiguity dan
kebocoran antarsumber masih memerlukan review musikal. CC64 tersimpan pada
file MIDI, sedangkan clip DAW memakai perkiraan durasi sustain. Profil vocal
melody memverifikasi satu fundamental per kanal. Panduan ada di
[Audio to MIDI](AUDIO_TO_MIDI.md).

Delivery lokal `dist/experiments/ruu-midi-0.23` memuat proyek native yang dapat
didengar, MIDI lima part (1.433 event), raw transcript, serta preview 52–60s.
Hash semua audio sumber dan pembuka yang diterima tetap sama. Ekspor packaged
DAW identik secara sample dengan render native, finite dan tanpa clipping.
Preview menggunakan Noctave Synth. Assignment BBC disimpan terpisah; render
baru dengan preset BBC tersimpan menghasilkan audio kosong, sehingga tidak
ada audio BBC baru yang diklaim terverifikasi pada versi ini.

Versi 0.22.0 menambahkan **Separate audio** pada DAW. Worker terpisah
memproses file atau rentang audio klip yang terlihat, dengan persentase nyata
per fase dan chunk, Cancel, serta Resume selama sesi aplikasi yang sama.
Checkpoint chunk disimpan lokal; setup runtime dan inferensi tidak berjalan
pada callback audio. Empat kategori estimasi tersedia: vocal, piano, flute
dan strings. Residual menjaga akuntansi campuran, bukan instrumen kelima yang
teridentifikasi. Stereo, panjang dan posisi sumber dipertahankan pada hasil.

**Add stems to project** menambahkan hasil yang telah diverifikasi secara
atomik melalui satu langkah Undo. File sumber dan track sebelumnya tetap
tersimpan; salinan original baru dibuat mute, sedangkan mematikan track sumber
lama memerlukan pilihan eksplisit. Manifest dan ZIP hasil Colab diperiksa
sebelum impor, termasuk batas ukuran, jalur file, hash, format WAV, alignment
dan penjumlahan stem dengan residual terhadap original. Job yang dibatalkan
atau hasil yang sudah tidak sesuai dengan konteks proyek tidak diterapkan.

Paket aplikasi menyertakan source engine, setup runtime terisolasi, lisensi
kode model, serta notebook Colab mandiri yang memakai engine yang sama. Runtime,
checkpoint model dan audio pengguna tidak masuk Git. Notebook dapat memakai
GPU Colab dan mengekspor ZIP untuk **Import Colab results…** di DAW. Versi ini
belum menambahkan konversi MIDI atau memisahkan dua instance instrumen
berdasarkan posisi stereo. Lihat [panduan pemisahan audio](AUDIO_SEPARATION.md).

Engine CPU dan jalur worker aplikasi telah diuji memakai satu detik audio
nyata, termasuk verifikasi hasil dan impor atomik dengan Undo. Pemeriksaan
notebook lokal mencakup engine tertanam, alur checkpoint/resume dan ekspor
ZIP. Hardware GPU belum diuji di sini. Pemeriksaan teknis ini memverifikasi
alur dan konsistensi output; kesetiaan musikal setiap stem masih membutuhkan
pendengaran pada sumber masing-masing.

Seluruh 986 tes aplikasi/integrasi semua target dan fitur lulus (28 tes
perangkat/eksperimen tetap opt-in), beserta Clippy dengan `-D warnings`.
Uji model asli tambahan dengan runtime paket CPU yang baru disiapkan juga
lulus: progres teramati, enam track audio
ditambahkan, file input tetap identik, dan satu Undo mengembalikan proyek.
Tes pemotongan klip mencakup pembacaan hanya rentang yang dipilih dari WAV
besar, pembatalan sebelum membuka file, serta skala PCM 8/16/24/32-bit.
Build rilis Windows dan pemeriksaan isi paket lulus. Ekspor Draft proyek Ruu
full song dari executable 0.22.0 identik secara sample serta panjang dengan
ekspor executable 0.21.5 pada 48 kHz; file proyek sumber tetap utuh.

Versi 0.21.5 memusatkan playhead arrangement selama playback dan rekaman:
klip bergerak di bawah garis yang tetap di tengah viewport. Ruang visual
sebelum beat nol menjaga posisi tengah sejak awal lagu dan saat loop kembali.
Navigasi manual tetap menunda mengikuti selama dua detik; Stop mempertahankan
viewport. Verifikasi terarah mencakup 14 tes UI, termasuk geometri klip yang
benar-benar digambar, zoom, rekaman, loop, dan jeda navigasi manual.

Seluruh 250 tes UI dan Clippy semua target/fitur lulus. Eksperimen lokal Ruu
full song berdurasi 216,131 detik diserahkan di `dist/experiments/ruu-full-song`.
Filter piano >MIDI80 sebelumnya dibuang; detector piano khusus seluruh 88
tombol dan review spektrum/antarstem menghasilkan 760 event, termasuk 20 nada
tinggi pada detik 28–55. Strings memakai 210 event polifonik yang dibagi ke
Celli/Violins sesuai register, dan flute memakai 34 event dengan dua serangan
E5 pada 55,371/55,731 detik. Empat kategori sumber tetap vokal/piano/flute/
strings; residual kelima hanya akuntansi audio. Pembuka vokal40/piano26 tetap.
Ekspor cache aplikasi 0.21.5 identik secara sample dengan render terverifikasi;
11 preview MP3 didekode finite/nonzero/tanpa clipping. Uji native core audio
yang tidak berubah dari 0.21.4 memakai proyek lengkap pada Realtek48k/buffer128
mencatat nol underrun selama 10,09 detik pengukuran. Ini rekonstruksi audio
eksperimental; pemeriksaan teknis tidak membuktikan setiap not benar secara
musikal. Note-off, pedal dan dinamika dari sumber reverberan masih perkiraan.

Versi 0.21.4 memperbaiki underrun WASAPI setelah pindah dari ASIO dengan
ukuran buffer kecil. Ring playback kini dibuat setelah period dan ukuran
paket maksimum output aktual diketahui, dengan ruang untuk blok render 128
frame. Monitoring dry tetap melewati ring ini. Uji proyek MIDI reconstruction
lokal pada output Realtek, 48 kHz dengan permintaan buffer 128, mereproduksi
594 underrun dalam 11,87 detik sebelum perbaikan. Setelah perbaikan dan
perpindahan ASIO → WASAPI, uji 10,08 detik mencatat nol underrun dengan rasio
clock output 0,9993. Ini pengukuran pada perangkat lokal, bukan jaminan semua
driver dan beban proyek bebas dropout.

Timeline arrangement sekarang mengikuti playhead selama playback maupun
rekaman, kembali mengikuti saat loop berulang, dan mempertahankan tampilan
ketika berhenti. Navigasi manual menunda auto-follow dua detik. Slider
horizontal tetap dapat menampilkan ekor audio setelah klip terakhir.

Verifikasi 0.21.4 mencakup 951 tes aplikasi/integrasi dan lima tes importer
eksperimen, serta Clippy semua target/fitur tanpa warning. Regresi buffer
memakai callback 480 frame dan paket endpoint yang lebih besar, pengisian
blok penuh, pilihan cadangan 1/4/Auto, dan mempertahankan cadangan ASIO.

Versi 0.21.3 memperbaiki fragmentasi nada panjang pada role Humming / vocal
melody. Detector versi 4 menstabilkan pitch kontinu dengan median 130 ms,
anchor tuning 400 ms dan perubahan yang bertahan 80–100 ms serta plateau.
Serangan awal yang belum stabil memakai seed lebih panjang; humming ekspresif
sangat cepat tetap ambigu. RMS pulse pada suara yang masih voiced tidak lagi
dianggap serangan ulang. Role Melody/instrumen tetap memakai deteksi presisi
sebelumnya. WAV asli tidak diubah; Hz/confidence per not dirangkum kembali
dari evidence akustik setelah batas not berubah.
Evidence v3 tetap bisa disimpan, tetapi memerlukan Re-analyze untuk preview,
Apply dan Harmony. Locks serta MIDI yang telah diterapkan dipertahankan.

Verifikasi 0.21.3 mencakup 947 tes rutin dan Clippy tanpa warning. Regresi
mencakup nada panjang di batas semitone, vibrato ±80 cent pada beberapa fase,
excursion 40 ms, drift perlahan, perubahan volume, napas dan not chromatic
120/160 ms. Re-analysis yang mengubah jumlah not menjaga interpretasi yang
dikunci serta MIDI lama dan menyimpan observations sejajar dengan raw notes.
Pada take lokal 52,706 detik, not terdeteksi berkurang 182→86, fragmen ≤150 ms
94→1 dan transisi semitone berdempetan 83→10. Ini pengurangan fragmentasi,
bukan ukuran akurasi musikal karena sumber tidak mempunyai label nada rujukan.
Proses offline tidak memakai audio device atau menambah kerja callback live.

Eksperimen mini orkestra dari referensi MP3 memakai ekstraksi satu jalur
spektral dominan, detector v4, BBC Piano untuk melodi, chord usulan pada Violins
dan doubling sebagian melodi pada Flutes. Tempo sekitar 141 BPM adalah estimasi;
timing melodi mengikuti detik sumber tanpa dipaksa ke grid. Ekstraksi ini
eksperimen privat, bukan fitur transkripsi polifonik pada DAW. Render berjalan
serial lalu dibekukan; sumber pribadi, MIDI, cache dan hasil audio tetap lokal.
Melodi/octave dapat mengambil overtone atau iringan dari mix dan perlu review.
Paket rilis mengekspor ulang mini orkestra dari cache melalui Draft tanpa
memuat library; WAV hasilnya identik byte dengan mix terverifikasi. Tiga stem
sejajar, finite/nonzero dan jumlahnya sesuai mix. Peak mix 0,250 tanpa clipping,
durasi 220,131 detik termasuk ekor render. Preview MP3 juga finite dan peak di
bawah full scale setelah didecode. Ini memverifikasi output, bukan kesetiaan
transkripsi terhadap seluruh suara referensi.

Versi 0.21.2 mempertahankan drop instrumen VST3 di Ideas sebagai instrumen
preview. Preview kosong khusus Idea dipakai kembali saat Apply MIDI pertama,
termasuk preset/parameter, sehingga tidak memuat BBC kedua. Drop berikutnya
tidak mengambil alih patch pada MIDI lagu yang sudah ada. Ownership preview
tersimpan; merekam, mengimpor atau memindahkan MIDI ke sana mempromosikannya
menjadi track biasa secara atomik. Audition Harmony/Bass/Rhythm memakai salinan
sementara tanpa mengubah ownership proyek. [Panduan humming](PANDUAN_HUMMING.md)
memuat tujuh screenshot native dari audio sintetis dan langkah BBC/chord/Freeze.

Polling parameter dihentikan saat editor instrumen tidak terlihat; formatting
parameter melepas mutex di antara nilai. Worker melayani paling banyak 32
command sebelum kembali ke capture/render, dengan FIFO dan acknowledgment tetap
utuh. Counter underrun tetap menghitung callback yang kehabisan audio.

Pada uji ASIO4ALL 44,1 kHz/128, callback datang beruntun setelah jeda sekitar
16–18 ms. Target lama 512 frame hanya menyediakan sekitar 11,6 ms. Auto ASIO
sekarang memakai delapan periode/1.024 frame (23,2 ms pada profil ini); pilihan
manual 1–4 dan WASAPI Auto dua periode tetap tersedia. Ruang ring bertambah
4 KiB pada 128 frame tanpa menambah instance atau pekerjaan DSP per detik.
Tambahan cadangan berlaku untuk backing/MIDI/wet monitoring; dry mic tetap
melewati antrean tersebut. Pengukuran native debug dengan BBC Piano nyata
sesudah perubahan mencatat nol tambahan underrun pada Stop 5 detik dan Play
5 detik, output sebelum mute terukur dan clock callback sesuai sample rate.
Pengujian terisolasi ini tidak menjamin setiap proyek/beban aplikasi bebas drop.
Pengaturan driver, preset serta WAV pribadi tidak ditimpa.
Engine rilis optimal juga diuji melalui API publik, memakai routing default,
master senyap dan BBC yang terpasang: nol tambahan underrun selama Stop 5 detik
serta Play 5 detik, target 1.024 frame dan laju transport 1,002 terhadap waktu
nyata. Pengujian memakai engine/callback fisik tanpa UI; suara BBC terukur pada
preflight terpisah, sementara uji debug mengukur output Piano sebelum mute
callback. Profil driver pengguna tetap membutuhkan pemantauan saat sesi penuh.
Verifikasi source mencakup 937 tes rutin seluruh target/fitur serta Clippy
tanpa warning. Tes mencakup pointer drop di header/lane/editor/area kosong,
preservasi patch MIDI yang sudah ada, Apply pertama/Undo, ownership saat Save,
rekaman MIDI atomik dan preview chord/bass/rhythm pada track khusus Idea.
Paket rilis 0.21.2 juga mengekspor proyek humming yang dibekukan melalui Draft:
stereo 24-bit/44,1 kHz, 32,034 detik, output finite/nonzero dengan peak 0,0524
tanpa clipping. Draft memakai cache; High Quality memerlukan instrumen dan
sample library asli serta membangun ulang audio dari sumber.

Versi 0.21.1 memperbaiki Add audio dan import WAV di Ideas. Track baru memakai
jenis Idea dan dibawa ke viewport; import sukses membuka clip, sedangkan import
gagal mempertahankan proyek, pilihan dan Undo. UI Windows berpindah ke Wgpu
DirectX 12. Log crash 0.21 menunjuk ke Intel OpenGL ICD `igxelpicd64.dll`
dengan exception `0xc0000005`; memilih DX12 menghindari jalur driver tersebut.
VSync, antrean dua frame, adapter LowPower dan tanpa MSAA membatasi beban UI.
Device memakai MemoryUsage untuk mengurangi ukuran pool alokasi tampilan 2D.
Uji native pada Intel UHD berhasil mengimpor WAV humming 24-bit/44,1 kHz stereo,
menampilkan clip di Ideas dan menutup normal memakai DX12. Source tetap utuh.
Audio engine, shared MT dan cache instrumen tidak diganti.

Versi 0.21.0 menambahkan **Pretty** pada Ideas: koreksi ke scale/key pilihan,
grid 1/8–1/32, penyederhanaan transisi pendek, dan normalisasi velocity MIDI
opsional. Raw WAV/not/Hz tetap tersimpan, locks dihormati, dan Apply membuat
layer MIDI baru. Auto key serta chord Discover merupakan usulan musikal.
Role Humming membatasi fundamental mulai 60 Hz; detector Idea menjadi versi 3.
Panduan penggunaan dan batas grid tersedia di [Raw Ideas](RAW_IDEAS.md).

Verifikasi 0.21 mencakup grid rapat, jeda awal/napas, batas pitch/Bass, locks,
Undo/Save, source immutable dan penggantian pesan Pretty ketika setting berubah.
Tes terpasang BBC Piano memastikan serangan pertama dalam 250 ms, instance
tetap sama, parameter mic/expression tetap, dan playback cache tidak memuat
plugin. Export/Freeze/analisis BBC memakai mode Offline VST3; live playback
tidak menerima waktu tunggu tambahan. Audio/stem eksperimen memakai cache float
dan pemeriksaan finite, silence, clipping, alignment serta penjumlahan stem.

Versi 0.20.0 menambahkan routing efek audio pada sublane drum tanpa menambah
instance MT. Output khusus melewati FX/gain/pan sublane, lalu dijumlahkan
sekali dengan suara lainnya sebelum FX/fader root. Buffer audio dipakai ulang;
DSP efek tidak diduplikasi pada track MIDI anak. MT membatasi jumlah output
menjadi delapan stereo: satu output bersama dan tujuh output khusus. Suara
yang memakai strip mixer yang sama berbagi satu pemilik efek, dan artikulasi
custom memakai pilihan strip eksplisit. Routing baru disimpan dalam format 4.
Pengguna telah mengonfirmasi seluruh pad versi 0.19 bersuara setelah SKIP;
isolasi audio versi 0.20 dan beban perangkat setelah aktivasi tetap perlu uji
live. Batas verifikasi mengikuti bukti pada bagian versi masing-masing.

Versi 0.19.0 mengganti arsitektur rack MT-PowerDrumKit dengan **satu instance
induk untuk seluruh pad**, sublane MIDI per suara dan editor drum satu baris.
Pengguna melaporkan RAM sekitar 3,7 GB, kebutuhan SKIP pada setiap pad dan
ribuan underrun pada desain satu-instance-per-pad 0.18. Pad sekarang mengirim
MIDI ke kit yang sama; menekannya tidak menambah track atau memuat plugin lagi.
Per-pad efek dan preset tone ditunda sesuai permintaan pengguna. Angka RAM dan
underrun sesudah perubahan memerlukan pengukuran session/perangkat pengguna;
perubahan arsitektur sendiri belum membuktikan hasil angka tersebut.

MT free tetap memerlukan SKIP sekali untuk instance kit yang baru, lalu semua
pad memakai instance itu. Reload project/instrumen dan render offline dapat
membuat instance baru. Audio nyata setelah SKIP dan audio offline free masih
memerlukan verifikasi pengguna. MIDI/source/state lama tetap tersimpan;
project rack 0.18 dimigrasikan di memori dan state plugin pad diarsipkan tanpa
memuatnya. File lama tidak diubah sampai Save menulis format 3, didukung 0.19;
project biasa tetap format 1. Lihat [external drum pads](EXTERNAL_DRUM_PADS.md).

Mode recording latency rendah otomatis tetap opt-in:
selama ada track armed, efek native spectral dengan latency tinggi dibypass
sementara pada graph live. Rack tersimpan, rekaman dry dan render offline tetap
memakai pengaturan asli; disarm memulihkan edit terbaru. Cadangan playback,
drain capture saat Stop, monitoring sejajar dan koreksi residual take tetap
tersedia. Fondasi Master Assistant/Auto Master dan export
stems/generated parts serta render HQ tersedia. Piano roll 88 tuts mulai C0,
Mix Assistant dan Auto Mix tetap tersedia pada DAW native Windows.
Nama produk masih sementara. Noctave Synth dan Noctave Drums adalah instrumen bawaan; VST3 eksternal
yang diinstal pengguna menyediakan suara tambahan. Binary plugin, preset
berlisensi, dan sample library pihak lain tidak dibundel.

## Issue terbuka yang ditunda

### AUDIO-001 — Input mic dan gitar DS-ORCA belum terpisah

- Status: **terbuka, investigasi ditunda atas permintaan pengguna** (9 Oktober 2026).
- Perangkat: DS-ORCA MK2; mic XLR di Input 1, gitar listrik di Input 2 dengan
  mode Instrument/Hi-Z. Pengguna memakai ASIO4ALL dan melaporkan bahwa Ableton
  dapat merekam Input 2 sebagai gitar saja.
- Gejala: memilih source mono Input 1 atau Input 2 di DAW belum menghasilkan
  pemisahan mic/gitar yang diharapkan. Setelah mencoba paket 0.3.7 dan mengubah
  pengaturan, pengguna menyatakan masalah tetap terjadi.
- Dampak: sumber fisik yang dipilih belum dapat diandalkan untuk merekam mic dan
  gitar secara terpisah. Implementasi source per track dan WAV mono sudah ada,
  tetapi tidak dianggap menyelesaikan kasus perangkat ini.
- Bukti: tes routing dengan sampel berbeda dan tes batch WAV mono lulus;
  diagnostik monitoring juga tidak mencatat drop. Hasil itu memverifikasi jalur
  software dan kestabilan callback, bukan keberhasilan pemisahan sumber fisik.
- Penyebab: **belum dipastikan**. Jangan menyimpulkan bahwa perangkat selalu
  mencampur kanal, karena pemisahan berhasil di Ableton menurut pengguna.
- Syarat penutupan: pada perangkat pengguna, rekaman mono Input 1 hanya berisi
  mic, Input 2 hanya berisi gitar, dan dua track armed dengan source berbeda
  menghasilkan dua take yang terpisah. Konfirmasi pengguna diperlukan.
- Tindak lanjut: tidak meneruskan perubahan driver/routing untuk issue ini
  sampai pengguna meminta investigasi dilanjutkan.

## Fitur planning yang belum selesai

Acuan: `NOCTAVE_LAB_PLAN (2).md`, terutama phase plan pada Bab 55 dan prioritas
pengembangan pada Bab 62. Checklist rencana asli bukan tracker implementasi;
status berikut dicocokkan dengan kode DAW dan workspace Ecosystem saat ini.

Urutan pekerjaan aktif setelah routing 0.28, di luar MIDI-001, AUDIO-001 dan
AUDIO-002 yang sedang ditunda:

1. Meter playback stereo per track dan bus; Master dan input armed sudah
   memiliki meter, sementara meter channel playback masih belum tersedia.
2. Automation volume/pan/send/FX mengikuti timeline atau section. Tempo
   automation sudah ada; Auto Mix masih mengubah mixer global.
3. Aransemen lanjutan: melodi, orkestrasi dan performansi drum di atas fondasi
   Harmony/Bass/Starter drums yang sudah tersambung.
4. Perbandingan reference track serta pematangan hasil mix/master dan limiter.
5. Isolasi crash plugin dan general instrument multi-output. Ini berbeda dari
   melanjutkan investigasi BBC multi-instance yang ditunda.

- **Raw Idea/Humming lanjutan — Phase 5–6 dan 11: sebagian.** Rekaman, role,
  transkripsi pitch monofonik, Hz/periodicity per not dan segmentasi frasa
  tersedia. Interpretasi per take tersimpan, dengan Exact/Balanced/Loose,
  lock seluruh hasil/pitch/ritme, A/B Raw–MIDI satu take, section context dan
  apply ke MIDI tanpa menimpa edit lama. Bass mempunyai pemetaan octave;
  Rhythm Guitar menjadi referensi contour monofonik. Koreksi pitch/timing/velocity
  serta lock individual not/frasa tersedia. Transkripsi polifonik,
  gitar polifonik/strum masih lanjutan. Humming interpreted dapat menjadi reference
  contour/ritme Bass harmony-aware dengan strength, lock dan provenance. Drum
  capture terkalibrasi tersedia sebagai evidence terpisah; bukan pitch palsu.
- **Raw Idea Harmony Fusion — Phase 7: fondasi native tersedia.** Analisis stack
  pilihan/range berjalan di worker; evidence pitched diselaraskan menurut
  clip start + beat lokal. Discover membandingkan 24 key major/minor dan tiga
  alternatif; Follow memakai chord aktual. Compatibility per layer, koreksi,
  audition dan Apply chord/MIDI tersedia, menghormati lock serta sumber asli.
  Ranking masih heuristik; rhythm/drum alignment dalam fusion dan polyphonic
  audio masih lanjutan, sementara Rhythm Capture mempunyai kalibrasi terpisah.
- **Noctave Harmony — Phase 8: fondasi native tersedia.** Generate key/genre/mood/
  complexity/creativity/section span, seed u64, tiga alternatif, voicing,
  Roman numeral, explanation, correction/transpose, chord lock dan partial
  regeneration tersedia. Kandidat tetap transient sampai Apply satu Undo.
  Dorian/Mixolydian/Lydian manual dan profil Japanese math rock tersedia sejak
  0.27.0; deteksi modal otomatis dan cakupan subgenre/regional/era lain masih lanjutan. Metadata
  section tersedia lewat Song, tetapi belum mengendalikan seluruh pilihan style
  dalam generator Harmony langsung.
- **Song Structure Composer — Phase 9: fondasi native tersedia.** Section mempunyai
  energy/tension/complexity/familiarity, bass/drum activity, ending, parent,
  seed dan variasi. Lock section melindungi move/trim/rename/delete. Duplicate
  Exact/Small/Moderate mempertahankan sumber; Reharmonize/New Function menghasilkan
  chord dan MIDI nyata. Energy/bass activity mengendalikan Bassline. Drum activity
  mengendalikan density/velocity tambahan Rhythm Assist/Style; generasi struktur
  lagu penuh masih lanjutan; drum sound engine native tersedia.
- **Bassline Engine — Phase 10: fondasi native tersedia.** Tiga alternatif seeded
  mengikuti chord nyata dengan roots/chord tones/passing/chromatic approach,
  groove/syncopation/fill, register/leap/string playability dan tujuh profil genre.
  Preview mempertahankan UUID/state VST, Apply membuat alternatif MIDI baru satu
  Undo. Clip/Raw Idea lock dan locked rests dipertahankan. Lock individual not
  MIDI belum ada. Reference humming memakai pitch detector aktual yang sudah
  tersedia, mengikuti contour/ritme dan constraint harmoni/register/leap.
- **Rhythm Capture dan Rapid Kick/Breakcore — Phase 12–13: fondasi native tersedia.**
  Acoustic onset/FFT features, kalibrasi empat contoh per Kick/Snare/Hat, similarity/
  ambiguity/Unknown, timing/velocity, corrections dan raw evidence terpisah tersedia.
  Literal/Quantized/Assist/Style Transform, humanize/swing, lima profil termasuk
  Metal/Breakcore, seed, 16th/32nd/triplet/sextuplet, rapid count correction serta
  lane/span/bar rests lock tersedia. Section drum activity/energy memengaruhi
  pengembangan aktual. MIDI output/audition/new-layer Apply satu Undo terhubung.
  Detector v2 memakai energy AC per kanal serta menghapus offset DC sebelum
  onset/FFT, menjaga take pelan dan stereo berlawanan polaritas. Evidence v1
  tetap tersimpan, tetapi membutuhkan Analyze dan kalibrasi ulang. Classifier
  masih kalibrasi eksperimental; corpus voice/mic luas, polyphonic
  drum separation dan sample-chop map belum tersedia.
- **Instrumen native — Phase 4/14/15: sebagian.** Noctave Synth tersedia dengan
  32 voice, dua oscillator wavetable bandlimited/morph, sub/noise, resonant filter,
  amp/mod ADSR, LFO, empat modulation route, MIDI controller dan 10 preset.
  Editor visual, serialisasi/import/export preset, playback/live MIDI,
  Harmony/Bass/Idea preview, WAV/offline render dan Auto-Freeze terhubung.
  DSP synth tidak mengalokasikan memory atau mengambil lock saat process.
  Noctave Drums menyediakan 12 piece, 10 preset genre, resonansi head/air,
  snare wire responsif, hingga 256 mode cymbal, timbre velocity, variasi
  antarhit, hi-hat choke dan room stereo. Kick mempunyai low-mid impact dan
  beater transient. Ilustrasi kit mempunyai satu ride dengan zona bell/bow.
  Editor playable kit, per-piece control, preset JSON, Rhythm audition/Apply,
  WAV dan pre-FX Freeze tersedia. Sintesis ringkas ini mendekati karakter
  akustik; validasi subjektif terhadap kit nyata, brushes, posisi pukulan,
  bleed/microphone routing dan multi-output stems masih lanjutan.
- **Native DSP dan mode recording lanjutan — Phase 16/18: sebagian.** Gain,
  preset input, EQ 8 band, reverb/delay/chorus, compressor, saturation, limiter
  serta Distortion, Overdrive, Fuzz, Super Thin, Guitar Focus, Guitar Denoise,
  Pitch Shift dan rantai
  track/master sudah ada. Guitar Focus menambah pre-drive EQ/trim dengan respons
  DSP aktual; recipe Shoegaze Clarity mengganti rack track satu Undo tanpa
  mengubah sumber. Guitar Denoise mengurangi noise per frekuensi saat not tetap
  dimainkan, dengan hum 50/60 Hz, smoothing dan proteksi transient; perintah
  Add Guitar Denoise first mempertahankan rack sebelumnya sebagai satu Undo.
  Pitch Shift memakai peak phase locking, koreksi envelope dan proteksi onset,
  dengan Quick 1280 frame/Live 2304 frame/Detail 4096 frame serta kompensasi
  playback/ekspor. Quick lebih responsif tetapi pitch chord rendah rapat dapat
  meleset; Live mempertahankan analisis panjang dengan output crop pendek.
  Add Clear Octave before drive mempertahankan rack lama sebagai satu Undo.
  Bank berisi 62 preset; semua 16 efek punya editor visual, termasuk Stereo Width.
  Monitoring wet melewati efek sementara
  WAV capture tetap dry. Mode recording otomatis opt-in membypass Pitch Shift
  non-neutral dan Guitar Denoise aktif pada track/master selama ada track armed,
  termasuk backing yang dapat menambah kompensasi graph. Rack/Undo tidak berubah
  dan edit terbaru dipulihkan saat disarm; export/analisis/A-B memakai rack penuh.
  EQ, drive dan reverb tetap aktif. Buffer perangkat dan cadangan playback tidak
  diubah otomatis. Amp/cab guitar dan workflow reamp khusus masih lanjutan.
  Koreksi residual penempatan take manual (Bab 36) tersedia, snapshot per batch
  dan hanya mengubah metadata clip. Kalibrasi hardware round-trip otomatis
  belum ada; bug pemisahan perangkat tetap terpisah sebagai AUDIO-001.
- **Auto-Freeze & Cache — Phase 17: fondasi per track tersedia.** Opt-in idle,
  background render serial, invalidation/cancel/retry, persistent/session storage,
  promotion saat Save, budget admission dan cleanup verified owned files tersedia.
  Cleanup manual melindungi current/history/redo/clipboard; normal close mengakhiri
  cache sementara sambil menjaga semua WAV source. Recovery mengarantina data yang
  tidak bisa diverifikasi. Eviction berjalan lewat cleanup eksplisit, tidak saat
  pengguna mengedit. Granularity clip/section dan cache sharing/dedup belum ada.
- **Mix Assistant / Auto Mix — Phase 19–20: fondasi native tersedia.** Analisis
  offline 48 kHz mengukur RMS/active RMS, integrated LUFS gated, sample peak,
  crest, correlation/width dan delapan band spektrum kasar. Evidence overlap
  simultan menghasilkan saran gain/EQ/compression/pan dengan alasan, lock
  kategori, A/B sementara, Apply satu Undo dan Reset yang menjaga edit clip
  sesudahnya. Auto Mix merender dan mengukur ulang Natural/Punchy/Wide melalui
  graph DSP aktual, dengan score heuristic dan context energy/section. Fokus
  section tetap mengubah mixer global, tanpa automation per section. Range
  maksimal 120 detik dalam 20 menit pertama; Auto Mix maksimal delapan section
  beririsan. True peak, meter playback per track, reference comparison,
  learned style models dan optimasi perceptual berulang masih lanjutan.
- **Master Assistant / Auto Master — Phase 21–22: fondasi native tersedia.**
  Analisis stereo 48 kHz, LUFS gated, sample peak dan estimasi reconstructed peak
  FIR 4× tersedia. Dynamic/Balanced/Loud/Aggressive menawarkan EQ/comp/saturation
  opsional/stereo/drive/limiter sesuai evidence dan lock. Kandidat dirender dan
  diukur ulang; overshoot dapat memicu trim akhir dan render kedua. A/B transient,
  Apply satu Undo dan Reset yang menjaga edit track/clip tersedia. Estimator belum
  tersertifikasi; limiter native tetap sample-peak. Range maksimal 120 detik
  dalam 20 menit pertama mengarahkan rantai global. Reference comparison dan
  validasi translation subjektif lintas materi/perangkat masih lanjutan.
- **Export — Phase 23: fondasi native tersedia.** WAV stereo PCM24, MIDI,
  stems float32 sejajar dengan post-track FX/fader/pan tanpa master processing,
  dan individual generated track WAV/MIDI dengan provenance tersedia. HQ
  merender ulang seluruh graph 2× rate tanpa cache lalu FIR downsampling;
  Draft memakai rate delivery/cache valid. Bundle dipublikasikan setelah semua
  file dan manifest berhasil, bisa dibatalkan dan menjaga source/destination lama.
  FLAC/format tambahan masih lanjutan. Lihat `MASTERING_EXPORT.md` untuk batas.
- **Integrasi Noctave native dan plugin — Bab 2.2/50–53, Phase 24: sebagian.**
  Ecosystem mempunyai core/tone Bass dan Guitar serta beberapa fungsi DSP.
  Lab mempunyai Synth/Drums bawaan serta mengakses sound instrument melalui VST3; Harmony/Song/Bass/Rhythm adalah
  engine komposisi native. Fondasi Mix Assistant/Auto Mix tersedia; Master
  Assistant/Auto Master tersedia sebagai fondasi. Seed generator Harmony tersimpan, tetapi hierarchy seed dan
  generation state lintas engine belum ada. VST3 scan/state/editor/latency sudah
  tersedia; isolasi crash DSP masih perlu host process terpisah. CLAP adalah
  opsi masa depan dalam planning, bukan syarat untuk menyelesaikan MVP awal.

Jika AUDIO-001 tetap ditunda, fondasi prioritas Auto-Freeze, Song Structure,
Bass, Humming refinement dan Rhythm/Rapid extensions sudah tersambung. Tahap
berikutnya mencakup quality refinement pada corpus voice/rhythm, validasi
translation mastering dan fondasi audio/recording lanjutan. Mastering dan
export Phase 21–23 sudah tersambung sebagai fondasi native. Noctave Synth,
Procedural Drums, Mix Assistant dan Auto Mix tersedia.
Implementasi
fondasi ini belum menutup seluruh quality gate dan fitur besar pada planning.

## Alur yang sudah diimplementasikan

- MT-PowerDrumKit external pads: identitas memakai processor class ID yang
  dikenal, dengan label MT MIDI 36 = C1 dan MIDI 60 = C3. Create menyediakan
  17 pad default dan lane tambahan untuk pitch MIDI sumber. Seluruh lane hanya
  memuat MIDI; satu instance MT pada induk menerima semua pukulan. Pad tap
  tidak menambah track/plugin. Sublane tampil di bawah drum induk, dengan editor
  satu baris untuk menggambar, mengubah velocity dan durasi pukulan.
  Source MIDI/state tetap tersimpan tanpa playback ganda; gain/pan/FX induk
  memproses satu kit. Mute/solo lane mengatur MIDI, sedangkan gain/pan/FX pad
  lama tidak diproses dan dipertahankan sebagai metadata pemulihan. Per-pad
  preset tone ditunda. Restore lanes from source mengganti MIDI secara eksplisit
  satu Undo, menghormati clip lock/replacement guard dan menyimpan metadata lama.
  MIDI hasil edit 0.18 tetap tersimpan; playback lane memakai suara yang dipetakan.
  Note/CC/bend dan recording diarahkan ke instrumen induk. Source+lane yang
  sama-sama armed dideduplikasi; batch take pada beberapa lane satu Undo.
  File `.pdkmap`, plugin dan sample vendor tidak diubah atau dibundel.
  Create/migrasi menaikkan format menjadi 3; project 0.18 valid dimigrasikan
  di memori, state plugin child diarsipkan dan Auto-Freeze kit/lane dimatikan.
  Project tanpa rack tetap format 1. Stems memakai satu track drum bersama.
  Out 1 diperlukan; seluruh pad kini berbagi state choke internal MT.
  Render baru yang dipicu not namun tetap diam pada MT mengembalikan error
  inisialisasi/mapping, bukan hasil audio sukses. Detail dan batas SKIP/offline
  ada di [external drum pads](EXTERNAL_DRUM_PADS.md).

- Mix Assistant: range bar/custom/loop atau section, scope saran per track/all
  audible, target sample peak −24 sampai −1 dBFS dan pengukuran post-track
  FX/fader/pan serta post-master FX sebelum output clamp. Integrated LUFS
  tersedia pada 48 kHz dengan K weighting, block 400 ms/step 100 ms dan gate
  −70/−10 LU; silence dan range terlalu pendek tidak diberi LUFS palsu.
  Spectrum delapan band dan masking simultan adalah diagnostic kasar.
  Gain/EQ/Compression/Pan lock per track/master tetap menyimpan evidence
  masalah yang dilindungi. Original/Suggested memakai graph sementara;
  Apply selected satu Undo. Reset hanya mengembalikan mixer, mempertahankan
  clip/not yang diedit sesudah Apply dan menolak overwrite mixer/lock yang
  diubah manual. Feedback Reset tampil pada kedua panel assistant.

- Auto Mix: Natural memakai gain/EQ cut lebih kecil; Punchy menambah compression
  terukur bila memenuhi syarat, tanpa makeup gain; Wide menambah pan ringan
  untuk pasangan sempit yang memenuhi syarat. Semua memakai kanal audible,
  termasuk bila scope Mix Assistant hanya satu track. Range/target mengikuti
  Mix Assistant atau focus section. Baseline dan setiap kandidat dirender
  aktual; kebutuhan trim setelah rack master diperiksa melalui render ulang.
  Headroom/masking/dynamics/phase/intent membentuk score heuristic 0–100,
  dengan 40% kontribusi section bila ada; score bukan prediksi selera.
  Section loudness memulai filter/gate baru pada batas section, memakai audio
  callback yang sama. Mixer tetap global untuk seluruh lagu. A/B, Apply satu
  Undo dan Reset terhubung; kandidat/report/worker transient. Signature
  file/mixer/lock/tempo/section melindungi stale result, Cancel tidak menerapkan
  perubahan parsial. Batas 120 detik/20 menit/delapan section menjaga pekerjaan
  render. Detail di [Mix Assistant dan Auto Mix](MIX_ASSISTANT.md).

- Harmony native: Discover/Generate/Follow Existing dengan tiga kandidat,
  24 tonal center major/minor, compatibility heuristic per layer, genre/mood,
  seed u64, section/range, Roman numeral, explanation, correction dan transpose.
  Generation berjalan di worker dan stale/cancelled jobs tidak menimpa state.
  Preview menggunakan instrument track yang sama, mempertahankan seluruh
  UUID/plugin/effects/cache lalu kembali ke checkpoint. Apply mempertahankan
  locked chords dan bagian di luar range, membuat MIDI alternatif baru dan
  optional source-linked accompaniment dalam satu Undo. MIDI lama/WAV utuh.

- Efek gitar native: Distortion dengan bass tightening/presence/gate,
  Overdrive dengan asymmetric clipping dan bite, Fuzz dengan bias/envelope
  sag, serta Super Thin dengan high-pass bertingkat, focus resonan dan edge.
  Guitar Focus menambah high-pass/body EQ, upper-mid Definition, pre-drive
  trim dan mix linear untuk menjaga detail sebelum drive. Recipe track
  Shoegaze Clarity memakai Focus → Glass Wall distortion → cleanup EQ;
  penggantian rack eksplisit satu Undo mempertahankan clip/WAV dan master.
  Nonlinear core memakai oversampling 4× tanpa alokasi di process; dry/wet
  sejajar 16 frame, dengan kompensasi track/master untuk export dan preview.
  Guitar Denoise memakai FFT 512/sqrt-Hann/hop 128, gain per bin menyerupai
  Wiener, smoothing dan proteksi onset. Noise floor manual mengendalikan
  pengurangan; bentuk noise diperkirakan dari input pelan selama runtime,
  melewati digital zero dan tidak disimpan sebagai profil proyek. Hum Off/50/60
  memakai satu notch sempit pada fundamental; harmonik atas tidak diberi notch
  otomatis karena dapat berimpit dengan not gitar. Setelah 128 sampel input
  persis nol berturut-turut, hanya state hum dikosongkan untuk padding digital;
  buffer spectral dan sustain nonzero tetap diproses. Latensi
  denoise 512 frame (10,67 ms pada 48 kHz) disejajarkan dengan dry/wet dan
  diperhitungkan saat playback/ekspor; Mix 0 atau bypass memberi dry tanpa
  latensi denoise. Add Guitar Denoise first menambah satu efek sebagai satu
  Undo, mempertahankan rack/source/master; denoiser yang ada dipilih tanpa
  duplikasi. Efek dapat mengurangi noise stasioner saat gitar dimainkan tetapi
  tidak menjamin pemisahan sempurna atau mempertahankan seluruh frekuensi
  gitar bila noise tumpang tindih. Visualnya menunjukkan konfigurasi.
  Bank original berisi 59 preset, termasuk enam Pitch Shift, enam Guitar Focus, enam Guitar
  Denoise dan tujuh Distortion, dengan Modern metal, Djent, Shoegaze dan Post rock.
  Seluruh lima belas efek mempunyai visual parameter:
  EQ response, reflection field, echo trail, modulation orbit,
  dynamics curve, clipping shape, spectral window atau gain transform.
  Rotary controls mendukung value entry, Shift fine, keyboard, double-click
  reset dan Undo. RESPONSE SKETCH merupakan ilustrasi, bukan analyzer live.
  Guitar Focus memakai FILTER RESPONSE dari DSP aktual termasuk dry/wet/trim
  pada sample rate aktif; ruler trim menampilkan konfigurasi, bukan level live.
  Efek membentuk sinyal yang ada, tanpa rekonstruksi pickup atau detail yang
  sudah hilang dalam clipping WAV. Wall of Light dan project lama tidak
  diubah otomatis.

- Raw Idea: snapshot per clip audio pada layer Idea, dengan sumber WAV tetap
  utuh, raw detected notes, frequency/periodicity per not dan phrase boundaries.
  Exact mempertahankan timing detector, Balanced membersihkan sebagian timing
  ke grid 1/16 dan Loose memakai grid 1/8 tanpa menciptakan harmoni. Bass
  memetakan pitch class ke register 28–55 dengan pilihan octave; evidence asli
  tetap terpisah. Rhythm Guitar dapat dianalisis sebagai pitched reference.
  Strength memakai evidence cached, whole/pitch/rhythm locks mempertahankan
  hasil, dan context section tidak memindah sumber. Raw/MIDI A/B mengisolasi
  satu versi pada window sumber yang sama, berakhir melalui worker audio dan
  memulihkan checkpoint serta proyek utama. Apply membuat alternatif MIDI
  dengan provenance dan instrument audition bila tersedia, sebagai satu Undo.
  Snapshot disimpan/recover/Save As; geometry/tempo/role/sumber yang berubah
  memerlukan analisis ulang, sementara edit clip lain atau mixer tidak.

- Browser folder: Noctave Synth bawaan dan Instruments/VST3 menurut vendor, Audio Effects menurut
  kategori, EQ/Mastering dan Project Files menurut track, dengan pencarian.
  Drag instrumen tetap memakai host VST3. Drag efek menambahkan processor ke
  track, channel strip atau rack master; library tidak memindahkan file di disk.
- Effects rack: tab di samping editor Clip/Instrument dengan kartu horizontal,
  target track/master, drag urutan/transfer, bypass/delete, parameter dan
  Undo/Redo. EQ parametrik delapan band mempunyai grafik respons yang bisa
  didrag serta frequency/gain/Q/filter dan enable setiap band. Efek stereo
  native lainnya: Reverb, Delay, Chorus, Compressor, Saturation, Limiter dan Gain.
  Efek tersimpan dalam project versi1 dengan default kosong untuk file lama.
  Track FX diproses sebelum fader/pan; master FX sesudah master gain. Rantai
  berlaku untuk audio/Idea/MIDI, audition VST dan export WAV beserta tail efek.
  Freeze tetap pre-effect sehingga efek diterapkan sekali saat cache diputar.
  Live audio dengan FX aktif memakai render worker; rantai kosong/bypass tetap
  memakai dry monitoring callback. Master Assistant/Auto Master menyediakan
  kandidat terukur dan A/B selain rack EQ/Compressor/Limiter manual. LUFS,
  sample peak dan estimasi reconstructed peak FIR tersedia; limiter true-peak
  dan sertifikasi meter masih lanjutan.

- Arrange: track audio/MIDI/idea, seleksi kotak/grup dengan Cursor, menu klik
  kanan add track/import/section/chord, section lagu, zoom, snap, playhead, loop,
  metronome, edit nama, gain/pan/mute/solo, arm dan input monitoring.
  Ctrl+wheel melakukan zoom waktu di cursor; tinggi track bisa di-drag pada
  batas bawah. Geometry clip/transfer mengikuti tinggi masing-masing track.
- Harmony lane: anotasi akor manual yang tersimpan dalam proyek. Section/chord
  memiliki form bar yang dapat diketik; region pada ruler master bisa dipindah
  dan di-resize dari kedua sisi, termasuk meter selain 4/4. Harmony native
  menyediakan Discover/Follow/Generate serta tiga alternatif untuk review/Apply.
- Clip: pindah, trim, split, duplicate, lock, delete, undo/redo; sumber audio
  dan not tetap disimpan saat clip dipotong. Ctrl+C/X/V dan menu seleksi tersedia
  pada clip maupun not; paste tepat di playhead tanpa snap, menjaga offset
  grup, velocity, fingering dan sumber trim, dengan satu Undo per operasi.
- MIDI: piano roll, draw/move/resize, velocity, quantize, transpose, piano
  layar, keyboard komputer, input MIDI fisik, sustain dan controller/pitch bend.
  Seleksi kotak/modifier, group move, kedua tepi resize, batch delete, audition
  ketika transport berhenti, serta satu undo per gesture tersedia di editor.
  Playhead mengikuti posisi clip; tuts menyala dari controller, keyboard komputer,
  mouse dan sustain. Scroll manual menunda auto-follow selama 2 detik.
  Ctrl+wheel di tuts mengubah pitch zoom; di grid not mengubah time zoom.
- String roll: dropdown All strings/senar spesifik pada Noctave Bass/Guitar;
  detail senar mempunyai 25 baris fret 0–24 dengan pitch sesuai tuning asli.
  Draw mengikuti fret baris; drag vertikal detail mengubah fret pada senar yang
  sama, overview mengubah senar. Label fret/pitch, resize dua tepi, seleksi kotak, Delete,
  Quantize, Undo, audition, not live, playhead dan preview take yang sama.
  Bass terpasang memiliki 5 senar; Guitar memiliki 7 senar Drop G. State native
  yang ditangkap memulihkan tuning, tanpa mengubah pitch/velocity MIDI.
  Controller instrumen string hanya menerima pitch senar yang dihubungkan;
  pilihan tersebut tetap aktif lintas track/tab Mix/Ideas/Settings/Piano roll
  dan editor tertutup. All strings memutus koneksi. Track tidak perlu armed
  untuk audition; rekaman tetap hanya pada track armed. String roll mempunyai
  slider/zoom/navigasi waktu sendiri; klik/drag ruler mengatur playhead lagu.
  Metadata senar/fret rekaman mengikuti fokus. Instrumen MIDI biasa tetap menerima
  rentang penuh. Not yang tidak bisa dipetakan tetap tersimpan di piano roll;
  tuning tinggi dibatasi pitch MIDI 127, tanpa overflow atau penulisan ulang not.
- Rekaman: count-in satu bar sesuai BPM/meter, dengan klik wajib meski metronome
  playback mati. Capture WAV disiapkan sebelum hitungan dan dimulai oleh worker
  pada boundary audible; timestamp input membuang sampel sebelum aba-aba selesai.
  Track frozen disiapkan sebelum count-in dan dipulihkan ketika dibatalkan.
  Seluruh track Audio/Idea yang armed direkam serentak; MIDI armed dapat ikut
  dengan count-in yang sama. Source Input 1/2 menulis WAV mono float32, Stereo
  menulis WAV dua channel. Penulisan WAV dilakukan di worker, dengan deteksi
  queue overflow dan finalisasi take sebelum ganti sesi.
  Clip/not MIDI dan clip audio/waveform sementara terlihat dan memanjang
  pada masing-masing lane selama capture. Waveform pelan diperbesar hanya secara
  visual sampai 64×. Track dan posisi rekaman dibuka di viewport; seluruh take
  Audio/Idea dari satu sesi masuk ke proyek sebagai satu perubahan Undo saat selesai.
  MIDI biasa yang armed merekam bersama; instrumen string mengikuti fokus senar
  dan pitch yang aktif. Sequencer dan cache lama pada track capture
  dibisukan sementara; input live tetap terdengar. Take berisi not mengganti
  seluruh clip MIDI yang overlap, take kosong mempertahankan clip lama, dan
  Undo memulihkan seluruh track sekaligus. Bagian lain serta audio tetap utuh.
- File: impor WAV PCM/float dan Standard MIDI, ekspor MIDI dan WAV stereo,
  save atomik, backup, recovery berkala, Save As yang menyalin aset sumber.
- VST3: scan folder standar/tambahan, class metadata, probe dengan timeout di
  child process, instrument DSP, parameter generik dengan pencarian dan reset,
  editor native Windows, simpan/pulihkan state, kompensasi latency.
  Drag instrumen ke MIDI/area kosong atau double-click memuat dan membuka editor
  setelah instrumen siap; track dipilih dan di-arm otomatis.
  Kartu nama/vendor VST mengikuti pointer dan muncul dengan animasi saat drag.
  Controller dan jendela native memiliki thread owner terpisah dari render DSP.
  Dispatch paint/timer tidak memegang mutex processor dan tidak berjalan pada
  deadline audio; feedback rutin ke engine dibaca tanpa menunggu event loop UI.
- Ideas: rekaman per role, analisis pitch monofonik lokal, confidence/warnings,
  audition pitch melalui VST3, apply ke MIDI baru dengan tautan sumber. Analisis
  dapat dibatalkan; audio sumber dan interpretasi sebelumnya tetap tersimpan.
- Freeze: cache turunan float32 yang menyimpan headroom; perubahan sumber,
  not, BPM atau state membuat cache tidak berlaku. Gain/pan tetap live.
- Tail ekspor menerima minimum 2 detik, mengikuti laporan plugin hingga 30 detik;
  tail infinite dibatasi 30 detik. Ekspor frozen mempertahankan tail cache penuh.
- Mix: channel strip vertikal, source instrument slot, fader dB yang bisa di-drag
  atau dikontrol keyboard, gain/pan numerik, mute/solo/arm/monitor, inspector
  yang dapat dibuka, serta master stereo yang tetap terlihat ketika channel
  digeser. Channel strip Audio/Idea mempunyai source sendiri; meter input track
  mengikuti source tersebut sebelum processing. Master memakai meter perangkat.
- UI: Arrange, Ideas dan Mix, browser instrumen, panel clip/instrument,
  dialog audio/MIDI, command search, shortcut dan layout laptop.
  Toolbar/track memakai ikon vektor; editor pitch dan waktu dapat di-zoom/Fit.
- Close: finalisasi take dan pemeriksaan state instrumen, lalu Save/Don't Save/
  Cancel untuk perubahan yang belum disimpan. Save gagal mempertahankan sesi.
  State check macet menawarkan pilihan setelah 3 detik; shutdown plugin juga
  memiliki batas tunggu. Recovery berkala tetap terpisah dari Save.
- Audio: suara live dan sequencer memakai voice ID terpisah. Edit clip tidak
  membuang event live atau memicu ulang seluruh akor. Stop melepas suara/pedal
  tanpa reset gain/expression; audition drag dibatasi satu pitch baru per 60 ms.
- Transport: setiap Play (termasuk setelah Pause) mulai dari checkpoint
  mouse/default0. Space tetap berfungsi setelah mengubah fader Mix.
  Pause menahan cursor; Play berikutnya kembali ke checkpoint. Stop juga kembali
  ke checkpoint tersebut. Cursor dikompensasi menurut tempo dan loop yang aktif. Home meresetnya. Checkpoint tidak dapat dipindah saat record.
- Performance: CPU/RAM proses DAW dibaca via Win32 setiap detik tanpa thread baru.
  CPU dinormalisasi seluruh logical processor; RAM working set termasuk VST.
  Sampel gagal/belum ada ditampilkan sebagai unavailable, bukan angka nol palsu.

- Audio input: source stereo/mono Input 1/2 tersimpan per track Audio/Idea,
  mendukung Undo/Redo dan selector di Arrangement/Settings/Mix. Track lama tanpa
  source dimigrasi sekali dari default global yang tersimpan; track baru memakai
  Input 1. Raw default tanpa filter/gate DAW, Noise Isolated opt-in (high-pass
  80 Hz dan expander maksimum 12 dB) serta gain manual memproses capture bersama
  sebelum routing source track. Input mentah dan hasil gain mempunyai indikator
  clipping terpisah. Meter perangkat membaca kedua channel mentah, sedangkan
  meter selected track hanya mengikuti source track itu.
  Kanal yang tidak disediakan driver ditandai unavailable. Capture WAV menguras
  input terpisah dari output. Raw pada gain 0 dB mempertahankan sampel tanpa
  arithmetic gain, termasuk noise dan suara sangat pelan; pergantian preset dan
  pengaturan callback tidak memotong sinyal Raw. WASAPI RAW diterapkan sebelum
  query format dan melewati processing suara Windows yang dapat di-bypass.
  RAW yang ditolak dilaporkan, tidak diubah menjadi processed mode diam-diam.
  Compatibility mode tanpa RAW tersedia secara eksplisit. Periode actual/minimum
  driver dan status RAW diterima terlihat di pengaturan.
- ASIO: backend ASIO/ASIO4ALL v2, satu driver untuk capture/playback, control
  panel native, nama channel driver, pasangan channel input/output yang bisa
  dipetakan, serta sample rate/buffer aktual. Format PCM 16/18/20/24-bit dalam
  container 32-bit diterjemahkan dengan skala yang benar. Ganti backend/device
  terkunci saat recording; driver yang tidak menyediakan channel tidak dipalsukan
  menjadi input fisik lain. Hanya driver terpilih yang dimuat; data
  `ASIODriverInfo`, termasuk `sysRef`, diinisialisasi sebelum `ASIOInit`.
  Peta Input 1/2 memilih channel driver bersama; source rekaman dipilih per track.
- Monitoring: dry input WASAPI dan ASIO diteruskan dari callback capture ke
  callback output, terpisah dari render worker/VST3 dan antrean sequencer.
  Suara input tetap dapat lewat ketika DSP worker terlambat; Arm/Monitor,
  mute/solo, gain/pan track dan master tetap berlaku. Ini monitoring software,
  bukan direct monitoring fisik interface. WASAPI memakai buffer terbatas,
  preroll dan interpolasi drift clock, dengan periode engine yang tetap sesuai
  hasil negosiasi. Timestamp playback memakai padding yang sudah mengantre,
  bukan ruang buffer kosong. Sampel take tetap disimpan melalui antrean capture asli dan tidak
  mengikuti resampling/trim penyangga monitoring. Callback dan render worker
  memakai prioritas audio Windows. Panduan ada di [Audio input](AUDIO_INPUT.md).

- Tempo lane: point BPM di bawah Harmony, drag waktu/tempo, input bar/BPM,
  Step atau Smooth ramp ke titik berikutnya, double-click/+Point, delete dan
  Undo per gesture. Point tersimpan dalam project versi1; file lama tetap bisa
  dibuka. Waktu dihitung memakai integral/inverse analitik, memengaruhi MIDI,
  audio, metronome, loop, timestamp capture, ekspor WAV dan conductor MIDI.
  Plugin menerima beat musikal aktual dan BPM blok. Audio tidak time-stretch;
  move/paste/trim/split/analisis/freeze mempertahankan detik sumber.
  BPM/meter/point tidak bisa diedit selama count-in atau rekaman.

## Verifikasi

### 0.20 — efek audio sublane pada satu MT

Suite seluruh target/feature lulus: 895 tes rutin (766 library, 106 aplikasi,
21 integrasi dan 2 example). Clippy bersih untuk seluruh target/feature dan
konfigurasi default. Regresi PCM memeriksa Snare full-wet tanpa mengubah Kick,
penjumlahan delapan output sekali, urutan subgroup/root, bypass, tail yang
bertahan setelah edit fader, kompensasi latensi FFT, mode recording, cache
yang mencakup efek subgroup, dan fallback cache tanpa latensi ganda. Tes model
serta pointer UI memeriksa output/channel unik, format 4, efek arsip opt-in,
linked voices, batas tujuh output, pelepasan/pemakaian ulang bus, lane yang
hilang/diganti, penghapusan owner dan Undo.

Tiga regresi MT terpasang dijalankan pada build optimasi. Uji engine memakai
17 pad, 2.000 ketukan (1.000 dengan efek), 20 edit MIDI dan 20 edit FX,
mempertahankan satu instance serta pointer buffer. FX block p50/p95/maksimum
adalah 15/24/605 mikrodetik untuk anggaran 2.666 mikrodetik pada 128 frame,
48 kHz. Peak working set proses yang disampel 277.934.080 byte, sekitar
265 MiB. Instance baru masih pada gate SKIP dan output nol; hasil itu bukan
beban kit aktif atau pengukuran underrun perangkat. Tes host tambahan
memeriksa delapan output aktif, kapasitas buffer 31/128 frame yang tetap,
64 perubahan routing/volume/pan dan pemulihan state pada instance yang sama.

Probe terpisah memakai audio sintetis nonzero pada delapan output dengan
tujuh reverb dan tujuh delay. Sebanyak 4.000 blok (10,667 detik audio) diproses
dalam 743 ms: rasio waktu pemrosesan 0,06972; block p50/p95/maksimum adalah
146/292/2.641 mikrodetik terhadap anggaran 2.666 mikrodetik. Peak proses yang
disampel 14.028.800 byte. Ini mencakup pembangkitan input sintetis dan graph
efek, tanpa MT atau perangkat audio; tidak membuktikan performa session live.
Scratch dan kapasitas route dipertahankan selama seluruh blok.

Sebanyak 55 regresi terarah juga lulus pada build optimasi: 20 audio drum,
6 model routing, 28 FX UI dan satu penghapusan owner. Screenshot offline
[routing Snare dan reverb](design/native-drum-fx-v020.png) diperiksa pada
jendela 1366 × 768; kontrol routing, fader/pan, pelepasan output dan rack
terlihat, sementara parameter efek dapat digulir. Screenshot tidak memuat
MT atau memverifikasi audio perangkat.

Probe parameter MT 2.1.3 menunjukkan delapan bus stereo dan tiga belas
parameter `chan1`–`chan13` (ID 40–52). Output dipilih dengan nilai normalisasi
`(bus + 0.5) / 128`, bukan `bus / 7`. Perubahan routing bertahan setelah
save/load, 2.282 parameter lain tidak berubah, dan routing awal probe
dipulihkan. Mapping factory memakai strip dikenal; artikulasi custom tetap
memerlukan pemilihan strip eksplisit. Semua suara yang memakai strip tersebut
berbagi efek. Pengguna mengonfirmasi pad 0.19 bersuara; isolasi efek 0.20 setelah
SKIP serta beban/underrun perangkat masih memerlukan uji live.

### 0.19 — satu MT untuk seluruh kit

Suite akhir seluruh target/feature lulus dengan 874 tes rutin (745 library,
106 aplikasi, 21 integrasi dan 2 example). Regresi mencakup pembukaan grup
sekali saat merekam, menunggu pukulan pertama, dan menampilkan take lane
tanpa mengubah project. Lima belas tes clipboard juga lulus secara terarah.
Clippy bersih pada seluruh target/feature serta konfigurasi default.
Suite dijalankan dengan dua thread tes; kasus tuner yang bergantung pada
penjadwalan worker lulus dalam pemeriksaan akhir.

Probe MT terpasang lulus: satu instance induk dipertahankan saat konversi,
1.000 ketukan pada seluruh 17 pad, dan 20 edit lane. Tidak ada instrumen
di sublane. Peak working set proses probe yang disampel adalah 286.457.856
byte (sekitar 273 MiB); probe masih berada pada gate SKIP dengan output nol,
sehingga angka ini bukan RAM session live setelah aktivasi atau pengukuran
underrun perangkat. Tes MT lain memastikan render yang masih diam menjaga
file tujuan lama. Tiga regresi Dexed terpasang memverifikasi audition,
cache/export Bass/Harmony/Rhythm dan MIDI channel drum.

Model dan export memeriksa migrasi tanpa menulis file lama, arsip state pad,
preservasi edit MIDI/lock, cache kit yang mengikuti pola lane, satu stem kit,
MIDI lane tanpa duplikasi arsip, serta durasi yang mengikuti pola yang diedit.
Tes pointer UI memeriksa satu baris drum, grouped arrangement, drag/marquee
melewati lane tersembunyi, editor induk dan satu kanal mixer.

Review akhir menambahkan regresi pelepasan not live dari induk dan lane yang
memakai pitch output sama; solo lane tetap diikuti stem kit; penggantian
instrumen induk tidak menduplikasi MIDI arsip atau durasi lane nonaktif.
HQ tidak meminta instrumen dari cache arsip lane yang disenyapkan runtime.
Copy/paste arrangement mengikuti urutan grup yang terlihat dan tetap menuju
track sumber saat grup dilipat setelah copy. Screenshot pad dan editor snare
satu baris diperiksa pada ukuran jendela laptop 1366 × 768.

### Riwayat 0.18 — arsitektur per-pad digantikan 0.19

Catatan berikut adalah bukti rilis 0.18 saat itu. Desain tersebut kemudian
diganti karena laporan pengguna mengenai banyak instance, SKIP per-pad,
RAM dan underrun. Cache sintetis tidak membuktikan performa MT live setelah
inisialisasi. Perilaku versi berjalan dijelaskan pada panduan 0.19 di atas.

Versi 0.18.0: **835 tes rutin lulus** (710 library, 102 aplikasi, 21 integrasi,
2 example), mencakup suite penuh dan regresi akhir pada modul yang berubah.
Clippy bersih pada seluruh target/feature dan konfigurasi default. Dua regresi
Dexed native memeriksa playback/editor serta snapshot state/parameter/Undo.
Tes MT free terpasang sebelum SKIP memastikan error render yang jelas,
destination lama dan JSON sumber tetap utuh, serta tidak ada file partial.

External drum pads 0.18.0 (12 Oktober 2026): tes model memeriksa timing/source
offset, source/state tetap utuh, save/load, lazy pad, genre idempotent dan
Rebuild dengan lock/replacement guard. Tes pointer memeriksa Create, tone,
Rebuild, audition, Add dan busy state; tes aplikasi memeriksa satu Undo,
snapshot stale dan filter capture. Tes renderer memakai cache WAV sintetis
untuk memeriksa kombinasi gain/pan grup tepat sekali, mute/solo, filter live
note, recording suppression dan stem reconstruction tanpa source arsip.
Cache sintetis tersebut tidak menjadi bukti suara MT nyata.

Probe pada MT terpasang berhasil membaca **2.295 parameter**, menangkap dan
memulihkan state **704 byte**, serta membuka editor native setelah control
owner menginisialisasi OLE Windows. Probe sebelum SKIP tetap menghasilkan
peak nol; pengguna mengonfirmasi SKIP diperlukan pada instance baru. Hasil
ini memverifikasi load/editor/state, bukan suara setelah SKIP atau audio
offline dari instance MT free. Pengujian audible setelah inisialisasi masih
memerlukan instalasi/preset pengguna. Plugin, content dan state pengguna
tidak menjadi aset paket.

Paket rilis 0.18 memakai source commit `87533c3`, tersedia berdampingan sebagai
`dist/DAW-0.18.0.exe` dan `Open DAW 0.18.0.cmd`; launcher default saat rilis itu
menunjuk 0.18. Ukuran **14.114.816 byte**, SHA-256
`E80CBEE04A6E44848372B443D8FD7396DEF78D79BE5B48A33565544E6DD87B72`.
Screenshot aplikasi asli pada viewport 1440×900 dan 1366×768 memeriksa kartu
pad, ikon, label dan akses tombol edit/editor. Contoh MIDI Metal tersedia di
`dist/demos/MT drum pads - Metal.noctave.json`, tanpa audio/state vendor.

CLI paket berhasil mengekspor mix Draft/HQ, stems dan generated parts pada
fixture native/sintetis. Mix Draft dan HQ identik byte demi byte dengan paket
0.17 yang diberi input project sama. Project sumber, paket lama dan preference
tetap utuh. MT free yang belum SKIP ditolak dengan pesan jelas, output lama
tetap utuh; paket 0.17 menolak format 2. Pemeriksaan itu tidak membuktikan
suara MT setelah SKIP maupun keberhasilan render offline MT free.

Mode recording otomatis 0.17.0 (12 Oktober 2026): **812 tes rutin lulus**
(695 library, 94 aplikasi, 21 integrasi, 2 example). Clippy bersih pada seluruh
target/feature dan konfigurasi default. Suite rutin melewati 18 tes perangkat/
plugin; tiga tes tambahan dijalankan serial pada WASAPI HD USB 48 kHz dan lulus.
Mode otomatis diuji dengan playback synth sintetis: arming membypass dua efek,
preview kembali memakai rack penuh, restorasi mengaktifkan mode lagi, serta
disarm/opt-out memulihkan rack. Output tetap terukur pada setiap tahap dan JSON
sumber tetap identik. Tidak ada rekaman mikrofon atau pengukuran loopback pada
probe ini. Tes beban 8 synth/24 suara/2 reverb/2.000 clip inaktif kembali memberi
**0 tambahan underrun** selama 5 detik setelah warm-up, dengan callback aktual
480 frame dan cadangan 960 frame. Tes mastering A/B juga lulus.

Regresi mode memakai impulse aktual dan graph DSP untuk memeriksa latency live
versus offline/preview; pemulihan menjaga parameter, urutan dan bypass manual
terbaru. Cache backing pre-FX tetap dipakai, sumber WAV tidak berubah, dan
worker merekam sampel dry tepat meskipun antrean output penuh. Handoff callback
memakai revision terbaru per frame dan deadline per input agar jalur lain
tetap terdengar saat antrean wet lama selesai. Transaksi project yang sudah
stale tidak mempublikasikan routing baru. Tes pointer dan scope UUID per rack
memastikan pilihan/indikator sementara tidak mengedit proyek atau Undo.
Tes finalisasi writer lama kini menunggu barrier handoff capture agar pengujian
disconnect tidak mendahului pengiriman chunk terakhir. Batas finalisasi runtime
tetap sama. Buffer perangkat, latency VST3 dan kalibrasi fisik tetap terpisah;
**AUDIO-001 masih dijeda**.

Preview native [pilihan Audio](design/native-recording-mode-v017.png) dan
[rack sementara](design/native-recording-effects-v017.png) diperiksa pada
viewport laptop 1280×720 (1600×900 pixel pada scaling perangkat). Probe memakai
fixture sintetis dan engine WASAPI aktif: status satu efek sementara, checkbox
tersimpan dan badge AUTO BYPASS terlihat. Tidak ada take mikrofon; JSON fixture
dan WAV sumber tetap identik setelah aplikasi menutup otomatis.

Build optimized Windows x64 0.17.0 berhasil dari commit kode `c145edd`.
Paket berdampingan `dist/DAW-0.17.0.exe` identik dengan release
(13.898.752 byte; SHA256
`6eb0eb14d15d67c4b8a6995c234dde5bd8039a482e40895aa97547869b6bf827`).
`Open DAW.cmd` dan `Open DAW 0.17.0.cmd` membuka versi ini. Executable paket
lulus export HQ/Draft, dua stems serta satu generated part WAV/MIDI. Mix tetap
identik byte demi byte dengan fixture mastering yang tervalidasi; WAV stereo
48 kHz sepanjang empat detik, PCM24 untuk mix dan float32 untuk stems/parts,
dengan master processing dikecualikan pada manifest stems/parts. Input JSON,
source WAV, binary versi lama dan preferences dist tetap identik.

Probe tambahan dari executable paket memakai preferensi mode otomatis aktif
dan proyek dengan Guitar Denoise tersimpan: export HQ saat track armed dan
disarmed menghasilkan WAV identik, tanpa mengubah JSON sumber. Ini memeriksa
bahwa bypass runtime tidak masuk ke hasil offline.

Audio/recording 0.16.0 (11 Oktober 2026): **797 tes rutin lulus**
(681 library, 93 aplikasi, 21 integrasi, 2 example). Clippy bersih untuk
semua target/feature dan konfigurasi default. Suite rutin melewati 17 tes
hardware/plugin; dua tes tambahan dijalankan serial pada WASAPI HD USB
48 kHz dan lulus. Beban sintetis 8 track synth, 24 suara, 2 reverb dan
2.000 clip audio di luar area playback menghasilkan **0 tambahan underrun**
selama 5 detik setelah warm-up. Callback aktual 480 frame, target cadangan
960 frame. Tes kedua memeriksa mastering A/B, restorasi transport serta
keutuhan proyek dan WAV sumber. Hasil ini berlaku untuk fixture dan perangkat
tersebut; round-trip latency fisik belum diukur dan AUDIO-001 tetap dijeda.

Regresi memeriksa batas clip aktif, kebijakan cadangan, cache yang sementara
diabaikan untuk MIDI live tanpa mengubah dokumen, fallback plugin unavailable,
monitoring paralel yang sejajar dan efek dengan mix nol. Stop mempertahankan
callback terlambat sampai cutoff, dengan drain terbatas, peringatan timeout,
barrier, Pause, Shutdown dan cleanup saat engine ditutup. Offset residual
disimpan saat batch dimulai; konversi detik mengikuti perubahan/ramp tempo,
memotong awalan sebelum beat nol melalui metadata, dan mempertahankan byte
WAV. Tes ekspor/save/load mengukur posisi impulse, satu Undo per batch,
persistensi settings serta guard saat count-in/finalisasi.

Preview native [Audio settings](design/native-audio-v016.png) diperiksa pada
viewport laptop 1280×720 (1600×900 pixel pada scaling perangkat). Pilihan
cadangan terlihat; pengaturan lanjutan dapat diakses melalui scroll panel.
Kontrol residual offset juga diuji memakai pointer aktual pada tes egui,
termasuk Reset dan penguncian selama capture. Prosedur kalibrasi manual dan
batas pengukuran tercantum di [Audio input](AUDIO_INPUT.md).

Build optimized Windows x64 0.16.0 berhasil dari commit kode `3b5e2a7`.
Paket berdampingan `dist/DAW-0.16.0.exe` identik dengan release
(13.863.936 byte; SHA256
`38573c60bd3d7b607421ea1298a796695b2b4835ee0f859b1be871257b1684e7`).
`Open DAW.cmd` dan `Open DAW 0.16.0.cmd` membuka versi ini. Executable paket
lulus export HQ/Draft, dua stems serta satu generated part WAV/MIDI. Kedua
mix identik byte demi byte dengan fixture 0.15.0; semua WAV stereo 48 kHz
sepanjang empat detik, PCM24 untuk mix dan float32 untuk stems/parts. Manifest
stems/parts mengecualikan master processing. JSON input, WAV sumber, binary
versi lama dan preferences dist tetap identik.

Mastering/export 0.15.0 (11 Oktober 2026): **780 tes rutin lulus**
(665 library, 92 aplikasi, 21 integrasi, 2 example), dengan Clippy bersih pada
semua target/feature dan konfigurasi default. Suite umum melewati 16 tes
hardware/plugin; satu di antaranya kemudian dijalankan serial pada WASAPI
HD USB 48 kHz dan lulus. Tes itu memeriksa output mastering A/B aktual,
switching/bypass, completion, restorasi posisi dan status paused/playing,
serta JSON proyek dan source WAV yang tetap sama.

Regresi baru memeriksa silence, peak di atas 0 dBFS, reconstructed intersample
peak, flush akhir FIR, remeasurement, locks, duplicate selection, stale asset/
proyek, cancellation, master-only Reset dan satu Undo. Tes UI menguji kandidat,
A/B, stale/busy guards, selection dan export provenance. Stereo Width menjaga
unity bits dan mono sum. Draft/HQ stems dapat dijumlahkan kembali ke mix tanpa
master processing; export memeriksa timing MIDI absolut, metadata generated
yang bertahan setelah rename, failure cleanup dan sumber/destination lama.
HQ benar-benar bypass cache, mempertahankan alignment dan menolak ultrasound
pada downsampling. Ini tidak membuktikan kualitas subjective mastering.

Fixture `examples/mastering_fixture.rs` menghasilkan input synthetic dengan
baseline −19,957 LUFS dan estimasi reconstructed peak +0,603 dB. Dynamic /
Balanced / Loud / Aggressive diukur ulang pada −21,710 / −20,978 / −19,871 /
−18,634 LUFS. FFmpeg pada WAV lengkap beserta tail memberi −21,7 / −21,0 /
−19,9 / −18,6 LUFS, sesuai pembulatan 0,1. Estimator FIR menunjukkan −1,15 dBTP;
FFmpeg memberi sekitar −1,0 dBTP pada Draft dan −1,3 sampai −1,4 dBTP pada HQ.
Perbedaan estimator dan kualitas render tetap dilaporkan; meter belum
tersertifikasi. Target LUFS sengaja tidak dipaksa saat transient/headroom
membatasi gain. Source bytes dan input project tetap identik.

Screenshot native `design/native-mastering-v015.png` diperiksa pada viewport
laptop 1280×720 (1600×900 pixel pada scaling perangkat). Empat kandidat,
kontrol A/B/Apply dan pengukuran terlihat; review panjang mempunyai scroll.
Panduan workflow dan batas berada di `MASTERING_EXPORT.md`.

Build optimized Windows x64 0.15.0 berhasil. Paket berdampingan
`dist/DAW-0.15.0.exe` identik dengan release (13.832.704 byte; SHA256
`867f382b584452b5e957825ab9ffe56f2aa698c753e7f3e7c41a29a0a43f9b92`).
Launcher `dist/Open DAW.cmd` membuka versi ini. CLI executable paket lulus
export HQ/Draft, dua stems dan satu generated part WAV/MIDI. Kedua mix WAV
identik dengan fixture tervalidasi; semua WAV stereo 48 kHz sepanjang 4 detik
termasuk tail, PCM24 untuk mix dan float32 untuk stems/parts. Manifest mengecualikan
master processing pada stems/parts. Source WAV dan input project tetap identik.

Piano roll 0.14.1 (11 Oktober 2026): **209 tes UI lulus**, termasuk lima
regresi baru untuk keyboard default tepat 88 tuts MIDI 12–99 (C0–D#7),
Fit yang mempertahankan rentang, scroll/pointer nyata ke C1 dan MIDI 36,
draw MIDI 36 sebagai satu Undo, batas default 12/99 dan Full MIDI 0/127,
perluasan otomatis saat Fit pada not impor di luar 88 tuts, serta pilihan
nada dasar keyboard komputer yang tetap setelah Fit/perubahan rentang. Pengujian
klik memastikan nomor MIDI Note On/Off tepat tanpa mengubah isi clip;
Ctrl+wheel, seleksi, resize dan take recording tetap lulus.
Clippy seluruh target/fitur bersih. [Preview native laptop](design/native-piano-88-v0141.png)
memakai not sintetis, tanpa mengklaim pengujian suara MT-PowerDrumKit.
Label tuts mengikuti konvensi MIDI 60 = C4; hover menampilkan nomor MIDI.
Kick MT default MIDI 36 dilabeli C1 oleh plugin dan C2 di aplikasi ini,
sesuai [dokumentasi produsen](https://www.powerdrumkit.com/help-page.php?os=General&topic=reaper_octave_offset).

Build optimized Windows x64 0.14.1 berhasil. Paket berdampingan
`dist/DAW-0.14.1.exe` identik dengan release (13.557.760 byte; SHA256
`577BFD17688363D5CF9DA67D26AA94DEC71AC811FC1A52723B3BE5C8083450F6`).
`Open DAW.cmd` dan `Open DAW 0.14.1.cmd` membuka executable baru dari folder
dist yang sama, sehingga menggunakan preferences yang ada. Ekspor fixture
synth dengan MIDI 12/24/36 selesai exit code 0, menghasilkan audio stereo
48 kHz berdurasi enam detik dan mempertahankan dokumen sumber. Simpan dan
tutup aplikasi sebelumnya sebelum membuka versi baru.

Mix Assistant / Auto Mix 0.14.0 (11 Oktober 2026): **759 tes rutin lulus**
(647 library, 89 aplikasi, 21 integrasi dan 2 example). Clippy seluruh target
dengan semua fitur maupun konfigurasi standar bersih. Tes ulang 23 kasus
Mix Assistant sesudah perapihan lint juga lulus. Kasus perangkat/plugin
eksternal tetap opt-in; satu tes Auto Mix tambahan dijalankan serial dan lulus
pada WASAPI HD USB Audio Device 48 kHz. Tes tersebut membuktikan output A/B
Original/Punchy/Wide, akhir preview, pergantian A→B, Stop/bypass, pemulihan
transport paused/playing serta keutuhan JSON proyek dan byte WAV sumber.
Ini tidak mengukur round-trip latency atau menguji semua driver/VST3.

Regresi mencakup render ulang kandidat, scope seluruh audible mix tanpa
mengubah scope Mix Assistant, lock kategori, signature source/section,
cancellation identity, satu Undo Apply, Reset yang menjaga edit clip dan
menolak manual mixer edit, serta pembatalan snapshot ketika New/Open.
Master trim yang sudah diusulkan diperkuat setelah perubahan cancellation
antarsumber tanpa memakai slot tambahan; total attenuation tetap maksimal
−24 dB, dengan risiko headroom yang tersisa dijelaskan.

Fixture sintetis dua sumber berdurasi empat detik mencapai baseline sample
peak +5,105 dBFS sebelum output clamp. Natural/Punchy/Wide masing-masing
menghasilkan sample peak **−6,050 dBFS** setelah DSP aktual; loudness terukur
**−26,263 / −26,500 / −26,507 LUFS**. Pemeriksaan FFmpeg `ebur128=peak=sample`
pada WAV hasil ekspor memberi −26,3 / −26,5 / −26,5 LUFS dan −6,1 dBFS,
sesuai pembulatan 0,1. Sumber asli tidak berubah. Hasil ini memvalidasi meter
dan graph pada fixture, bukan kualitas artistik sebuah mix.
Preview native [desktop](design/native-auto-mix-v0140.png) dan
[laptop](design/native-auto-mix-laptop-v0140.png) diperiksa; kontrol generation,
pilihan kandidat, A/B dan Apply tersedia, dengan review dan console dapat
di-scroll. Cara penggunaan dan batas ada di [Mix Assistant](MIX_ASSISTANT.md).

Build release Windows x64 0.14.0 berhasil. Paket `dist/DAW.exe` identik
dengan binary optimized (13.555.200 byte; SHA256
`C5FBE0820A3AF4238B8C0F5DAA4BE3708EF8C9CCADC20F8D4DE83DDCAEAA584E`).
Ekspor kandidat Wide dari executable paket selesai dengan exit code 0,
WAV-nya identik byte demi byte dengan ekspor debug, dan fingerprint sumber
tetap sama. FFmpeg pada ekspor paket kembali mengukur −26,5 LUFS / −6,1 dBFS.

Revisi Noctave Drums 0.13.0 (11 Oktober 2026): **703 tes rutin lulus**
(604 library, 76 aplikasi, 21 integrasi dan 2 example); 14 tes perangkat/plugin
eksternal tetap ignored. Clippy seluruh target/feature dan konfigurasi standar
bersih. Build memakai satu compile job dan dua test thread. Cakupan drum
terdiri dari 32 tes DSP dan 7 UI. Engine mempertahankan 12 piece dan 10 preset genre, dengan
hingga 256 mode cymbal, resonansi yang mengikuti pengukuran head/air, wire snare yang mengikuti
gerakan head, beater/low-mid kick, dan wash crash yang berkembang setelah
impact. SSE2 diverifikasi terhadap jalur scalar, termasuk grup parsial dan
mode yang dibuang pada sample rate rendah. State wire berhenti sebelum
subnormal; render version 3 membatalkan cache suara lama.

Kit visual aplikasi asli memiliki satu ride: tengah memainkan bell dan bow
memainkan ride. Snare center/rim, hat closed/open/pedal, dan seluruh 12 zona
diuji pada viewport desktop/laptop. Klik berulang mempertahankan posisi kit;
roda mouse dan scrollbar tetap mengakses kontrol. Lihat
[editor drum 0.13.0](design/native-drums-v0130.png).

Riset memakai paper akustik dan 36 rekaman CC0 dari Virtuosity Drums sebagai
referensi analisis, tanpa PCM rekaman di runtime atau paket. Pada dry hard hit
velocity 0,90, analisis body 15–300 ms mencatat energi snare 500–1000 Hz
meningkat dari 2,14% menjadi 13,47%; energi 1–8 kHz final 33,43%, dan energi
di atas 8 kHz turun dari 13,08% menjadi 4,67%. Closed hat mencapai penurunan
30 dB pada 250 ms (lama 65 ms), open hat 1,61 detik (lama 0,525), dan bell
2,075 detik (lama 1,015). Puncak RMS 5 ms crash bergeser dari 50 menjadi
240 ms; referensi hard crash terpilih 225 ms. Pengukuran memakai onset,
window, setting dan velocity yang sama, dengan RMS matching untuk A/B.
Ini menguji karakter tertentu, bukan skor kemiripan atau jaminan bahwa suara
tak terbedakan dari drum asli. Provenance, metode dan batas model tersedia
di [riset revisi drum](DRUM_RESEARCH_v2.md) dan [panduan drum](NATIVE_DRUMS.md).

Paket 0.13.0 `dist/DAW.exe` identik dengan release optimized (13.194.752 byte),
SHA-256 `7D02F803ABF7E21490F96AF2C754354BA7F7B0893963FFDC2427F9F749823E37`.
CLI paket mengekspor groove sepuluh preset ke PCM24 stereo 48 kHz sepanjang
113,170 detik, identik bit demi bit dengan fixture release. Seluruh sampel
finite dan tidak terpotong; peak 0,57267 (−4,84 dBFS). Demo 12 piece pada tiga
velocity sepanjang 80,789 detik mempunyai peak −6,57 dBFS; kedua render
berakhir dengan setengah detik digital silence setelah tail. A/B 72 detik
berisi tiga detik lama lalu tiga detik baru per piece, equal-RMS 1,5 detik
dan attenuasi bersama per pasangan, peak −1,41 dBFS. WAV dan project editable
disertakan di `dist/demos`; rekaman referensi tidak dibundel.

Probe offline optimized dengan 32 crash/ride, 128 frame pada 48 kHz dan
2048 blok mencatat rata-rata 0,661 ms (24,77% deadline 2,667 ms), initial
32 strikes 2,206 ms, p95 1,008 ms, p99 1,300 ms dan maksimum 5,636 ms.
Tidak ada build atau tes Cargo bersamaan saat probe. Maksimum wall-clock
melewati deadline; pengukuran ini tidak menetapkan batas worst-case realtime,
kestabilan callback hardware atau latency round-trip.

Revisi Noctave Drums 0.12.0 (11 Oktober 2026): **688 tes rutin lulus** (589 library,
76 aplikasi, 21 integrasi dan 2 example). Clippy seluruh target/feature dan
build standar bersih; 14 tes perangkat/plugin eksternal tetap ignored. Build
memakai satu compile job dan dua test thread pada host ini.

Dua puluh tes DSP drum memeriksa mode membran inharmonik dan tuning, perubahan
spektrum karena velocity, cymbal broadband, pukulan one-shot bertumpuk, hi-hat
choke halus, seed/block determinism, Humanize nol, room tap glide, cleanup,
denormal tail, batas sample rate 8–384 kHz, headroom dan tail export. Empat tes
UI memeriksa seluruh sepuluh preset, pad action, satu Undo per gesture dan
kontrol laptop. Native renderer/cache dan integrasi source Rhythm nyata
memeriksa live notes, export, pre-FX freeze dan sumber asli yang tetap utuh.
Melodic selector menolak Noctave Drums; Apply Idea membawa instrumen synth
bawaannya ke layer MIDI. Screenshot memakai UI aplikasi asli:
[editor drum](design/native-drums-v0120.png). Panduan dan batas model tersedia
di [Noctave Drums](NATIVE_DRUMS.md). Tes numerik ini tidak membuktikan kemiripan
subjektif dengan kit akustik tertentu atau latency round-trip perangkat.

Paket 0.12.0 `dist/DAW.exe` identik dengan hasil build release optimized
(13.150.208 byte), SHA-256
`6A329BBA4E413548C355A405F43D6ED6DEC80EFB3DFC72336E74BAFF6E6D7F53`.
CLI paket mengekspor demo sepuluh kit ke PCM24 stereo 48 kHz sepanjang
109,765 detik; WAV identik bit demi bit dengan fixture release. Pemeriksaan
semua sampel menemukan peak 0,46566 (−6,64 dBFS) dan nol sampel terpotong.
Demo 12 piece pada tiga velocity juga tersedia (78,622 detik, peak −8,72 dBFS).
Project demo dan WAV disertakan di `dist/demos`.

Probe DSP offline optimized dengan 32 crash/ride bertumpuk, blok 128 frame
pada 48 kHz, 2048 blok mencatat rata-rata 0,666 ms (24,96% deadline 2,667 ms).
Ini pengukuran CPU rata-rata pada host ini, bukan batas worst-case, pengukuran
callback atau round-trip; proses build lain masih berjalan saat probe.

Revisi Noctave Synth 0.11.0 (11 Oktober 2026): **651 tes rutin lulus** (558 library,
73 aplikasi, 18 integrasi dan 2 example), Clippy seluruh target/feature bersih.
14 tes hardware/plugin eksternal tetap ignored. Satu compile job dan dua test
thread dipakai pada host ini. Regresi meliputi alias oscillator, MIDI offset,
overlap sequence/live, sustain/controller/bend, voice stealing, determinisme,
68 posisi morph dengan fase fundamental terjaga dan revision pada cache native,
release panjang, export, pre-FX freeze, fingerprint project lama dan preset/Undo.
Fixture native merender sepuluh preset tanpa VST3. Screenshot aplikasi asli
memeriksa kontrol synth pada viewport desktop dan laptop; kontrol lanjutan
dicapai lewat scroll. Lihat [editor native](design/native-synth-v0110.png) dan
[panduan synth](NATIVE_SYNTH.md).

Idea/Rhythm detector v2 diuji terhadap gain, noise, DC, polaritas stereo dan
sample rate. Regresi mempertahankan transient Hat 4700 Hz serta menolak alias
8000 Hz pada resampling 12 kHz; ambang tes lama tetap dipertahankan. Bukti,
koreksi, lock dan contoh kalibrasi lama tetap tersimpan dengan provenance-nya.
Corpus voice/microphone luas, transkripsi polifonik dan round-trip perangkat
tetap belum diverifikasi oleh pemeriksaan offline ini.

Paket 0.11.0 `dist/DAW.exe` dibangun dengan profile release optimized dan identik
dengan binary hasil build (12.989.440 byte). SHA-256:
`C381A58ADC3C5CB7CB729EE7CC78B5A756314E58D3560B5CF059A7D94694725D`.
CLI paket mengekspor project native sepuluh preset ke PCM24 stereo 48 kHz,
43,3 detik; WAV identik bit demi bit dengan fixture release. Probe DSP optimized
dengan 32 voice aktif, 128 frame/48 kHz, 2048 blok mencatat rata-rata 0,408 ms
per blok (15,30% dari deadline 2,667 ms) pada host ini. Ini pengukuran offline
CPU DSP; tidak mengukur round-trip, callback atau kestabilan perangkat audio.

Revisi Guitar Tuner 0.10.4 (11 Oktober 2026): **608 tes rutin lulus** (521 library,
71 aplikasi, 14 integrasi dan 2 example), Clippy seluruh target/feature bersih.
Build/test memakai satu compile job dan dua test thread setelah build paralel
kehabisan memori serta beberapa timeout worker pada host dengan beban tinggi.
Sweep final mengukur 171 frekuensi
35–1400 Hz pada masing-masing sample rate 44,1/48/96 kHz. Seluruh 513 kasus
terkunci tanpa salah oktav; error maksimum 0,337 cent pada fixture harmonik
sintetis stabil. Tes 135 kasus open string/detuning/rate dan regresi fretted
fractional-period memeriksa batas 0,5 cent. Hasil ini tidak digeneralisasi
ke petikan fisik, clock interface, atau senar yang sangat inharmonik.

Harness optimized memakai source worker capture sebenarnya, antrean rtrb, dan
detector final yang hanya menghapus derive serialisasi. Lima pengulangan lulus:
110 Hz terkunci dalam 171–182 ms; error lalu hanya 256 sampel 220 Hz tetap
Listening/frekuensi nol sebelum window baru cukup. Lock 220 Hz dalam 169–188 ms;
error paling besar 0,0014 cent pada kedua tone fixture. Input berhenti menjadi
NoInput dalam 245–248 ms. Recovery stall memulai window baru; generation
callback menolak publikasi lama sebelum input dianggap fresh. Tekanan sejuta
frame pada tap mempertahankan sejuta frame recorder mock secara identik.
Shutdown biasa dijoin dalam 2,1–2,4 ms; UI teardown mempunyai deadline tunggu
250 ms jika scheduler menahan worker. Pengujian ini tanpa perangkat audio.

Screenshot native diperiksa pada viewport logis 1280×720 (PNG 1600×900 pada
display scale 125%): Source, A4, tuning, target senar, Hz/cent, jarum, dan Close
terlihat tanpa clipping. Kedua WAV pribadi tetap identik secara SHA256,
semua pembacaan finite, dan padding nol 200 ms menghasilkan Silence/frekuensi
nol. Take chord kadang menghasilkan composite pitch; pengujian WAV tersebut
bukan bukti ketepatan not sebenarnya. Tuner mengharuskan satu senar per petikan.
Lihat [panduan Guitar Tuner](GUITAR_TUNER.md).

Paket 0.10.4 mengekspor recipe Pitch Shift Live/Quick ke WAV PCM24 stereo 48 kHz
yang **identik secara SHA256 dengan ekspor paket 0.10.3**. Tidak ada perubahan
suara/render akibat penambahan tuner; padding setelah 14 detik tetap nol,
peak −4,55/−4,35 dBFS dan sumber WAV asli tetap identik. `dist/DAW.exe` identik
dengan release build final, SHA256
`1538370ED738032C62883624771B1D82A43218CFAFD788F60E024A170A1DDDD5`.

Revisi 0.10.3 (10 Oktober 2026): **581 tes rutin lulus** (496 library, 69 aplikasi,
14 integrasi dan 2 example), Clippy seluruh target/feature bersih. Empat belas
tes DSP Pitch Shift memeriksa E2 → E1, dua tone berbeda, power chord rendah,
interval/fraksi, bend/vibrato, petikan tanpa blend dry palsu, normalisasi window
crop, latency ketiga mode, dry bit-exact, kanal/blok/reset dan perubahan mode.
Tes render memeriksa track/master, alignment playback/ekspor, sumber tetap utuh
dan cache sebelum efek. Editor native diuji untuk semua kontrol pada ukuran
laptop, enam preset, ketiga mode dan satu Undo yang memelihara rack/sumber.
Quick 2048-analysis/512-synthesis mempunyai delay 1280 frame; Live memakai
4096/512 dengan delay 2304; Detail 4096/4096 dengan delay 4096. Semua angka
delay adalah algoritmik sebelum buffer perangkat dan efek lain. Chord rapat
rendah tetap dapat mempunyai pitch drift/artefak; Quick mempunyai resolusi
analisis lebih rendah daripada Live/Detail. Tidak ada klaim kejernihan sempurna
pada seluruh voicing atau interval.

Reamp final dari take lokal menghasilkan sembilan WAV PCM24 stereo 44,1 kHz
dengan durasi tetap 14,5047 detik, RMS −20 dBFS dan peak paling besar −3,15 dBFS
pada versi shifted; sumber asli tetap identik secara SHA256. Rasio energi
presence 1–5 kHz terhadap body 80–1000 Hz naik 9,61 dB pada Clear Octave Live
dibanding engine Live yang sama dengan Tone preserve/Pick protect dimatikan.
Ini pengukuran keseimbangan spektrum, bukan penilaian dengar atau perbandingan
dengan seluruh pitch shifter lain. Pada fixture bebas noise, tiga root power
chord rendah bergeser tepat dengan error paling besar 0,14 cent untuk Live dan
0,05 cent untuk Detail. Quick mempunyai satu root sekitar +40 cent; chord
major rendah yang sangat rapat juga masih menunjukkan drift sekitar 60 cent
di Live/Detail. Karena itu, angka power chord tidak digeneralisasi ke semua
chord. Bentuk envelope dipertahankan secara terbatas, tanpa dry note palsu.

Screenshot native Quick/Live diperiksa pada viewport 1280×720; enam kontrol
dan ketiga tombol quality terlihat, dengan delay sesuai DSP. Benchmark modul
terisolasi pada mesin ini, tanpa build lain berjalan, memproses 8 detik audio
stereo dalam 1,04–1,10 detik tanpa alokasi selama process; blok 128 sampel paling
lama 1,42 ms, dibanding budget 2,67 ms pada 48 kHz. Angka ini bukan pengujian
round-trip perangkat atau jaminan seluruh sesi selalu tanpa underrun.
Paket `dist/DAW.exe` berhasil mengekspor recipe Live dan Quick ke PCM24 stereo
48 kHz yang finite, peak −4,55/−4,35 dBFS tanpa clipping, dan padding setelah
14 detik tepat senyap. Binary paket identik dengan release build 0.10.3,
SHA256 `304AD7E703109E8AAA97F239169031387647FAE9A6E1BED9BC81CC47AC2A2A9B`.

Revisi 0.10.2 (10 Oktober 2026): **561 tes rutin lulus** (478 library, 69 aplikasi,
12 integrasi dan 2 example), Clippy seluruh target/feature bersih. Pengurangan
noise diuji ketika chord terus berbunyi: residual noise 6–24 kHz turun 9,46 dB,
sedangkan empat harmonik gitar berubah paling besar 0,038 dB pada fixture.
Filter fundamental 50 Hz diuji pada interferensi 50,052 Hz (turun 18,64 dB)
serta not gitar di dekat harmonik hum. Tes B3 sustain → stop mencegah ringing
250 Hz; padding persis nol mengosongkan hanya state hum sambil mempertahankan
audio yang sudah mengantre. Pengujian juga mencakup dry mix bit-exact,
stereo/reset/block partition, Mix positif yang diperhalus, dan bypass checkbox
agar audio lama tidak diputar ulang. Renderer memverifikasi latency track/master
dan alignment playback/ekspor, serta cache sebelum efek. Editor native dan semua
kontrol denoiser diperiksa pada ukuran laptop. Hasil angka merupakan bahan uji,
bukan jaminan pemisahan noise/gitar sempurna untuk setiap sumber.

Reamp final dari take lokal menghasilkan PCM24 stereo 44,1 kHz; empat pembanding
Shoegaze/high-gain disamakan ke RMS −18 dBFS dan tidak clipping. Pada bagian
gitar dimainkan (0,5–11 detik), komponen 50,052 Hz turun 18,46 dB di raw,
13,28 dB di Shoegaze dan 12,40 dB di high gain. Level total bagian tersebut
hampir tetap; kandidat jeda pendek tidak menjadi lebih keras. Kedua WAV sumber
tetap identik secara SHA256. Ini pengukuran interferensi fundamental tertentu,
bukan seluruh noise atau loudness LUFS. Paket `dist/DAW.exe` berhasil mengekspor
recipe ke PCM24 stereo 48 kHz yang finite, peak −5,11 dBFS, dan padding setelah
12,7 detik tepat senyap. Binary paket identik dengan release build 0.10.2,
SHA256 `39BF887C3C901CC2809B8D35E51170920AB4D9B74CF48E3EBF31E214429C7878`.

Revisi 0.10.1 (10 Oktober 2026): **540 tes rutin lulus** (459 library, 69 aplikasi,
10 integrasi dan 2 tes example reamp), Clippy seluruh target/feature bersih.
Pengujian baru mencakup respons filter Guitar Focus terukur, dry mix bit-exact,
stereo/reset, block partition, gain ramp, input nonfinite dan tail filter.
Recipe Shoegaze diuji untuk alignment playback/ekspor, dinamika peak terhadap
RMS dan sumber tetap utuh. Editor native diperiksa pada ukuran laptop;
preset/parameter dan penggantian rack diuji lewat pointer serta satu Undo.
Renderer A/B menolak penimpaan file yang sudah ada dan input kosong/senyap.
Empat WAV A/B yang dirender ulang identik secara byte; RMS masing-masing
−18 dBFS, PCM24 stereo 44,1 kHz. SHA256 kedua sumber tetap sama. Paket
`dist/DAW.exe` berhasil mengekspor recipe menjadi WAV stereo 48 kHz dengan
peak −5,16 dBFS dan sampel finite. Binary paket identik dengan release build
0.10.1, SHA256 `C2E07AE9BF161D7AFF99DD95C9DB72E46320CF8EF1E89079E89FAE8CA929748A`.
Panduan batas efek dan gain staging ada di [Guitar Effects](GUITAR_EFFECTS.md).

Revisi 0.10.0 (10 Oktober 2026): **524 tes rutin lulus** (446 library, 69 aplikasi,
9 integrasi) dan Clippy seluruh target/feature bersih. Dua tes native Dexed baru
memverifikasi actual YIN humming → harmony-aware Bass serta calibrated acoustic
Rhythm → channel-10 MIDI, VST audition, float cache dan WAV stereo audible.
WAV, raw evidence, UUID, preset dan FX asli tetap terjaga. Tes aplikasi mencakup
fresh PCM fingerprint, cancellation/staleness, Stop/Pause saat verifikasi,
locked detection merge, reset stale satu Undo dan portable Save As.


Revisi 0.9.0 (10 Oktober 2026): **480 tes rutin lulus** (411 library, 60 aplikasi,
9 integrasi), Clippy seluruh target/feature dengan `-D warnings` lulus. Dua tes
native Dexed tambahan memverifikasi generated Bass audition/cache/WAV export
dan idle Auto-Freeze ke owned session cache. Screenshot native Bass/Song/Cache
diperiksa pada ukuran laptop dan desktop dengan fixture offline. Lihat
`docs/COMPOSITION.md` untuk perilaku dan batas implementasi.

Revisi 0.8.0 (9 Oktober 2026): **408 tes rutin lulus** (349 library, 50 aplikasi,
9 integration) dan Clippy seluruh target/fitur bersih. Engine mencakup actual
absolute source alignment, duration/role-aware fit, 24 tonal center, tiga
alternatif berbeda, seed reproduksi/variasi, semua genre/root/mode pada meter
7/8, supported labels/slash inversions, gap rejection, locked chord IDs dan
range-split Apply. Koreksi/lock Raw Idea menjadi intent; not velocity nol tidak
dipakai sebagai pitch evidence. MIDI normal hanya masuk bila dipilih eksplisit.

Tes aplikasi memakai worker nyata untuk generation dan stack WAV analysis,
memeriksa source selection/range, WAV tidak berubah, stale/cancelled completion
tidak mempublish, serta satu Undo untuk Apply/analisis. Preview mempertahankan
UUID/plugin/state/efek/gain/pan/master/cache dan hanya audition track terdengar;
proyek asli dan checkpoint dikembalikan. Generator/key/chord metadata round-trip,
termasuk seed besar dan proyek lama tanpa field baru.

Satu tes native tambahan memakai Dexed untuk render candidate chords dan export
stereo WAV offline: output audible/finite dan proyek asli tetap identik.
Tes tersebut tidak memerlukan perubahan perangkat atau capture mikrofon.

Pemeriksaan UI mencakup startup Harmony pada proyek kosong, exact seed input,
transient correction/transpose, disabled stale actions, explicit MIDI choice
dan chord lock/rename. 140 tes UI final lulus; tiga kartu alternatif dan actual
voicing roll terlihat tanpa scrolling pada 1280×720 dan 1440×900. Native fixture
dihasilkan dari pitch analysis WAV tone sintetis; tidak menjadi data startup
pengguna. Setup/source controls collapse setelah generation, dan dapat dibuka
kembali. Generate tanpa reference evidence menampilkan chosen key/profile dan
tidak menyajikan ranking nol sebagai ukuran kualitas. AUDIO-001 tetap ditunda;
validasi ini tidak menutup kasus mic/gitar.

### Riwayat validasi 0.7.0

Revisi 0.7.0 (9 Oktober 2026): **370 tes rutin lulus** (314 library, 47 aplikasi,
9 integration) dan Clippy seluruh target/fitur bersih. Regresi baru mencakup
koreksi atomik yang mempertahankan detector evidence/WAV, lock not/frasa pada
semua strength, reanalysis dengan jumlah/timing not berbeda, locked rest,
not sangat pendek, save/recovery/legacy defaults serta satu Undo untuk numeric
commit/lock. Evidence stale tetap saveable dan lock-nya tetap dapat dibuka.

### Riwayat validasi 0.6.1

Revisi 0.6.1 (9 Oktober 2026): **124 tes UI lulus** dan Clippy seluruh
target/fitur bersih. Perbaikan memberi scope widget berdasarkan UUID efek,
agar cache ukuran/scroll popup Reverb (dua preset) tidak dipakai dropdown
efek gitar (enam preset). Regresi gagal sebelum fix karena Velvet Bloom
terpotong; sesudah fix semua pilihan Overdrive, Distortion, Fuzz dan Super Thin
terlihat setelah membuka Reverb, termasuk pemilihan preset terakhir dengan
pointer. Parameter DSP dan isi bank preset tidak berubah.

### Riwayat validasi 0.6.0

Revisi 0.6.0 (9 Oktober 2026): **359 tes rutin lulus** (303 library, 47 aplikasi,
9 integration), dengan Clippy seluruh target/fitur bersih `-D warnings`.
Tes DSP memeriksa oversampling/FIR, pengurangan harmonic folding, DC/stereo,
berbagai sample rate 8–384 kHz, parameter tidak finite/extreme, reset,
chunk invariance, process tanpa alokasi dan pemangkasan bass Super Thin.
Dry/wet sejajar termasuk mix kecil 0,25%; mix 0/bypass mempertahankan dry.
Kompensasi track/master diuji pada layer clean+drive, export trimming dan
isolated preview yang mengabaikan latensi track muted. Routing monitoring
memindahkan layer clean/wet ke worker yang sama bila efek gitar aktif,
tanpa menggandakan sumber; mix 0/bypass kembali ke callback dry.

Seluruh 40 preset divalidasi dan round-trip, termasuk cakupan empat genre
utama dan parameter yang berbeda. Tes renderer membandingkan hasil playback
dengan PCM export setelah trimming latensi, memastikan bypass/source WAV tetap
utuh. Tes pointer UI memeriksa satu Undo untuk preset dan drag knob, serta
seluruh kontrol/numeric entry pada viewport 1280×720. Native screenshot
memeriksa dua belas efek pada laptop dan empat efek gitar pada desktop.
Penyempurnaan tinggi editor/rasio ruang reverb kemudian lulus kembali 123 tes
UI dan Clippy; screenshot diperbarui agar grafik terbaca tanpa memotong knob.
Screenshot Raw Ideas terbaru juga memastikan kedua baris pitch/audition
terlihat sebelum warning pada laptop.
Ilustrasi efek merupakan respons parameter, bukan spectrum analyzer live.
Sembilan tes native audio/VST dari validasi 0.5.0 tidak dihitung sebagai
pengujian ulang 0.6.0; AUDIO-001 tetap terbuka dan ditunda.

### Riwayat validasi 0.5.0

Revisi 0.5.0 (9 Oktober 2026): **340 tes rutin lulus** (285 library, 47 aplikasi,
8 integration), **sembilan tes native audio/VST lulus**, dan Clippy seluruh
target/fitur bersih dengan `-D warnings`. Regresi baru memeriksa per-source
save/recovery/Save As, signature yang tidak berubah akibat edit mixer/clip lain,
stale evidence setelah trim/tempo/role berubah, strength dan register bass,
Hz/periodicity/frasa dari audio nyata, lock serta hasil analisis yang dibatalkan.
Tes UI memeriksa satu Undo untuk pengaturan, context section, pemilihan source,
preview A/B, dan audition not yang tidak langsung berhenti. Tes aplikasi
memastikan Apply menggunakan take terpilih, mempertahankan MIDI lama yang
diedit/locked dan membuat alternatif MIDI dengan instrumen pilihan.

Preview worker diuji pada batas di tengah blok, dengan hold silence, pembatasan
latensi VST muted dan pemulihan transport. Uji A/B native memakai WAV tone
buatan dan Dexed: Raw dan MIDI menghasilkan output, selesai tanpa perintah Stop
dari UI, lalu kembali ke playhead beat 4 dan checkpoint beat 14. Proyek tetap
identik sebelum/sesudah preview. Uji tersebut tidak membaca keberhasilan
pemisahan mic/gitar; **AUDIO-001 tetap terbuka dan ditunda**.

### Riwayat validasi 0.4.0

Revisi 0.4.0 (9 Oktober 2026): **307 tes rutin lulus** (257 library, 42 aplikasi,
8 integration), **delapan tes audio/VST native lulus**, dan Clippy seluruh
target/fitur bersih dengan `-D warnings`. Regresi mencakup respons frekuensi EQ,
tail reverb/delay, chorus, dinamika/limiter, urutan dan bypass bit-exact,
pemrosesan DSP tanpa alokasi, parameter/state tersimpan, drag browser ke rack,
transfer efek, gesture EQ dengan satu Undo, visibilitas kontrol pada viewport
1440×900 dan 1280×720, serta pemisahan rack track/master.
Tes engine memeriksa efek pada playback/export/monitoring, WAV capture dry,
cache freeze pre-effect dan klik count-in/metronome yang tepat waktu ketika
master delay aktif. Pengujian tersebut tidak menutup AUDIO-001.

Build release Windows x64 berhasil. Screenshot native pada 1440×900 (Arrange
dan rack track) serta 1280×720 (Mix dan rack Master) mengonfirmasi kategori
efek terlihat, kartu horizontal dua baris, grafik EQ, pemilihan band dan
kontrol frequency/gain/Q. Keduanya keluar normal tanpa error startup. Profil
pengguna ASIO4ALL 44,1 kHz/128 frame dipertahankan; test tidak mengubah input.

Export CLI pada proyek dummy menghasilkan WAV stereo PCM24 48 kHz. Versi dry
berisi 288.000 frame dan versi dengan efek 422.346 frame; sinyal tail reverb
tersimpan setelah sumber selesai. Sampel hasil finite, berbeda dari dry dan berada di
bawah ceiling master. Ini memverifikasi export binary, bukan kualitas akustik
perangkat. Limiter tersedia sebagai sample-peak limiter; true-peak/LUFS dan
auto-master masih belum diimplementasikan.

Paket 0.4.0 `dist/DAW.exe` memiliki SHA-256:
`EECA755C0C4D22DBBBF8C8707A916121D0D47C924A00DE4F3B0D96C2AF175416`.

### Riwayat validasi 0.3.7

Revisi 0.3.7 (9 Oktober 2026): **275 tes rutin lulus** (225 library, 42 aplikasi,
8 integration). Regresi memeriksa source per track tersimpan dan migrasi proyek
lama sekali, perubahan source/Undo tanpa mengubah track lain, meter source
terpilih, WAV mono satu channel dan stereo dua channel, rekaman beberapa source
serentak, count-in campuran Audio/MIDI, waveform yang tumbuh per lane dan satu
Undo untuk batch take. Clippy seluruh target/fitur bersih. Delapan tes native
audio/VST juga lulus secara serial. Uji perangkat Windows mencakup dua track
audio dan satu MIDI armed dalam satu count-in: kedua preview audio tumbuh,
dua WAV mono memiliki jumlah frame dan titik mulai beat 4 yang sama, track
unarmed tetap kosong, dan pembatalan preroll tidak menambah klip kosong.

Binary paket diuji melalui profil ASIO4ALL `dist/DAW.exe`, HD USB input/output
1/2, 44,1 kHz dan 128 frame. Uji Input 2 selama 10 detik dengan render worker
sengaja ditahan 300 ms menghasilkan nol input drop, underrun output dan
gangguan direct monitoring. Satu permintaan reset driver berhasil ditangani;
uji ulang lima detik menghasilkan nol reset/drop/underrun. Estimasi driver
monitoring 15,19 ms, bukan pengukuran round-trip dengan loopback fisik.
Screenshot startup Mix mengonfirmasi selector Input 1 dan Input 2 yang berbeda
pada dua track, dengan konfigurasi pengguna tetap 44,1 kHz/128 frame.

Audit profil dan log Ableton menunjukkan ASIO4ALL memakai input indeks 0/1
bertipe `ASIOSTInt32LSB`, sesuai pemetaan CPAL. Interface KS HD USB yang tersedia
sama dengan pilihan DAW; dua entry tambahan di profil Ableton tidak terdaftar
pada Windows saat audit dan tidak disalin. Tidak ditemukan duplikasi channel
dalam buffer vendor ASIO atau pemilihan endpoint WASAPI. Duplikasi sebelumnya
berasal dari pemilihan mono global sebelum routing track; capture baru
mempertahankan kedua kanal terlebih dahulu. Uji sampel dua nada membuktikan
isolasi routing software. Pengujian lanjutan pengguna tetap melaporkan kegagalan
pemisahan mic/gitar fisik pada paket 0.3.7; status aktualnya adalah AUDIO-001 di
atas, dengan investigasi ditunda.

Paket 0.3.7 `dist/DAW.exe` memiliki SHA-256:
`E6E01E573A245F4A9F935DBCAEF1825C29BF9B71502E1377D0365EA7462877EB`.

### Riwayat validasi 0.3.6

Revisi 0.3.6 (9 Oktober 2026): 258 tes rutin seluruh target/fitur, tujuh tes
native audio/VST dan 19 tes dependency audio lulus; Clippy bersih.
Perbaikan menangani regresi kanal unavailable setelah Apply:
rate dipilih dari irisan kemampuan input/output, pilihan perangkat tetap terlihat
saat engine berhenti, error Apply ditampilkan di dialog, dan kanal yang belum
dimuat tidak dipalsukan sebagai tidak tersedia. Notifikasi ASIO latency-only
serta rate yang sama tidak mematikan stream. Full reset SDK mengikuti unload/init
ulang otomatis dengan batas percobaan, tanpa melanjutkan rekaman yang dihentikan.

Uji executable pengguna `dist/DAW.exe` setelah profil ASIO4ALL-nya diperbaiki:
WASAPI yang diminta 44,1 kHz bernegosiasi ke 48 kHz (rate bersama yang tersedia)
dan menerima dua kanal. ASIO menerima dua HD USB input/output pada 44,1 kHz/128
frame dan 48 kHz/64 frame. Probe 48 kHz memulihkan satu reset SDK otomatis;
ketiga probe selesai dengan input drop, monitor interruption/rebuffer, serta
permintaan reset tertunda 0. Output fisik dibisukan selama diagnosis monitoring.
Ini bukti kanal USB aktif, bukan verifikasi pemisahan port mic/gitar fisik.

Pengaturan startup pengguna diselaraskan ke ASIO4ALL48 kHz/128 frame setelah
backup lokal. Probe akhir pada pengaturan tersebut memulihkan satu reset,
menerima input/output HD USB channel1/2 dan selesai dengan semua counter drop
0 serta estimasi driver14,5 ms. Preset Raw, gain0dB dan pilihan Mono1 dipertahankan.

Enam Apply ASIO44,1–WASAPI48 bergantian selesai di UI native; seluruh pemeriksaan
mempertahankan dua kanal dan engine aktif tanpa permintaan reset tertunda.
Pemeriksaan terakhir dilakukan segera setelah startup WASAPI sebelum packet
capture pertama masuk; probe WASAPI terpisah mengonfirmasi data masuk.

Paket 0.3.6 `dist/DAW.exe` memiliki SHA-256:
`DF66051E87987F3FD6B51C1AFF5172DC30CEB7465BD8E1E8477870E22868B098`.

### Riwayat verifikasi 0.3.5

Revisi 0.3.5 (9 Oktober 2026): **255 tes rutin seluruh target/fitur, tujuh tes
native audio/VST, dan 17 tes vendor audio lulus**; Clippy bersih.
Regresi monitoring mencakup input pelan, clock capture/output
yang berbeda, variasi ukuran paket callback, pergantian sumber, buffer terbatas
dan render worker yang tertahan. Tes vendor WASAPI memeriksa timestamp playback
pada antrean kosong/penuh/sebagian; pemilihan ASIO tidak menginisialisasi driver
lain setelah driver yang diminta gagal.

Reset ASIO dipoll pada UI dengan barrier asinkron dan batas waktu, sehingga
driver yang berhenti menguras output tidak membuat UI menunggu flush berulang.
Snapshot VST memakai process nol sampel untuk menerapkan parameter yang masih
mengantre tanpa memajukan transport/count-in. Tes Dexed memeriksa snapshot dan
Undo ketika output ring penuh dan tidak dikuras. Capture dan monitoring memakai
hasil preset yang sama pada saat capture, sehingga backlog rekaman tidak
diubah oleh Source/Raw/Gain yang baru dipilih kemudian.

Tiga siklus CLI native **WASAPI–ASIO–WASAPI** menyelesaikan sembilan peluncuran
tanpa crash. ASIO4ALL 2.17 diuji dengan profil aplikasi validasi sementara yang
memilih **HD USB input/output channel 1/2**, 48 kHz dan buffer aktual 128 frame.
Driver melaporkan latensi input 300 dan output 396 frame: **14,5 ms estimasi**.
Profil validasi tidak dipakai sebagai bukti bahwa profil DAW pengguna sudah
memilih perangkat yang sama.

Enam operasi Apply bergantian juga selesai pada thread UI native tanpa crash;
probe memeriksa penanda akhir sesudah seluruh siklus selesai. Jika driver
meminta reset pada startup/pergantian hardware, engine dihentikan melalui
barrier asinkron dan Apply perlu diulang.

Probe lanjutan **Input 2 · mono, Raw, 48 kHz / 64 frame** berlangsung 10 detik
dengan render worker ditahan 300 ms: input/output callback aktual 64, input drop,
monitor interruption dan rebuffer 0, estimasi driver **11,83 ms**. Angka ini
berasal dari laporan driver, bukan pengukuran loopback dan bukan perbandingan
terkontrol dengan Ableton.

Paket Windows x64 0.3.5 tersedia pada `dist/DAW.exe` dengan launcher
`dist/Open DAW.cmd`; binary lama dipertahankan sebagai `DAW-0.3.4.exe` karena
image crash sebelumnya masih dikunci Windows. Pengaturan audio pengguna tidak
diganti. SHA-256 binary 0.3.5:
`B755308B0CA7988E3A59BA11465AAFB4FF9C244E4910BC13618D53C66BACE569`.

Monitoring aktif selama 10 detik dengan render worker sengaja ditahan
300 ms: WASAPI RAW memakai periode capture/output 480 frame pada 48 kHz;
input drop, monitor rebuffer dan output underrun semuanya 0, estimasi
41,99 ms. ASIO pada 128 frame juga melaporkan ketiga counter 0 dengan estimasi
14,5 ms. Input fisik tetap masuk ke meter, tetapi output monitoring dibisukan
untuk pengujian; hasil ini memeriksa kelangsungan callback/buffer, bukan penilaian
kualitas suara yang didengar atau pengukuran loopback hardware.

Probe RAW USB selama tiga detik menemukan korelasi dua channel sekitar
0,9999918 sebelum pemilihan mono/preset, tetapi sampelnya tidak identik.
Probe ASIO pada ambient pelan juga berkorelasi sekitar 0,9831. Kedua probe tidak
memakai stimulus mic/gitar terpisah yang terkontrol, sehingga belum membuktikan
pemisahan port fisik atau penyebab sinyal yang mirip. DAW membaca channel 1/2
secara terpisah; Mono2 memilih channel kedua tanpa menjumlahkannya. Preset Raw
dan bypass RAW Windows merupakan pengaturan berbeda; pilihan compatibility
`raw_input=false` yang tersimpan pada DAW pengguna tetap dipertahankan.

Microsoft menjelaskan bahwa [WASAPI RAW](https://learn.microsoft.com/en-us/windows/win32/api/audioclient/ne-audioclient-audclnt_streamoptions)
tetap mengizinkan processing endpoint yang selalu aktif, driver dan hardware.
[Spesifikasi DS-ORCA MK2](https://dolphinsound.id/product?id_product=8) menyebut
dua input dan USB stereo, tetapi tidak menjelaskan pengaruh switch Mono pada
capture USB. Kesamaan meter belum menentukan letak penggabungan sinyal.

### Riwayat validasi 0.3.4

Revisi 0.3.4 (8 Oktober 2026): 247 tes rutin seluruh target/fitur lulus,
7 tes native Dexed/perangkat audio lulus, dan clippy bersih. Setelah perubahan
akhir, 43 tes UI dan 42 tes audio lulus kembali. Empat tes vendor WASAPI/ASIO
lulus. Tes RAW memeriksa sample unity sangat pelan,
noise, perpindahan Noise Isolated ke Raw, dan pembacaan settings callback yang
tumpang tindih tanpa silence packet palsu. Tes ASIO padded PCM memeriksa skala
16/18/20/24-bit. Tes monitoring callback mempertahankan input gitar pelan saat
output DSP tidak tersedia serta mengikuti Arm/Monitor/mute/solo/pan/master.
Dua tes vendor WASAPI memeriksa periode engine yang legal dan perbedaan subtype
PCM32 versus Float32 saat mencocokkan format engine. UI pointer test memastikan
browse backend tidak mengaktifkannya sebelum Apply, input/output memakai driver
ASIO yang sama, settings aktual dibaca kembali, channel gitar dipilih sesuai
nama driver, dan penggantian backend terkunci saat rekaman. Seluruh tujuh tes
lane tempo lulus kembali setelah toolbar input dibuat ringkas.

Probe Windows pada HD USB menerima `AUDCLNT_STREAMOPTIONS_RAW`. Input mentah
menampilkan kembali noise yang lebih besar daripada jalur processed, sesuai
tujuan bypass voice processing. Shared RAW driver melaporkan default/minimum
480 frame pada 48 kHz, sehingga permintaan buffer kecil tidak otomatis memberi
periode kecil. Meter ambient dua channel masih berkorelasi; tidak ada uji petikan
gitar terkontrol yang membuktikan pemisahan dua port fisik.

ASIO4ALL v2 terdeteksi, dapat dimuat dan memberikan nama channel/buffer.
Profil probe 0.3.4 masih menunjuk DroidCam/Not Connected, sehingga uji ini tidak
disebut validasi mic/gitar fisik DS-ORCA melalui ASIO. Angka latency yang
ditampilkan berasal dari periode/timestamp atau laporan driver, bukan hardware
loopback. Pengguna perlu memilih HD USB input/output yang benar di control panel
seperti dijelaskan pada [panduan DS-ORCA](AUDIO_INPUT.md).

Paket release Windows x64 0.3.4 dibangun dan diperiksa pada viewport laptop:
[WASAPI RAW](design/native-audio-v034.png) dan
[ASIO channel mapping](design/native-asio-v034.png).
SHA256 `dist/DAW.exe`:
`152DB34D01E6C2D3381CDDA857304735D0F9BC17152EE6D6C4555043F4339943`.
Smoke paket ASIO4ALL 10 detik: 44,1 kHz, callback input/output 128 frame,
input drop 0, direct-monitor underrun 0, antrean dry monitor 0, antrean backing
512 frame. Driver melaporkan estimasi 15,2 ms; ini berasal dari profil
DroidCam/Not Connected, bukan pengukuran mic/gitar DS-ORCA. Sebanyak 11 underrun
backing masih tercatat pada profil tersebut, sehingga kestabilan playback
hardware DS-ORCA belum dinyatakan terverifikasi. Jalur dry monitor tetap
independen dari backing/render worker dan tidak menunggu antrean 512 frame.
Timestamp capture/output ASIO memakai laporan latensi driver ketika tersedia.
Smoke WASAPI RAW 10 detik pada HD USB: 48 kHz, callback 480/480 frame,
input drop 0, monitor rebuffer 0, output underrun 1, estimasi 43,0 ms.

Revisi 0.3.3 (8 Oktober 2026): 239 tes rutin seluruh target/fitur lulus,
7 tes native tambahan lulus memakai Dexed dan output audio Windows, serta
9 tes vendor context/transport VST3 lulus. Noctave Bass juga lulus live-note
saat transport berhenti dan replacement capture. Tes gain/sustain memakai
Dexed karena fixture memerlukan kontrol gain kontinu yang tidak disediakan
bass petik. Clippy seluruh target/fitur bersih.

Monitoring diuji pada callback480 versus render128, drift±1000ppm,
jitter hingga5ms dan burst render selama20s per skenario. Input2 diuji
menyimpan semua1024 sampel gitar dengan gainRawunity dan sinyal terpusat.
Save/load, ramp/jump/inverse, durationWAV, count-inBPMlokal, cache invalidation,
waveform dan gesture UI asli termasuk menu/drag/undo/paste melewati tempo
juga lulus. Screenshot native viewport laptop diperiksa:
[Tempo lane](design/native-tempo-v033.png) dan [Input channels](design/native-inputs-v033.png).

Smoke input Windows10s: HD USB Audio Device48kHz menyediakan2kanal,
callback input/output480 frame, inputdrop0, monitorrebuffer0, outputunderrun2,
antreanoutput576 dan monitor912 frame. Estimasi monitoring53.2ms, bukan
pengukuran loopback; latensi driver/perangkat masih berlaku. Gitar fisik pada
port2 belum dimainkan secara langsung dalam pengujian ini.

Build release Windows x64 0.3.3 berhasil dan `dist/DAW.exe` cocok dengan
binary hasil build (SHA256 E1BB8A1204C859B7A63D05D17E15A9028B9760231C42715F286328C9FA18A7E7).
Smoke executable paket selama10s lulus:2kanal input, callback480/480,
inputdrop0, monitorrebuffer0, outputunderrun1, antreanmonitor960/output480,
estimasi monitoring51.7ms. Ini tetap estimasi jalur software/perangkat Windows.



Revisi 0.3.2 (8 Oktober 2026): clipboard dites dengan event pointer/keyboard
asli, termasuk Copy/Paste duplikat OS+Ctrl, select box/menu grup, exact
playhead 20.375, source offset, lock, Save As, velocity/fingering dan Undo.
Live clip audio diuji tumbuh/follow tanpa mengubah project, dengan transient
pendek yang tetap terlihat di antara kolom waveform; Raw unity
mempertahankan sample, mono routing tidak melemahkan input, noise processing
menjaga suara pelan di atas floor. Screenshot Settings/String detail/Mix
diperiksa pada viewport laptop. Seluruh 208 tes rutin lulus; 7 tes perangkat/plugin
bersifat opt-in. Uji tambahan Noctave Bass native membuktikan live note
menghasilkan audio saat transport berhenti dan editor ditutup. Tes count-in
pada output Windows nyata juga lulus setelah perubahan antrean. Clippy
seluruh target/fitur bersih. Stop menguras backlog sampai cutoff timestamp;
fallback finalisasi 2 detik memakai identitas take agar aman terhadap take baru.

Build release Windows x64 0.3.2 berhasil. Executable paket lokal lulus smoke
audio pada Microphone/Headphones (HD USB Audio Device), 48 kHz: callback
input/output 480 frame walaupun buffer diminta 256, antrean output 544 frame,
estimasi monitoring 29.5 ms, nol input drop, dan 2 output underrun selama
pemeriksaan dua detik. Estimasi ini bukan pengukuran loopback hardware;
latensi aktual masih mengikuti Windows/driver/interface.
Screenshot native: [Mic settings](design/native-mic-settings-v032.png) dan
[String detail](design/native-string-detail-v032.png).



Revisi 0.3.1 (8 Oktober 2026): 181 tes rutin lulus pada seluruh target/fitur;
7 kasus perangkat/plugin dilewati secara default. Tes count-in MIDI pada output
Windows nyata juga lulus secara terpisah: satu bar 4/4 pada 120 BPM memberi
aba-aba dua detik, onset MIDI dekat awal take, Stop/Cancel mengembalikan loop
serta tidak membuat take tambahan. Event controller pada pengujian disimulasikan;
controller fisik pengguna belum diuji langsung. Clippy seluruh target/fitur
bersih dan build release Windows x64 berhasil. Executable paket lokal juga
lulus smoke audio Realtek 48 kHz dengan callback 480 frame; satu underrun
tercatat pada startup pemeriksaan tersebut.

Regresi baru memeriksa dropdown senar nyata, fret 0-24, batas pitch, edit
pitch/durasi/seleksi per senar, rekaman anotasi fingering, sustain dan Note Off
lama setelah pergantian senar/project sync. Arrangement diuji lewat input
pointer dan teks asli: select box, move grup, menu posisi bar, ketik Start/Length,
resize section/harmony dan Undo. Mixer diuji untuk fader/keyboard/reset, mute/undo,
scroll channel dan master pada layout laptop; preview terbaru ada di
`design/native-mix-v031.png`.

Count-in WAV diuji tanpa perintah record tambahan dari UI: writer disiapkan
dulu, sample sebelum boundary audible dibuang, kegagalan writer dan input
overrun membatalkan request. Transport memperhitungkan antrean output dan
latensi perangkat. Close diuji untuk Save/Don't Save/Cancel, finalisasi take,
write failure, proyek bersih, dan deadline worker yang tidak menjawab.


Versi 0.3.0: 142 tes otomatis lulus dan clippy seluruh target/fitur bersih.
Sepuluh kasus DSP/editor/state/stop/edit/rekaman VST dijalankan dalam proses
terpisah dan lulus pada Dexed serta Vital. Noctave Bass terpasang juga lulus
audition saat transport berhenti dengan editor native terbuka, Note Off,
dan shutdown. Sepuluh tes string roll memeriksa edit MIDI nyata, kedua sisi
resize, seleksi/Delete/Undo, fret, zoom, live input, preview rekaman, serta
seluruh 7 senar terlihat pada laptop. Preview native Bass/Guitar berada di
`design/native-string-roll-bass.png` dan `design/native-string-roll-guitar.png`.
Uji aplikasi native dengan editor Bass terbuka juga selesai dengan exit code 0:
clip yang belum disimpan masuk recovery, state plugin 5.791 byte tersimpan,
dan file save awal tetap identik.

Masalah Bass direproduksi pada host lama: satu batch servis editor menahan
worker audio selama 4,267 detik. Pemisahan thread dan query asinkron menjaga
audio ketika editor terbuka; pengujian WASAPI nyata beserta hasil underrun
terukur dijelaskan di `VST3.md`. Startup/attachment tetap dibedakan dari
playback stabil, dan pengujian ini belum menjamin semua perangkat/preset.

Unit dan integration test memeriksa timing MIDI, sumber immutable, save/recovery,
Save As, waveform resampling, trim/seek/loop, gain/pan/mute/solo, PCM ekspor,
pitch/rest/bass/noise, pembatalan analisis dan hasil stale, render cache, finalisasi
rekaman dry, serta workspace pada resolusi laptop.

Validasi versi 0.2.2 pada 8 Oktober 2026: 115 tes otomatis lulus, clippy seluruh target/fitur
bersih, dan build release Windows x64 berhasil. Tes parameter/state,
audition dengan transport berhenti, Note Off, editor native, dan shutdown yang
memerlukan plugin terpasang dijalankan serial dan lulus pada Dexed serta Vital.
Pengujian jendela native dengan tiga editor Dexed terbuka berhasil menutup
aplikasi dan menyimpan clip yang belum disimpan ke recovery; save awal tetap utuh.
Controller fisik pengguna belum diuji; timing/routing/rekaman/undo diverifikasi
memakai event MIDI dan file take yang dihasilkan.

Regresi baru menguji Ctrl+wheel dengan pointer sebenarnya/multiple egui passes,
anchor beat/pitch, tinggi track dan transfer clip setelah resize, replace seluruh
clip overlap/lock, controller ke dua track armed, Undo semua take, serta sampling
CPU/RAM. Tes perangkat Realtek memverifikasi Stop/Play berulang dari awal dan
checkpoint bar8; DSP Dexed/Vital memverifikasi sequencer/cache diam ketika capture
tetapi input live tetap terdengar. Preview `design/native-multitrack.png` memakai
event MIDI simulasi dan angka CPU/RAM proses nyata.

Regresi VST terpasang memeriksa stop dengan volume 0.18, expression rendah dan
sustain aktif, serta 48 retrigger pada interval 60 ms dengan output float yang
tidak di-clamp. Dexed dan Vital mempertahankan parameter volume, peak saat stop
lebih rendah daripada playback, suara berakhir, dan retrigger tetap terbatas.
Release envelope plugin tetap mengikuti preset; pengujian ini tidak menjamin
semua vendor/preset memiliki perilaku yang sama.

Masing-masing kasus VST diperiksa dalam proses baru. Rangkaian kasus Vital pada
satu proses sempat abort saat editor dibuka setelah DLL dipakai pada thread tes
berbeda; penyebabnya belum pasti. Kasus terpisah serta aplikasi native dengan
editor Vital dan take live berhasil ditutup dengan recovery. Catatan lengkap
ada di `VST3.md`; ini belum merupakan sertifikasi semua lifecycle editor vendor.

`design/native-playback.png`, `native-recording.png`, dan `native-vst-drag.png`
memperlihatkan feedback baru dari aplikasi native. Rekaman pada preview memakai
input MIDI simulasi yang diberi label; controller fisik pengguna tidak disimulasikan
sebagai perangkat yang sudah teruji.

Editor Dexed terbukti mengubah working directory proses. Lokasi proyek, sumber,
recovery, settings, cache VST3, dan sesi baru kini memakai root absolut yang
disimpan saat startup. Ini mencegah editor vendor memindahkan file DAW.

Preview pada `design/native-*.png` diambil dari aplikasi Windows native. Tampilan
Arrange, Ideas, Mix, Instrument, dan layout 1366 × 768 diperiksa terhadap design
plan. Proyek untuk preview memakai WAV hasil render VST3 dan not MIDI uji;
label section/akor merupakan anotasi manual, bukan hasil generasi otomatis.

Smoke test instrumen pada mesin pengembangan: Dexed dan Vital menghasilkan
audio, parameter bisa diubah dan state dipulihkan. Editor native keduanya
berhasil attach, pump, close dan reopen. BBC Symphony Orchestra dan LABS
berhasil load dan state round trip. Scan menemukan 23 kelas VST3; satu plugin
x86 dilewati oleh host x64. Jumlah ini bergantung pada instalasi mesin.

## Batas yang perlu diketahui

- Kit MT external memakai satu instance induk untuk seluruh pad/lane. Layar
  SKIP versi free tetap dapat menahan audio pada instance kit baru, reload dan
  render offline; sekali mengaktifkan kit live cukup untuk seluruh pad pada
  instance itu. Per-pad FX/preset tone dan auxiliary-output DAW ditunda. State
  choke MT kini berada dalam satu kit bersama. Angka RAM/underrun live serta
  suara nyata setelah SKIP belum dinyatakan terverifikasi oleh cache sintetis.

- String/fret adalah anotasi editor untuk not MIDI. Protokol Noctave yang
  diperiksa memilih voice/senar otomatis dari pitch MIDI; belum ada perintah
  MIDI terverifikasi untuk memaksa senar tertentu atau menyinkronkan seluruh
  artikulasi dalam session native. Pilihan senar editor belum memaksa DSP.

- DSP plugin berjalan in-process pada render worker. Callback perangkat memakai
  SPSC ring tanpa file I/O atau plugin locks, tetapi crash DSP plugin masih
  dapat menutup DAW. Isolasi DSP penuh perlu proses host terpisah.
- WASAPI/CPAL dan ASIO dipakai pada Windows. Profil ASIO4ALL yang memilih HD USB
  telah diuji untuk lifecycle dan callback, tetapi pemisahan mic/gitar fisik
  DS-ORCA masih gagal menurut pengujian pengguna pada 0.3.7. Kasus ini dicatat
  sebagai AUDIO-001 dan investigasinya ditunda.
  Monitoring WASAPI mengoreksi drift capture/playback; sinkronisasi beberapa
  perangkat sekaligus dan kalibrasi round-trip latency otomatis belum tersedia.
  Koreksi residual posisi take manual tersedia; gunakan hasil loopback,
  bukan estimasi monitoring. Posisi rekaman masih perlu diukur sebelum produksi
  yang menuntut akurasi tinggi.
  Buffer aktual bergantung pada perangkat. Shared HD USB/Realtek 48 kHz memakai
  callback 480 frame meski permintaan 256 frame; startup/pemuatan instrumen
  masih dapat mencatat output underrun. Ini belum merupakan jaminan playback
  tanpa dropout pada beban produksi.
- VST3 audio-effect hosting mono/stereo, bus/group, send/return dan sidechain
  tersedia pada 0.28; detail batas ada di [routing mixer](MIXER_ROUTING.md).
  General instrument multi-output, MIDI output routing, parameter automation
  selain tempo, MPE dan program-change belum tersedia. Enam belas FX native
  dapat dipakai pada track, bus/return dan Master. Kualifikasi plugin/perangkat
  tetap mengikuti hasil uji yang dicatat; implementasi ini tidak menutup BBC
  multi-instance atau pemisahan input DS-ORCA yang ditunda.
- Tempo automation tersedia, namun WAV tidak di-warp/time-stretch. Perubahan
  tempo mempertahankan durasi sumber audio dalam detik. Impor not MIDI tetap
  mempertahankan tempo/meter sesi; ekspor membawa conductor tempo sesi.
- Analisis pitch untuk satu nada pada satu waktu. Akor, beatbox/drum dan campuran
  beberapa instrumen tidak diperlakukan sebagai transkripsi yang sudah akurat.
  Hasil tidak otomatis menimpa rekaman atau MIDI yang sudah diedit.
- Fondasi native Harmony/Fusion, Song Structure, Bassline, Rhythm, Mix Assistant
  dan Auto Mix tersedia. Learned style models, auto-arrange penuh, automation
  mixer per section, reference comparison dan validasi translation mastering memerlukan
  pekerjaan berikutnya. Score mix/master adalah heuristic pengukuran; source dan
  intent musikal tetap memerlukan review pengguna.
- Meter playback per track, installer/signing, dukungan semua plugin, dan
  pengujian perangkat MIDI fisik lintas vendor belum selesai.
- Recovery lebih baru tidak otomatis mengganti primary project yang valid.
  Buka file `.noctave.json.recovery` secara eksplisit untuk melanjutkan edit yang
  disimpan otomatis saat close; save terakhir tetap tersedia.

Referensi produk menyeluruh ada di `NOCTAVE_LAB_PLAN (2).md`. Fitur yang disebut
di rencana itu tidak dianggap sudah tersedia hanya karena tombol atau konsep
desainnya ada; daftar di atas membedakan perilaku nyata dari pekerjaan berikutnya.
