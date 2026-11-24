# Menggunakan aplikasi DAW (`noctave-lab-gemini`)

> **Status UI `noctave-lab-gemini`:** Implementasi native di repository ini menggunakan antarmuka **Sky Blue UI** (`src/views/*`, lihat [SKY_UI.md](SKY_UI.md)) di atas engine backend **`noctave_lab` 0.30.0**. Seluruh kontrol transport, track `+ MIDI`/`+ Audio`/`+ Idea`, Tempo automation lane, clipboard/shortcut keyboard, sidechain routing, dan meter Mixing jujur sudah terhubung penuh.

Aplikasi native memakai tiga workspace (**Arrange / Ideas / Mixing**) yang berbagi satu transport dan proyek.

## Mulai dari proyek kosong

1. Buka ikon **Settings**, pilih output dan input, lalu **Apply audio settings**.
2. Gunakan tombol **+ MIDI**, **+ Audio**, atau **+ Idea** di toolbar Arrange (atau menu klik-kanan track; menu File juga mendukung impor audio/MIDI). Tab **Ideas** menampilkan track ide beserta preview instrument-nya.
3. Untuk audio, pilih track lalu aktifkan ikon lingkaran **Arm**. Aktifkan ikon speaker **Monitor** hanya bila
   monitoring input diperlukan. Gunakan headphone saat monitoring mikrofon.
4. Tekan **Record** atau **R**. Aplikasi memberi hitungan klik selama satu bar
   sesuai BPM dan meter proyek, kemudian otomatis merekam. **End take** atau
   **Stop** juga dapat membatalkan count-in. Not dan audio selama aba-aba tidak
   masuk take; hasil rekaman masuk sebagai clip dan file sumber dipertahankan.
5. Simpan proyek dengan **Ctrl+S**. Audio hasil rekaman disimpan sebagai aset
   proyek dan perlu dibawa bersama proyek ketika dipindahkan ke komputer lain.

## Instrumen VST3

Buka **Browser → Instruments → vendor**, tekan ikon **Scan**, lalu drag
instrumen ke header/lane track MIDI. Drop ke area kosong arrangement membuat
track baru. Double-click
instrumen memuatnya ke track MIDI terpilih, atau membuat track bila perlu.
Editor native terbuka setelah instrumen siap; track dipilih, di-arm dan siap
dimainkan. Tab **Instrument**
menampilkan parameter generik yang diberikan plugin. Nilai parameternya
dinormalisasi ke rentang 0–1.
**Open plug-in window** membuka editor native instrumen bila plugin menyediakannya.
Parameter read-only tidak dapat diubah; **Reset** mengembalikan nilai default
parameter yang diberikan plugin.

Double-click lane MIDI kosong untuk membuat clip. Double-click area kosong di
piano roll untuk menambahkan not. Keyboard piano di kiri bisa digunakan untuk
mendengarkan instrumen yang dipilih. **All notes off** menghentikan not yang
masih berbunyi.

Piano roll secara default mempunyai **88 tuts dari C0 sampai D#7**
(MIDI 12–99). Scroll vertikal mencapai seluruh rentang itu; Fit hanya
memusatkan tampilan pada not clip dan tidak mempersempit rentang keyboard.
**View → Full MIDI range · 128 keys** membuka MIDI 0–127; Fit juga memperluas
rentang ketika clip berisi not di luar default 88 tuts. Dasar keyboard
komputer A–J di View terpisah dari rentang piano roll.

Hover pada tuts memperlihatkan nomor MIDI. Nama oktaf antarplugin dapat
berbeda: kick default MT-PowerDrumKit adalah **MIDI 36**, yang dilabeli C1
oleh MT dan C2 di aplikasi ini. Perbedaan label tidak mengubah pitch atau
memerlukan transpose. Lihat [penjelasan resmi MT](https://www.powerdrumkit.com/help-page.php?os=General&topic=reaper_octave_offset).

MIDI input dipilih melalui ikon **Settings**. Satu input yang tersedia atau
perangkat yang sebelumnya dipilih dihubungkan otomatis; pilihan disconnect
disimpan. Perangkat yang dicabut dan dipasang lagi ditemukan secara berkala.
Track MIDI yang armed dapat merekam
permainan MIDI; keyboard komputer **A W S E D F T G Y H U J** memainkan satu
oktaf kromatik pada track MIDI yang dipilih. Input audio tidak diperlukan untuk
rekaman not MIDI. Impor MIDI mempertahankan tempo proyek aktif; timing not
dipetakan dalam beat.

Semua track MIDI yang **Arm** aktif merekam controller bersamaan. Pilihan clip
tidak membatasi rekaman ke satu track; klik track lain saat record untuk melihat
piano roll take tersebut. Playback clip/cache lama pada track yang direkam diam
selama capture, sedangkan input live dan backing track lain tetap berbunyi.

Rekam ulang mengganti **seluruh clip MIDI lama yang beririsan** dengan rentang
take baru. Clip di bagian lain tetap ada. Take kosong tidak menghapus clip lama.
Satu **Undo** memulihkan semua track yang diganti. Clip terkunci pada bagian
mendatang harus dibuka sebelum replacement recording dimulai.

Saat record, clip sementara langsung tampil; not yang ditahan memanjang di
arrangement dan piano roll. Record membuka editor not dan memperlihatkan track
serta area waktunya. Take baru disimpan sebagai clip setelah record selesai.
Tuts menyala dari input controller dan sustain; Note Off/Stop/Panic melepasnya.
Playhead piano roll mengikuti transport dan auto-scroll saat keluar viewport.
Scroll/edit manual menunda follow selama 2 detik. Kartu nama/vendor instrumen
tetap terlihat di cursor saat VST diseret.

Audio tetap diputar pada kecepatan asli ketika BPM berubah. Panjang clip dan
source offset audio disesuaikan agar durasi dalam detik tetap; time-stretch belum
tersedia. Titik awal clip tetap mengikuti posisi beat arrangement.

## Mengedit arrangement

- Klik clip untuk memilih; Ctrl/Shift-click menambah atau mengurangi seleksi.
  Drag area kosong dengan tool Cursor untuk select box; tahan Shift/Ctrl untuk
  menambah seleksi. Delete menghapus semua clip terpilih yang tidak terkunci.
  Drag badan clip terpilih memindahkan grup; double-click membuka editor.
- Drag badan clip untuk memindahkan waktunya atau ke track yang kompatibel.
  Drag tepi untuk trim.
- Snap mengikuti grid yang dipilih. Tahan **Alt** untuk bypass sementara.
- Field **Start**, **Length**, dan **Source offset** menyediakan cara numerik
  untuk mengatur timing. Offset sumber dihitung dalam beat.
- Klik kanan clip untuk membuka editor, menyalin, memotong, menggandakan, membelah di playhead, mengunci, atau menghapusnya. Jika beberapa clip bertumpuk, menu berlaku untuk clip teratas. Buka kunci sebelum memotong atau menghapus clip.
- Klik kanan nama track atau tombol **M/S/R/I/A** di daftar track untuk membuka menu track. Dari sini kamu bisa menambah atau menggandakan track dan membuka rak efek. Menu yang sama tersedia pada nama channel track di **Mixing**.
- Klik ruler untuk memindahkan playhead. **Zoom** dan slider **Scroll timeline**
  mengatur area yang terlihat; **Shift + wheel** menggeser timeline horizontal.
- **Ctrl + wheel** di arrangement/MIDI track: zoom waktu di sekitar cursor.
- Drag batas bawah track untuk mengubah tinggi lane, 48–320 px. Tinggi/zoom ini
  adalah preferensi tampilan sesi dan tidak masuk transaksi undo atau file project.
- **+ Section / + Chord** membuka form nama, **Start bar**, dan **Length in bars**.
  Klik angka untuk mengetik atau drag untuk mengubah nilai. Bar dihitung mulai 1.
  Drag badan region Song sections/Harmony pada ruler master untuk memindahkan;
  drag tepi kiri/kanan untuk mengubah panjang. Klik kanan region untuk mengedit
  nama, posisi/panjang bar, atau menghapusnya. Edit mendukung Undo/Redo.
- Klik kanan bagian kosong pada lane untuk menempel clip, membuat clip MIDI sepanjang satu atau dua bar, mengimpor WAV/MIDI, atau menambah section. Semua perintah berlabel **Here** memakai awal bar yang diklik.
- Klik kanan judul **TRACKS** atau **IDEAS**, atau ruang kosong di bawah track terakhir, untuk menambah track MIDI, Audio, atau Idea. Jika kamu mengklik sisi timeline, tersedia juga pilihan untuk membuat clip atau section pada bar tersebut.
- **Click** mengaktifkan metronome selama transport berjalan.

Di piano roll, ikon panah **Select** mengaktifkan seleksi. Drag area kosong untuk
select box, **Shift** untuk menambah seleksi, atau **Ctrl/Shift-click** not.
**Ctrl+A** memilih semua not. **Delete/Backspace** atau ikon trash menghapus
seluruh not terpilih; clip tetap ada saat fokus berada di editor not. Klik kanan
not atau area seleksi membuka Copy/Cut/Paste/Delete. Ctrl+C/V juga berlaku
untuk not di piano roll dan string roll.
Drag not untuk memindahkan seluruh seleksi dan drag tepi kiri/kanan untuk
mengubah panjang. Klik not atau key piano mengirim audition melalui VST3,
termasuk saat transport berhenti. Ikon pensil **Draw** membuat not pada klik;
double-click juga menambahkan not. **Fit** menampilkan rentang pitch dan waktu
clip, sedangkan menu **View** mengatur zoom. **Quantize** mengikuti grid. Tombol transpose mengubah not
terpilih atau seluruh clip bila tidak ada not terpilih. Velocity, posisi dan
panjang not terpilih juga dapat diisi langsung. **Lowest note** mengatur rentang
piano yang terlihat.

**Ctrl + wheel** di strip tuts piano mengubah pitch zoom. Pada grid not MIDI,
gestur yang sama mengubah time zoom dengan beat di bawah cursor tetap. Wheel
ini tidak mengubah skala seluruh UI dan tidak melakukan scroll/pan bersamaan.

Toolbar menampilkan **CPU** proses DAW terhadap kapasitas seluruh inti CPU,
serta **RAM** resident dalam MiB, termasuk VST yang dimuat. Nilai diperbarui
sekali per detik; CPU pertama belum tersedia hingga ada dua sampel. Meter ini
terpisah dari indikator output underrun pada status bar.

## String roll Noctave

Track Noctave Bass/Guitar membuka **String roll** pada editor clip. Jumlah baris
dan label senar mengikuti tuning instrumen: versi Bass yang diperiksa memiliki
5 senar B/E/A/D/G, sedangkan Guitar memiliki 7 senar Drop G. Tab **Piano roll**
tetap tersedia untuk not MIDI yang tidak dapat dipetakan ke senar.

Dropdown **All strings** menampilkan overview seluruh senar. Pilih **String 1**,
**String 2**, dan seterusnya untuk membuka detail satu senar: 25 baris fret 0-24
dengan nama pitch nyata, misalnya A1 sampai A3 pada senar A bass standar.
Senar 1 adalah senar bernada tertinggi; label open string mengikuti tuning
aktual yang dibaca dari state instrumen.

Pada detail, Draw/double-click membuat not pada fret yang diklik. Drag vertikal
mengubah fret pada senar yang sama; drag horizontal mengubah waktunya.
Drag kedua tepi mengubah durasi. Overview tetap menyediakan pengaturan **Fret**
untuk draw; drag vertikal di overview memindahkan not ke senar lain. Select box,
Delete, Ctrl+A, Undo, Quantize, audition, playhead dan preview rekaman memakai
alur MIDI yang sama. Seleksi detail hanya mengenai not senar aktif. Ctrl+wheel
pada label mengatur tinggi baris, sedangkan pada grid mengatur zoom waktu.

Memilih detail satu senar menghubungkan controller MIDI untuk rentang pitch
open string hingga fret 24. Koneksi tetap aktif saat membuka Piano roll,
Instrument, Mix, Ideas, Settings, track lain, atau menutup editor. **All strings**
memutus koneksi pada track tersebut. Pergantian senar melepas
not dan sustain lama; rekaman menyimpan pilihan senar/fret. Track MIDI biasa
tetap mengikuti routing armed/selected dengan rentang keyboard penuh.

Not disimpan sebagai pitch MIDI beserta anotasi senar/fret. Plugin Noctave saat
ini memilih voice/senar otomatis dari pitch MIDI; protokol yang diperiksa tidak
menyediakan perintah MIDI untuk memaksa senar tertentu. Anotasi editor menjaga
fingering pilihan pengguna, tetapi belum memaksa pilihan senar pada DSP plugin.

## Ideas dan Mix

Workspace **Ideas** menampilkan track ide. Pilih role per layer, arm layer
berikutnya, lalu rekam sambil mendengar layer sebelumnya. Playback layer mentah
tidak memerlukan analisis. **Analyze take** atau **Re-analyze take** mendeteksi not monofonik dari
rekaman dengan analisis pitch lokal. Hasil menampilkan not, confidence dan
peringatan untuk diperiksa dahulu. Confidence mengukur kejelasan pitch, bukan
kualitas musikal; beatbox, akor dan audio dengan banyak instrumen memerlukan
analisis lain.

Klik tombol pitch pada tabel hasil untuk mendengarkan not melalui instrumen
MIDI yang dipilih. **Apply as new MIDI layer** membuat clip MIDI
turunan yang bisa dikoreksi di piano roll. Dropdown take memilih sumber asli;
**A · Raw audio** dan **B · Interpreted MIDI** membandingkan seluruh take.
Analisis ulang tidak menimpa MIDI yang sudah diedit. Mesin
komposisi Noctave untuk harmoni, drum dan generasi lagu belum disertakan.

Pada tab **Instrument**, **Freeze instrument** merender track menjadi cache
playback untuk mengurangi CPU. MIDI dan state plugin dipertahankan; **Unfreeze**
mengaktifkan instrumen lagi. Cache bergantung pada sumber, timing, tempo dan
state instrumen; edit yang mengubah sumber membatalkan cache lama. Gain dan pan
mixer tetap dapat diubah saat menggunakan cache.

Editor **Ideas → Interpretation** sekarang mempunyai pemilihan take, strength
**Exact/Balanced/Loose/Pretty**, **Lock take/pitch/rhythm**, context **Song section**
dan perbandingan **A · Raw audio / B · Interpreted MIDI** satu take. Evidence
Hz/periodicity per not dan batas frasa tersimpan bersama proyek. Pilih instrumen
audition untuk MIDI, lalu **Apply as new MIDI layer** membuat alternatif yang
dapat diedit tanpa menimpa WAV atau MIDI lama. [Panduan Raw Ideas](RAW_IDEAS.md)
menjelaskan batas role monofonik, hasil stale dan perilaku lock.

Editor **Effects** menyediakan preset factory per efek; empat efek Guitar &
Drive mempunyai preset Modern metal, Djent, Shoegaze, Post rock dan alternatif
genre lainnya. Drag knob ke atas/kanan, **Shift** untuk fine adjustment,
arrow keys setelah knob fokus, klik nilai angka untuk input langsung dan
double-click untuk default kontrol. **Reset** mengembalikan seluruh parameter.
Preset dan satu gesture knob masing-masing menjadi satu Undo. Super Thin
memiliki low/high cut, resonant focus dan edge untuk layer gitar sangat tipis.
[Panduan efek gitar](GUITAR_EFFECTS.md) berisi karakter dan susunan genre.

Editor **Harmony** dibuka melalui toolbar atau tab bawah. Pilih Discover,
Follow Existing atau Generate, source/range/section, key/genre/mood dan seed.
Generate memberikan tiga kandidat; koreksi/transpose tetap transient sampai
**Apply as new MIDI alternative**. Pilih VST3 MIDI track untuk **Preview chords**.
Chord lane mendukung klik kanan **Lock/Unlock chord**; locked chord menolak
move/trim/delete hingga di-unlock. [Panduan Harmony](HARMONY.md) menjelaskan
ranking, partial regeneration dan pemulihan preview.

Workspace **Mix** menampilkan channel strip dengan nama/source track, pan,
Mute/Solo/Record/monitor, fader gain dalam dB, serta detail channel yang dapat
dibuka. Drag fader, gunakan tombol panah setelah memilih fader, atau klik
angka gain untuk mengetik. Home/double-click fader mengembalikan 0 dB. Master
stereo tetap terlihat saat channel digeser horizontal. Meter master menunjukkan
output nyata; meter input audio aktif ketika track armed. Meter playback per
track belum tersedia. Slot instrumen membuka pengaturan track yang dipilih.

## Browser dan Effects

Folder **Browser** mengelompokkan **Instruments** menurut vendor,
**Audio Effects** menurut kategori, **EQ / Mastering**, serta **Project Files**
menurut track. Buka/tutup folder atau ketik nama pada pencarian.

Pilih track, lalu buka tab **Effects** di samping **Clip**/**Instrument**.
Tombol **Track effects** di Mix juga membuka rack. Tarik efek dari browser ke
track, channel strip, atau rack; double-click efek menambahkannya ke target
yang aktif. Klik kartu untuk mengatur parameter dan drag header kartu untuk
mengubah urutan. Checkbox melakukan bypass, **×** menghapus efek, dan
Ctrl+Z mengembalikan perubahan.

Pilih **Master output** di dropdown rack atau **Master effects** pada Mix
untuk mengolah seluruh track. **Add mastering chain** menambahkan EQ,
Compressor dan Limiter. Grafik EQ mempunyai delapan node yang dapat didrag;
pilih band untuk mengatur filter, frequency, gain dan Q.
Panduan lengkap ada di [Audio effects](AUDIO_EFFECTS.md).

## Keyboard

**Aktif di `noctave-lab-gemini` (`src/views/mod.rs::handle_shortcuts`):**

- **Space**: play / pause transport (saat tidak fokus di input teks).
- **R**: mulai / hentikan rekaman pada track terpilih atau track armed pertama (saat tidak fokus di input teks).
- **Home**: atur playback start dan rewind playhead ke beat `0.0` (Bar 1).
- **Escape** menutup menu yang sedang terbuka. Saat semua menu tertutup, **Escape** menutup modal aktif, membersihkan seleksi not piano roll, dan mengirim **Panic** (All Notes Off).
- **Ctrl+N / Ctrl+O**: New Project / Open Project.
- **Ctrl+S / Ctrl+Shift+S**: Save / Save Project As.
- **Ctrl+Z**: undo; **Ctrl+Shift+Z** atau **Ctrl+Y**: redo.
- **Ctrl+C / Ctrl+X / Ctrl+V**: Copy / Cut / Paste not terpilih di editor Clip, atau clip terpilih di timeline (paste di posisi playhead).
- **Ctrl+D**: Duplicate not terpilih atau clip terpilih (`Project::duplicate_clip`).
- **Ctrl+E**: Split clip terpilih pada posisi playhead (`Project::split_clip`).
- **Ctrl+A**: pilih semua not pada clip MIDI aktif di editor Clip (atau pilih clip pertama pada track bila belum ada clip terpilih).
- **Delete / Backspace**: hapus not terpilih di Piano Roll atau clip terpilih di Arrangement.
- **Panah (Arrow Up / Down / Left / Right)**: pindahkan not terpilih di Piano Roll (`Shift + Up/Down` geser `±1` oktav).
- **A W S E D F T G Y H U J K**: mainkan satu oktaf kromatik (+ oktav C atas) pada track MIDI terpilih.
- **- / + (`Equals`)**: turunkan / naikkan oktav keyboard QWERTY (`1..=7`).
- **Ctrl + Scroll**: zoom horizontal timeline/piano roll sekitar posisi kursor.

Modal bantuan (`Help`, `?`) sudah tersinkron dengan daftar shortcut di atas. Shortcut editing tidak berjalan ketika fokus sedang aktif pada field input teks.

## Menutup aplikasi

Tombol close menyelesaikan take dan membaca state instrumen native. Bila ada
perubahan yang belum disimpan, dialog menawarkan **Save**, **Don't Save**, dan
**Cancel**. Save menutup aplikasi hanya setelah proyek berhasil disimpan;
kegagalan save mempertahankan sesi dan menawarkan pilihan lagi. Don't Save
menutup tanpa menimpa save terakhir. Cancel mempertahankan sesi terbuka.

Pemeriksaan state yang macet dibatasi 3 detik, lalu pilihan Don't Save/Cancel
tetap tersedia. Penutupan editor plugin juga memiliki batas tunggu. Recovery
berkala tetap terpisah dari Save dan dapat dibuka melalui File > Open.

## Input mic/gitar dan monitoring

**Arrangement → TRACK INPUT** dan **Mix → Audio input** memilih sumber untuk
track Audio/Idea yang sedang dipilih. **Settings → Audio input** menyediakan
preset dan gain capture bersama:

- **Raw**: tanpa filter noise DAW; input pada gain 0 dB tidak dinormalisasi.
- **Noise Isolated**: high-pass 80 Hz dan expander ringan, maksimum reduksi 12 dB.
  Turunkan Noise floor jika suara pelan ikut berkurang.
- **Input 1 / Input 2 · mono**: source tersimpan per track dan mengikuti
  pemetaan slot driver di Settings. Channel terpilih terdengar pada kedua sisi
  headphone; WAV mono menyimpan satu channel. Stereo menyimpan kedua channel.
  Pemisahan mic/gitar DS-ORCA tetap merupakan issue terbuka AUDIO-001.
- **Input gain**: gain manual yang berlaku pada rekaman dan monitoring.
  Peringatan INPUT CLIPPING meminta gain preamp/interface diturunkan;
  clipping setelah gain DAW meminta Input gain diturunkan.

Arm track audio dan aktifkan Monitor untuk mendengar input. Gunakan input
dan output dari interface yang sama. Angka estimated monitoring adalah
estimasi timestamp/antrean software, bukan pengukuran round-trip hardware.
Buffer yang diminta dapat berbeda dari callback aktual driver Windows.
Raw tidak mengubah pemrosesan Windows/driver/interface.

Saat capture dimulai setelah count-in, clip audio dan waveform tumbuh di
arrangement dan viewport mengikuti playhead. Gerakan mouse/scroll menunda
follow selama dua detik. Waveform audio pelan diperbesar hanya untuk tampilan
hingga 64×; sample dan volume sumber tetap sama.

String roll mempunyai **Zoom**, slider timeline, tombol ‹/› dan **Playhead**
sendiri. Shift+wheel atau wheel di ruler menggeser waktu editor; klik/drag
ruler mengatur playhead lagu. Memilih satu senar menghubungkan controller
sampai **All strings** dipilih, termasuk ketika pindah tab atau track lain.
Batas nada tetap sesuai tuning/fret senar yang terhubung.

## Tempo automation

Lane **Tempo** berada tepat di bawah **Harmony** di workspace Arrange (toggle lewat tombol **Tempo** di toolbar Arrange). Double-click area lane untuk menambah titik pada `(beat, BPM)` atau klik **+ Pt** untuk menambah titik pada posisi playhead. Drag titik horizontal untuk memindah beat dan vertikal untuk mengubah BPM (`20..400` data, tampilan visual kurva `40..240` BPM); **Alt** melewati snap grid. Klik kanan titik untuk beralih antara kurva **Linear (Ramp)** dan **Step (Jump)**, menyamakan dengan Base BPM, atau menghapus titik. Klik kanan ruang kosong lane juga menyediakan **Add Tempo Point at Playhead** dan **Clear All Tempo Points**. Nilai time signature proyek (mis. `4/4`, `6/8`) dapat diedit langsung dari popup header transport dan menyinkronkan grid Arrange/Piano Roll.

Base BPM di transport berlaku sebelum titik pertama. Label BPM lane mengikuti
posisi playhead. Automation tersimpan bersama proyek dan memengaruhi playback,
rekaman, metronome, loop, VST3 sync, ekspor WAV dan tempo conductor MIDI.
Audio tetap mempertahankan kecepatan rekaman aslinya.

## Mastering dan export

Di **Mix → Master Assistant & Auto Master**, Analyze target mengukur satu
proposal dan Generate four masters membandingkan Dynamic/Balanced/Loud/Aggressive.
A/B memakai graph sementara; Apply satu Undo, Reset applied hanya mengembalikan
master processing terakhir sambil menjaga edit track/clip sesudahnya. Nilai After
berlaku untuk proposal penuh, bukan subset checkbox. Master locks melindungi
gain/EQ/comp/saturation/stereo/limiter. Lihat [mastering dan export](MASTERING_EXPORT.md).

Di **File**, pilih High quality atau Draft sebelum export WAV, track stems,
atau Noctave generated parts. Stems/parts membuat subfolder baru pada folder
yang dipilih. Stems sejajar dari beat nol dengan FX/fader/pan track tanpa
master processing; generated parts menyertakan MIDI. Cancel export tersedia
selama render/snapshot. HQ merender ulang 2× rate tanpa cache lalu downsampling.

Untuk gitar di port 2 DS-ORCA MK2, pilih **Input 2 · mono**, **Raw**, arm track
audio lalu aktifkan Monitor. Meter INPUT 1/2 menunjukkan sinyal mentah masing-
masing kanal sebelum filter/gain. Kanal yang tidak disediakan driver ditandai
Unavailable; pilih endpoint interface dengan dua kanal untuk menggunakan Input 2.
Software monitoring memakai penyangga beberapa callback dan penyesuaian clock
untuk menjaga suara kontinu; WAV tetap menyimpan seluruh sampel capture tanpa
resampling monitoring. Angka latensi adalah estimasi, bukan pengukuran loopback.
