# Panduan humming: rekaman → piano → chord → lagu

Panduan bergambar ini mengikuti alur **DAW 0.21.3**; screenshot diambil pada
0.21.2. Pada 0.21.1, drop BBC masih
membuka Arrange: pilih suara BBC di sana, kembali ke Ideas, lalu pilih track
tersebut pada **MIDI preview instrument** untuk melanjutkan Analyze/Preview.

Mulai di **Ideas** untuk merekam, menganalisis dan merapikan humming. **Arrange**
dipakai setelah hasil MIDI diterapkan agar melodi bisa digabungkan dengan track
lagu. BBC Piano yang kamu drag dari browser adalah **instrumen untuk membunyikan
MIDI**, bukan clip MIDI.

Screenshot memakai contoh humming sintetis delapan detik pada 120 BPM. Contoh
tersebut dibuat untuk panduan, bukan rekaman mikrofon. Kamu bisa mengikuti langkah
yang sama dengan take yang sudah kamu rekam.

## 1. Pilih take di Ideas

1. Klik workspace **Ideas**, kemudian **+ Add layer** jika belum ada layer.
2. Pilih layer dan set **Layer role → Humming / vocal melody**.
3. Untuk merekam: pilih input mikrofon, aktifkan **Arm**, tekan **Record**, lalu
   **End take** setelah selesai. Atau pilih **Import… → Audio file** untuk WAV.
4. Klik waveform/take. Panel **RAW IDEA** di bawah harus menampilkan take tersebut.

Karena rekamanmu sudah ada, langsung pilih take itu; tidak perlu merekam lagi.
Humming satu nada pada satu waktu paling mudah dianalisis. Gunakan BPM proyek
yang mendekati tempo yang kamu inginkan sebelum merapikan timing.

![Langkah 1: layer Idea, waveform dan panel Raw Idea](images/humming/01-record.png)

## 2. Ubah humming menjadi not

Klik **Analyze take**, lalu tunggu analisis selesai. Not, frasa dan tabel pitch
akan muncul di panel. **Exact** menunjukkan interpretasi awal dari detector.

Pada 0.21.3, pastikan role **Humming / vocal melody** untuk toleransi vibrato
dan sedikit meleset pada nada panjang. Take yang dianalisis sebelumnya perlu
**Re-analyze take** agar memakai detector baru. Matikan pitch/rhythm lock jika
ingin mengganti segmentasi lama; MIDI yang sudah di-Apply tidak berubah otomatis.
Pilih **Melody** untuk perubahan not lebih cepat/presisi.

Klik **A · Raw audio** untuk mendengar rekaman asli dan **Stop preview** untuk
berhenti. Tombol **B · Interpreted MIDI** memerlukan instrumen pada langkah 4.
Nilai confidence menunjukkan kejelasan periodik sinyal, bukan jaminan bahwa
setiap not benar.

![Langkah 2: hasil Analyze take](images/humming/02-analyzed.png)

## 3. Rapikan nada dan timing dengan Pretty

1. Ganti strength **Exact → Pretty**.
2. Mulai dengan **Auto · suggested key** dan grid **1/16**.
3. Biarkan **Simplify short slides** aktif untuk merapikan transisi pendek.
4. **Normalize MIDI velocity** boleh diaktifkan jika keseluruhan MIDI terlalu
   pelan/keras; perbandingan aksen tetap dipertahankan.

Pretty memakai BPM proyek untuk menempatkan not pada grid. Auto adalah usulan
key: jika melodinya terasa berubah, pilih **Major/Minor** dan key sendiri, atau
**Chromatic · keep pitches** untuk mempertahankan semitone hasil deteksi sambil
merapikan timing. Periksa not pada tabel; kamu bisa mengoreksi pitch, start,
length dan velocity. Kunci not/frasa yang sudah cocok sebelum mengubah pengaturan.

Pretty mengubah interpretasi **MIDI**. WAV asli dan tuning suara yang direkam
tetap tersimpan. Mengganti BPM/role atau mengedit timing clip memerlukan
**Re-analyze take** agar evidence kembali sesuai.

![Langkah 3: Pretty, scale, grid dan normalisasi velocity](images/humming/03-pretty.png)

## 4. Dengarkan hasilnya memakai BBC Piano

1. Buka **View → Library browser**, lalu cari **BBC Symphony Orchestra**.
   Jika plugin belum muncul, klik ikon **Scan installed VST3 instruments** di
   browser dan tunggu scan selesai.
2. Drag instrumen ke panel **RAW IDEA** untuk memilih instrumen preview. Workspace
   tetap di Ideas; track instrumen preview yang belum berisi MIDI disiapkan otomatis.
3. Klik **Open preview instrument**, lalu pilih patch **Discover – Piano** di
   editor BBC. Nama plugin BBC Symphony Orchestra saja belum memastikan patch
   piano sudah dipilih.
4. Periksa **MIDI preview instrument**: pilih track BBC Piano.
5. Klik **B · Interpreted MIDI**. Bandingkan dengan **A · Raw audio**, lalu
   **Stop preview**.

Jika BBC belum terpasang, klik **Noctave Synth** di browser dan pilih preset
**Warm Keys** pada tab Instrument. Kembali ke **Ideas**, pilih take, lalu pilih
track synth tersebut pada **MIDI preview instrument**. Pilihan instrumen
mengubah bunyi hasil MIDI; rekaman dan not humming tetap menjadi sumber yang sama.

![Langkah 4: BBC Piano dipilih sebagai MIDI preview instrument di Ideas](images/humming/04-piano-preview.png)

## 5. Pindahkan hasil ke track lagu

Klik **Apply as new MIDI layer** setelah hasil Pretty terdengar sesuai. DAW
berpindah ke **Arrange** dan membuka clip MIDI yang bisa diedit. Perpindahan pada
tahap ini adalah bagian dari alur Apply.

Track preview yang baru dibuat dengan drag ke Raw Idea dan masih kosong dapat
dipakai langsung untuk hasil MIDI. Jika memakai track instrumen yang sudah ada,
hasil diterapkan sebagai layer MIDI baru. Take audio asli tetap tersedia di
Ideas. Untuk menggabungkan dengan lagu, pindah/drag **clip MIDI hasil Apply** di
Arrange ke posisi atau track yang kamu inginkan. Menyeret instrumen dari browser
hanya memilih suara.

Tekan **Play** untuk playback arrangement. Jika WAV asli ikut terdengar, mute
layer **Humming asli** saat mendengarkan versi MIDI. Simpan proyek supaya not
dan setting instrumen tetap tersimpan.

Jika tidak akan merekam lagi, matikan **Arm/Monitor** pada layer mic supaya
suara mikrofon langsung tidak bercampur dengan preview atau lagu.

![Langkah 5: hasil Apply menjadi clip MIDI yang dapat diedit di Arrange](images/humming/05-applied-midi.png)

## 6. Minta usulan chord dari melodi

1. Klik **Harmony** pada toolbar.
   Buka **Setup & sources** jika pengaturannya sedang dilipat.
2. Pilih mode **Discover harmony** dan aktifkan **Automatic key**.
3. Pada sources, pilih **clip MIDI melodi** hasil Apply. Jangan sekaligus memilih
   versi audio dan MIDI dari melodi yang sama sebagai evidence ganda.
4. Atur range agar mencakup melodi; pilih genre/mood yang kamu inginkan.
5. Klik **Generate alternatives**.

Periksa tiga kandidat key/progresi. Pilih **Audition instrument** seperti BBC
Piano, klik **Preview chords**, lalu **Stop preview**. Chord adalah usulan
iringan; engine tidak menganggap kamu menyanyikan seluruh akor. Coba kandidat
lain atau koreksi root/quality jika ada bagian yang kurang cocok.

![Langkah 6: Harmony Discover dan alternatif progresi chord](images/humming/06-harmony.png)

## 7. Terapkan chord dan atur bunyinya

Klik **Apply as new MIDI alternative**. DAW membuat track MIDI chord dan mengisi
harmony lane. Melodi yang sudah kamu buat tetap tersedia.

Gunakan BBC Piano untuk chord sederhana, atau pilih instrumen lain pada track
chord, misalnya strings/pad, untuk variasi. Atur volume chord lebih kecil agar
melodi tetap jelas. Mute alternatif yang tidak dipakai; jika melodi/WAV/chord
terdengar bertumpuk, periksa track yang aktif sebelum menambah efek.

![Langkah 7: melodi dan track chord dalam arrangement](images/humming/07-applied-chords.png)

Untuk mengurangi CPU/RAM library yang sudah selesai diedit: pilih track MIDI,
buka **Instrument**, lalu klik **Freeze instrument**. Playback memakai cache
audio, sementara MIDI dan setting BBC tetap disimpan. **Unfreeze** mengembalikan
instrumen untuk editing. Disarm track saat memakai cache; Arm/Monitor meminta
instrumen live lagi. Jangan Freeze layer mic sebelum take selesai.

## Kalau suara tidak muncul atau underrun bertambah

- **B masih tidak aktif:** pilih take yang sudah dianalisis, pastikan analysis
  current, dan pilih **MIDI preview instrument**. Gunakan **Re-analyze take** jika
  BPM, role atau clip berubah.
- **BBC diam:** periksa patch Piano dan lokasi sample library di editor BBC.
  Coba Warm Keys untuk memastikan MIDI-nya tersedia.
- **Ingin kembali ke rekaman:** buka **Ideas**, pilih take asli, lalu **A · Raw audio**.
- **Underrun terus bertambah saat Stop:** hentikan preview dan input monitoring
  jika tidak diperlukan. Pada 0.21.2, mulai dengan **Playback safety buffer →
  Auto**: ASIO mendapat cadangan delapan periode untuk callback yang datang
  beruntun. Pada 44,1 kHz/128 frame, ini sekitar 23,2 ms untuk MIDI/wet monitoring;
  jalur dry mic melewati cadangan ini. Klik ikon settings (**Audio and MIDI settings**), buka
  **Audio settings**, jika masih bertambah pilih **Buffer** lebih besar, misalnya 256 atau 512,
  lalu klik **Apply audio settings**. Untuk ASIO, ukuran buffer mengikuti driver;
  atur melalui control panel driver. Periksa apakah hitungannya masih bertambah.
  Perhatikan apakah hitungannya terus bertambah setelah pengaturan diterapkan;
  restart audio dapat mereset counter. Simpan proyek sebelum restart perangkat audio.

Uji terisolasi dengan BBC Piano pada ASIO 128/44,1 kHz setelah perubahan Auto
tidak menambah underrun selama 5 detik Stop dan 5 detik Play. Hasil ini berlaku
untuk kondisi uji tersebut; proyek lain atau beban aplikasi berbeda tetap perlu
dipantau. Pilihan manual **1–4 periods** mempunyai cadangan lebih kecil.

Untuk detail lock dan batas detector, baca [Raw Ideas](RAW_IDEAS.md). Untuk
pengaturan chord lebih lanjut, baca [Harmony](HARMONY.md).

## Menyiapkan contoh panduan dari source

Generator memakai audio sintetis sehingga tidak membutuhkan rekaman pribadi.
Output directory harus baru. Jalankan setelah menyiapkan environment build
sesuai [ASIO build](ASIO_BUILD.md):

```powershell
cargo run --release --example humming_guide -- .validation/humming-guide
```

Dengan snapshot instrumen lokal yang sudah diverifikasi, tambahkan
`--piano <path-PluginRef.json>`. Snapshot/preset, sample library dan output
proyek lokal tidak disertakan dalam source panduan. Manifest menjelaskan tujuh
stage, tempo sintetis, hasil deteksi dan kandidat chord yang dihasilkan.
