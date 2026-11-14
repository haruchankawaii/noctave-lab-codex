# Sky UI — native integration and PDF design revision

> **Status di `noctave-lab-gemini`:** Berbeda dari modul `noctave_lab/src/ui/*` pada dokumen historis 0.30.0 di bawah, repository `noctave-lab-gemini` mengimplementasikan **Sky UI baru di `src/views/*`, `src/theme.rs`, `src/widgets.rs`, `src/phosphor.rs`, dan `src/phosphor_codepoints.rs`** di atas 80 modul engine/backend `noctave_lab` 0.30.0. Catatan tambahan dan perbedaan implementasi aktual ditandai per bagian di bawah; rincian audit lengkap ada di [Status implementasi](IMPLEMENTATION_STATUS.md).

Versi 0.30.0 (upstream `noctave_lab`) membawa komposisi Sky yang ringkas dari studi HTML/CSS ke aplikasi
native Rust/egui. Revisi berikutnya mengikuti desain PDF untuk header, Mixing,
dan editor Instrument, dengan font Manrope serta angka JetBrains Mono.
Native Ideas mempertahankan alur Raw Ideas yang sudah terhubung. Rack efek berada
di tab Effects pada editor bawah. Header, Library, inspector, Mixing, dan rack
efek menggunakan state
proyek serta aksi aplikasi yang sama dengan fitur sebelumnya.
Kontrol native bekerja melalui jalur rekaman, routing, instrumen, dan efek yang
sesungguhnya. Prototype browser tetap tersedia untuk meninjau desain; prototype
itu bukan engine audio aplikasi.

## Header dan panel samping

Header satu baris memuat logo/proyek, navigasi **Arrange / Ideas / Mixing**,
kontrol playback bulat, panel posisi transport biru gelap, loop, snap,
CPU/RAM, alat musik, dan Export. Pada jendela sempit kontrol membungkus agar
tetap dapat dijangkau. **Guitar tuner** dan **Chord Map** berada tepat di
sebelah meter RAM.

Klik logo untuk menampilkan atau menyembunyikan Library. Tombol inspector
berada setelah **Export**. Keduanya menyembunyikan atau menampilkan panel secara
independen. Menutup panel tidak menghapus track, mengosongkan rack, atau
mengubah parameter proyek.

Klik nama **Noctave Lab** untuk membuka menu **File / Edit / View**. Klik
panel posisi transport biru gelap untuk mengatur **BPM**, meter, key, rentang
loop, dan metronome. Popover tersebut juga menampilkan meter Master serta
akses **Song structure**. Nilai CPU/RAM berasal dari proses DAW dan plugin
yang dimuat, bukan penggunaan seluruh sistem.

Inspector kanan menyesuaikan workspace:

- **Arrange / Ideas:** sidebar track/layer berisi nama dan tipe, sumber
  input/instrumen, output routing, serta daftar insert dengan bypass. Klik nama
  insert atau **Open effects** untuk membuka tab Effects di editor bawah;
  **Add effect** membuka Library Effects.
- **Mixing:** tab **Channel / Effects / Routing** mengikuti track, bus/return,
  atau Master yang dipilih untuk pengaturan channel, insert, output, dan send.

**Song structure** pada popover transport membuka editor Song yang terhubung
ke proyek. Kontrol key memilih key/mode untuk alat harmony; nada yang sudah direkam
tetap memakai pitch aslinya.
**Add track** pada `noctave_lab` berada setelah lane terakhir di Arrange, sedangkan di **`noctave-lab-gemini` (`src/views/arrange.rs`)** toolbar Arrange menyediakan **+ MIDI** dan **+ Audio** (tombol pembuatan layer **+ Idea** belum tersedia). Kontrol dan menu aplikasi tambahan tersedia di menu **Noctave Lab**, dan nilai **time signature** (`4/4`, `6/8`, dll.) pada transport popup header dapat diedit langsung dan menyinkronkan grid Arrange/Piano Roll.

> **Belum terporting ke `src/views/*`:** **Overview dan lane tempo automation**, indikator status **count-in** (`count_in_beats_remaining`) dan bypass efek latensi rendah saat recording (`low_latency_recording_active`), serta sebagian besar shortcut keyboard lanjutan (lihat [SHORTCUTS.md](SHORTCUTS.md)).

## Editor clip MIDI

Pada **`noctave-lab-gemini` (`src/views/bottom_dock.rs` dan `src/views/mod.rs`)**, mode **Pointer** pada piano roll mendukung klik untuk menggambar not, resize tepi kiri/kanan not, *marquee box selection* saat menahan & menyeret kursor pada area kosong, serta pemindahan not terpilih dengan drag mouse maupun tombol arah (`Arrow Up/Down/Left/Right`). **Ctrl + Scroll** melakukan zoom horizontal pada grid piano roll dan timeline Arrange.

Catatan perilaku baseline `noctave_lab` 0.30.0:

Piano roll memakai satu canvas selebar editor. **Properties** dan **Tools**
berada di menu **…**, sehingga panel pengaturan tidak memotong area not.
Inspector track dan clip terbuka memiliki konteks independen: memilih track
gitar dapat tetap memperlihatkan clip piano yang sedang diedit. Saat idle,
label instrumen dan highlight MIDI mengikuti track pemilik clip tanpa mengubah
pilihan Inspector. Klik key/note, menggambar, atau menyeret not memfokuskan
track pemilik clip sebelum audisi dan membersihkan target bus/Master sebelumnya.
Preview rekaman MIDI yang masih berjalan juga menggunakan track pemilik take.

## Library

Library kiri menggunakan daftar ringkas tanpa mewajibkan pembukaan folder
vendor atau kategori. Tab **All / Instruments / Effects / Media** membatasi
hasil. Pencarian mencocokkan semua kata terhadap nama, vendor, kategori, dan
tipe resource; mengganti tab mempertahankan teks pencarian.

- **Noctave Synth / Drums:** klik untuk memuat, atau drag ke track MIDI maupun
  area tambah track. Pelepasan pada target valid mengirim satu aksi pemuatan
  engine. Penggantian dan checkpoint Undo tetap dimiliki aplikasi. Track audio,
  Raw Idea, target yang tidak lagi ada, dan lane di balik popup tidak menerima
  drop native. Dari Ideas, pemuatan native membuka track MIDI di Arrange;
  sumber Raw Idea dipertahankan.
- **Instrumen VST3:** drag atau double-click tetap memakai pemuatan instrumen
  yang ada. Track MIDI menerima instrumen; area kosong dapat membuat track
  baru. Drop VST3 pada Raw Idea di Ideas tetap memilih instrumen preview MIDI.
- **Efek native / VST3:** drag ke track, bus, Master, atau posisi dalam rack.
  Double-click menambahkan efek ke rack terpilih. Menu konteks efek native
  menyediakan target rack/track/Master secara eksplisit.
- **Media:** memilih clip audio/MIDI yang sudah berada dalam proyek membuka
  editor clip tersebut. Library tidak menjadi browser untuk folder filesystem
  yang tidak terkait proyek.

Menu ikon di header Library mempertahankan impor audio/MIDI, scan VST3,
scan folder lain, akses Media, serta efek Master. Binary plugin tetap
menggunakan instalasi pengguna.

## Instrument

Tab **Instrument** memakai judul instrumen yang lebih besar, akses jendela
plugin, **More**, **All notes off**, serta Freeze/Unfreeze. **DAW note hold**
berada di **More**; memindahkan kontrol tersebut tidak mengubah nilai yang
tersimpan atau Release asli plugin.

Kontrol generik VST3 disusun dalam kelompok **Performance**, **Space & stereo**,
dan **Instrument & tone**. Performance memakai dua kolom pada ruang yang cukup;
kelompok lain menyesuaikan jumlah kolom dengan lebar panel. Setiap kartu
menampilkan nama, reset, kenop, nilai asli plugin, dan bar nilai. Pencarian,
**Technical values**, dan parameter lanjutan yang divirtualisasi tetap tersedia.
Instrumen native mempertahankan editor khususnya dengan tema yang sama.

## Mixing

Track dan bus/return memakai strip vertikal dalam area yang dapat digeser
horizontal. **Master tetap di sisi kanan area console**, sehingga tidak ikut
hilang ketika jumlah channel melebihi lebar viewport. Pemilihan channel
mengarahkan inspector ke channel tersebut; rack track, bus, dan Master tetap
memiliki identitas masing-masing. Tab **Channel / Effects / Routing** hanya
digunakan oleh inspector workspace Mixing.

Console mengikuti desain PDF: strip putih berbingkai biru, cap channel,
insert, pan ringkas, mute/solo, fader dengan skala dB, nilai gain, dan output.
Chip **Track / Bus / Return** memilih channel pertama dari kelompok tersebut;
chip ini merupakan navigasi pemilihan, bukan filter yang menyembunyikan strip.
Signal path pada inspector menampilkan jumlah insert dan tujuan output
sebagai pill, lalu kontrol Output serta Sends.

Fader dB, pan, mute/solo, insert, output, send pre/post, group, dan return
mengubah state yang dipakai routing/DSP aplikasi. Mix Assistant, Auto Mix,
dan mastering dibuka sebagai panel review sesuai permintaan dan tetap memakai
analisis/render yang sudah ada. Detail semantik routing dan batasnya ada di
[Mixer routing](MIXER_ROUTING.md).

Meter native pada engine saat ini menyediakan **output Master dan input audio live yang tersedia**.
Pada desain baseline `noctave_lab` 0.30.0, channel strip non-Master menampilkan tanda `—` karena telemetry playback per track/bus belum tersedia.
**Catatan audit `noctave-lab-gemini` (`src/views/mixing.rs`):** strip non-Master saat ini menampilkan bar meter sintetis hasil penskalaan peak Master dengan gain fader (`gain * 0.45 * master_peak`), bukan telemetry playback per channel dan bukan tanda `—`. Meter pada prototype HTML tetap hanya ilustrasi desain.

Mixer pada `noctave-lab-gemini` belum menautkan tombol **StopAutoMixPreview**, **StopMasterPreview**, **ApplyAutoMaster**, maupun **ResetMaster** pada panel review Auto-Mix / Master Assistant.

## Effects dan efek gitar

Tab **Effects** pada editor bawah menampilkan efek rack dalam kartu berurutan
yang dapat digeser horizontal. Di **`noctave-lab-gemini` (`src/views/bottom_dock.rs`)**, setiap kartu efek memakai susunan vertikal ringkas (header di atas → visualisasi efek di tengah → knob kontrol di bawah) sesuai revisi PDF/user, dengan bypass, menu opsi/preset, hapus, dan pindah urutan kiri/kanan. Setiap efek pada Library juga memiliki ikon kategori/tipe masing-masing, serta mendukung drag-and-drop instrumen/efek ke track.

Parameter generik VST3 hanya dibaca untuk satu efek terpilih pada satu waktu (hingga 16 parameter dalam grid 2 kolom di kartu VST3, plus tombol **Open Plug-in Window**). Namun, kontrol **sidechain routing** (`effect_sidechain_supported`) **belum ditautkan ke UI `src/views/`** pada `noctave-lab-gemini`.

Guitar Denoise, Guitar Focus, drive/distortion, EQ, Pitch Shift, reverb, dan
efek native lainnya tetap mengendalikan DSP nyata. Perintah Guitar tone yang
sudah ada mempertahankan tindakan insert Denoise, Clear Octave, dan penggantian
rack Shoegaze Clarity beserta Undo-nya.

Grafik efek merupakan visualisasi konfigurasi/kontrol, bukan spectrum analyzer
live atau pengukuran kualitas suara. Lihat [Audio effects](AUDIO_EFFECTS.md),
[Guitar effects](GUITAR_EFFECTS.md), dan [Instrument controls](INSTRUMENT_CONTROLS.md).

## Prototype, cakupan native, dan batas validasi

**Status verifikasi `noctave-lab-gemini` saat ini (perbedaan terhadap upstream 0.30.0):**

- Suite UI baru `src/views/*.rs` saat ini memiliki **0 unit test UI** (seluruh 34 file modul UI lama di `noctave_lab/src/ui/*` beserta unit test-nya telah diganti oleh `src/views/*`, `theme.rs`, `widgets.rs`, dan `phosphor*.rs`).
- `cargo clippy --bin noctave-lab` menghasilkan **216 warning** pada target `lib` (target bin bersih tanpa warning), serta warning *future-incompat* `f32: From<f64>`.
- `cargo clippy --all-targets --all-features` dan build `--features ui-screenshot` **gagal kompilasi** karena mismatch aritas pada `src/humming_guide_ui.rs:53` yang memanggil `self.ui.prepare_library_search_screenshot("BBC")`, sedangkan `src/ui.rs:1780` mendefinisikannya tanpa parameter (`&mut self`).
- Hasil re-run unit test backend & core app di repo ini dicatat langsung pada [Status implementasi](IMPLEMENTATION_STATUS.md).

**Catatan historis pemeriksaan kode upstream `noctave_lab` 0.30.0 (sebelum port `noctave-lab-gemini`):**

Revisi desain PDF pada repository asal (`noctave_lab`) telah diperiksa melalui **362 tes UI library**, lalu
**14 tes Mixing** dijalankan kembali setelah perataan label strip. Semuanya
lulus. Clippy seluruh target/fitur bersih dengan `-D warnings`.
Preview native terbaru tersedia di
[header/Arrange](design/pdf-revision/arrange.png),
[Mixing](design/pdf-revision/mixing.png), dan
[Instrument](design/pdf-revision/instrument.png).
Gambar memakai fixture QA offline; daftar kontrol BBC berasal dari snapshot
parameter, tanpa membuka perangkat audio atau mengklaim suara plugin diuji.

Sebelum revisi PDF, pada revisi rack Effects, 39 tes efek dan 357 tes UI library lulus dengan dua
thread. Preview revisi menggunakan fixture sintetis dan audio offline;
perangkat fisik serta seluruh plugin pihak ketiga belum diuji ulang.
Angka historis ini tidak menjadi hasil pengujian revisi PDF terbaru.

`docs/design/sky-v2/index.html` tetap merupakan prototype interaksi offline.
Take, waveform, meter, dan analisisnya bersifat ilustratif. Prototype masih
memuat layar Sound, sedangkan native menggunakan tab Effects bawah. Alur tiga langkah Ideas di
prototype adalah studi interaksi; native Ideas mempertahankan rekaman,
analisis Raw Ideas, preview, dan Apply yang sudah terhubung ke proyek.
File Figma belum diselaraskan ke revisi native.

Pemeriksaan historis kode 0.30.0 sebelum revisi UI ini lulus: **1.263 tes** pada suite lengkap seluruh target/
fitur, dengan **39 tes khusus tetap diabaikan**. Setelah penyesuaian terakhir
pada pane Sound saat itu, **349 regresi UI** dijalankan kembali dan lulus. Clippy seluruh
target/fitur bersih dengan `-D warnings`. Suite memakai dua thread agar tes
worker dengan batas waktu tidak berebut CPU dengan render audio yang berat.
Angka tersebut adalah hasil versi sebelumnya, bukan bukti bahwa revisi UI
terbaru atau semua perangkat dan plugin telah diuji.

Ekspor fixture native pada Draft 48 kHz menghasilkan WAV identik byte demi
byte dengan versi 0.29.0 (SHA-256
`85dc4697e75979c8825b20fd5eb35c447a4f9c411841961a5df177a878b44a39`).
Ini memeriksa fixture tersebut; pengujian perangkat dan plugin fisik khusus
belum diulang.

Preview historis berikut ditangkap dari aplikasi Rust sebelum revisi Effects
dengan fixture QA sintetis dan
audio device dinonaktifkan:
[Arrange](design/sky-v2/native-previews/arrange.png),
[Mixing](design/sky-v2/native-previews/mixing.png), dan
[efek gitar](design/sky-v2/native-previews/guitar-effects.png).
UI memakai state dan widget native; gambar ini terpisah dari preview HTML.

Jalankan `dist/Open DAW.cmd` agar direktori kerja memakai profil dan runtime
paket. Bukti ekspor fixture di atas berasal dari executable 0.30.0 sebelumnya;
hasil itu tidak otomatis memverifikasi binary yang dibangun setelah revisi UI.

Perintah pemeriksaan rilis dari root repository, setelah environment ASIO
disiapkan, adalah:

```powershell
. ./scripts/asio-build-env.ps1
cargo test --offline --all-targets --all-features -- --test-threads=2
cargo clippy --offline --all-targets --all-features -- -D warnings
cargo build --offline --release
```

Keberhasilan pemeriksaan software tidak menyatakan seluruh plugin atau
perangkat audio telah terkualifikasi. **AUDIO-001, AUDIO-002, dan MIDI-001 tetap
terbuka dan ditunda** sesuai catatan masing-masing. Integrasi UI ini tidak
menutup pemisahan input DS-ORCA, BBC multi-instance, atau validasi musikal
ketelitian transkripsi. Batas engine lainnya tetap mengikuti
[Status implementasi](IMPLEMENTATION_STATUS.md).
