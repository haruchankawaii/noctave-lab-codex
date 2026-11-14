# Sky UI — native integration and PDF design revision

Versi 0.30.0 membawa komposisi Sky yang ringkas dari studi HTML/CSS ke aplikasi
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
**Add track** berada setelah lane terakhir di Arrange. Kontrol dan menu aplikasi
tambahan tersedia di menu nama aplikasi. Overview lagu dan lane tempo
automation bersifat opsional melalui **Overview and tempo automation** di menu
**…** pada Arrange; keduanya tidak memenuhi timeline secara permanen.

## Editor clip MIDI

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

Meter native menampilkan **output Master dan input audio live yang tersedia**.
Channel yang belum memiliki telemetry playback menampilkan tanda `—`; versi
ini tidak menambahkan meter playback per track/bus. Meter yang bergerak dalam
prototype HTML adalah ilustrasi desain, bukan bukti telemetry engine baru.

## Effects dan efek gitar

Tab **Effects** pada editor bawah menampilkan efek rack dalam kartu berurutan
yang dapat digeser horizontal. Kontrol efek native tersedia langsung di setiap
kartu; kartu memiliki bypass, hapus, dan kontrol urutan. Urutan efek, parameter,
preset, penghapusan, dan perpindahan insert tetap melalui transaksi rack.
Pemilihan target track, bus, atau Master tidak mengganti sumber audio/MIDI.

Guitar Denoise, Guitar Focus, drive/distortion, EQ, Pitch Shift, reverb, dan
efek native lainnya tetap mengendalikan DSP nyata. Perintah Guitar tone yang
sudah ada mempertahankan tindakan insert Denoise, Clear Octave, dan penggantian
rack Shoegaze Clarity beserta Undo-nya. Setiap kartu VST3 menyediakan tombol
editor vendor. Parameter generik VST3 hanya dibaca untuk satu efek terpilih
pada satu waktu; kartu VST lain perlu dipilih untuk menampilkan kontrol generiknya.

Grafik efek merupakan visualisasi konfigurasi/kontrol, bukan spectrum analyzer
live atau pengukuran kualitas suara. Status bypass sementara saat recording
tetap mengikuti mode recording yang ada; membuka Effects tidak menonaktifkan
proteksi latensi tersebut. Lihat [Audio effects](AUDIO_EFFECTS.md),
[Guitar effects](GUITAR_EFFECTS.md), dan [Instrument controls](INSTRUMENT_CONTROLS.md).

## Prototype, cakupan native, dan batas validasi

Revisi desain PDF telah diperiksa melalui **362 tes UI library**, lalu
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
