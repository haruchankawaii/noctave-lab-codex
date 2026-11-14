# Raw Idea: rekaman ke interpretasi MIDI

Workspace **Ideas** mempertahankan WAV asli dan menyimpan interpretasi pada
setiap clip/take, bukan hanya pada layer yang terakhir dianalisis. Hasil deteksi,
pengaturan dan hubungan ke section ikut Save, Recovery, Save As dan Undo.

Sejak **0.21.3**, role **Humming / vocal melody** menstabilkan pitch kontinu
sebelum membulatkannya ke not. Vibrato, drift tuning perlahan dan perubahan
volume pada nada panjang tidak langsung menjadi not baru. Perubahan pitch
perlu bertahan dan membentuk plateau; napas dan serangan ulang tetap terpisah.
Pilih **Melody** jika ingin menangkap perubahan pitch lebih cepat dan presisi.
Humming ekspresif yang sangat cepat, terutama serangan awal yang belum stabil,
masih dapat disederhanakan: dengarkan hasilnya sebelum Apply.

Untuk alur pemula dengan tujuh screenshot, buka
[Panduan humming: rekaman → piano → chord → lagu](PANDUAN_HUMMING.md).

## Alur penggunaan

Pada 0.21.1, **Add audio track** dari workspace Ideas membuat layer audio Idea
yang terlihat di sana. Import WAV memakai Idea yang dipilih atau membuat layer
baru jika tidak ada target Idea. Clip langsung dipilih dan dibuka di editor;
layer baru dibawa ke viewport. Import gagal tidak membuat track kosong atau
checkpoint Undo. Add audio dari Arrange tetap membuat track Audio biasa.

Pada **0.21.2**, drop/double-click VST3 dari browser saat layer Raw Idea
dipilih menyiapkan **MIDI preview instrument** dan mempertahankan workspace
Ideas beserta take yang dipilih. Instrumen tidak mengubah WAV atau membuat
hasil transkripsi. **Open preview instrument** membuka editor VST3 untuk
memilih patch, misalnya Discover Piano pada BBC Symphony Orchestra. Tekan
**B · Interpreted MIDI** untuk mendengarkan hasil analisis melalui instrumen.

**Apply as new MIDI layer** kemudian berpindah ke Arrange. Apply pertama
memakai kembali track preview khusus Idea yang masih kosong; ownership
preview tersimpan dalam proyek. Track instrumen lain dan hasil MIDI yang sudah
ada dipertahankan. Apply berikutnya membuat alternatif baru, dengan WAV asli
tetap tersedia di Ideas. Mute sumber audio bila hanya ingin mendengar versi
MIDI pada playback arrangement.

1. Tambahkan layer Idea, pilih **Humming / vocal melody** untuk suara manusia,
   lalu rekam atau impor audio monofonik. Role ini mengabaikan fundamental di
   bawah 60 Hz untuk mengurangi rumble; pilih Melody/Bass untuk instrumen rendah.
2. Pilih take pada editor Ideas dan tekan **Analyze take**. Analisis berlangsung
   lokal di worker; **Cancel analysis** mempertahankan hasil sebelumnya.
3. Periksa pitch, timing, frekuensi terdeteksi dan confidence per not. Confidence
   merupakan periodicity sinyal, bukan probabilitas bahwa interpretasi musikal
   pasti benar. Istirahat yang panjang memisahkan frasa yang terdeteksi.
4. Pilih strength, kunci bagian yang sudah sesuai dan bandingkan Raw/MIDI.
5. **Apply as new MIDI layer** membuat alternatif MIDI yang dapat diedit, dengan
   tautan ke sumber audio. Hasil MIDI lama tidak ditimpa. Instrumen pilihan
   audition dipakai bila tersedia; tanpa instrumen, MIDI tetap dibuat dan
   pengguna dapat memuat VST3 setelahnya. Preview MIDI memerlukan instrumen.

## Strength dan role

- **Exact** mempertahankan timing dari deteksi tanpa quantization; pitch
  semitone tetap mengikuti pemetaan role, termasuk octave register Bass.
  Nama ini menyatakan kedekatan terhadap hasil detector, bukan jaminan
  transkripsi sempurna.
- **Balanced** menggeser timing sebagian menuju grid 1/16, dengan batas
  pergeseran, sambil mempertahankan motif, rest dan velocity.
- **Loose** memakai grid 1/8 sambil mempertahankan contour pitch, rest dan
  accents. Mode ini belum menghasilkan akor atau arrangement baru.
- **Pretty** (0.21) mengoreksi pitch ke tangga nada pilihan dan menyelaraskan
  awal/akhir not ke grid **1/8, 1/16 atau 1/32**. Default **Auto** menyarankan
  key major/minor dari durasi pitch; hasilnya perlu didengarkan. Pilih key
  **Major/Minor** sendiri atau **Chromatic** untuk mempertahankan semitone asli.
  Koreksi skala paling jauh satu semitone; register humming tetap dipertahankan.
  **Simplify short slides** menggabungkan transisi pendek yang terkoreksi menjadi
  pitch sama, sambil melindungi pengulangan not dan jeda napas. Grid memakai BPM
  proyek, tanpa menebak tempo rekaman. Jika grid tidak cukup untuk semua not dan
  jeda, timing sebelumnya dipertahankan dan aplikasi memberi peringatan.
  **Normalize MIDI velocity** merapikan kekuatan not dengan satu gain terbatas,
  tetap mempertahankan perbandingan aksen. Fitur ini mengubah MIDI, bukan volume
  atau tuning WAV mikrofon. Raw notes, frekuensi, dan audio asli tetap tersimpan.

Role **Bass** memetakan pitch class ke register MIDI 28–55 dengan pilihan octave
yang mempertimbangkan contour dan lompatan. Pitch/frekuensi hasil deteksi asli
tetap tersimpan untuk diperiksa. **Rhythm guitar** diperlakukan sebagai referensi
pitch/contour monofonik; tidak dianggap sebagai drum, dan belum menyalin strum
atau akor polifonik. Harmony/Texture juga merupakan referensi monofonik.
**Drums / beatbox** memerlukan Rhythm Engine dan tetap dapat diputar sebagai Raw.

Mengganti strength, scale/key atau grid Pretty memakai hasil deteksi tersimpan, sehingga tidak perlu
membaca WAV kembali. Mengubah role, timing/offset/sumber clip, BPM, meter atau
tempo points memerlukan
analisis ulang sebelum interpretasi tersebut diterapkan atau dipreview sebagai
MIDI. Snapshot lama tetap tersimpan dan dapat dilihat; hasil stale tidak
menghalangi penyimpanan proyek.

Detector Idea versi 4 memerlukan **Re-analyze take** pada evidence versi lama
sebelum preview/apply. Koreksi dan locks lama tetap tersimpan. Project dengan
strength Pretty memerlukan aplikasi 0.21 atau lebih baru.
Hasil MIDI yang sudah diterapkan tetap tersedia dan tidak diganti otomatis.
Jika pitch/rhythm lock masih aktif saat jumlah not hasil deteksi berubah,
interpretasi lama dipertahankan; buka lock untuk menerima segmentasi baru.

## Locks dan section

Tabel not menyediakan koreksi pitch, start, length dan velocity. Nilai angka
yang diketik di-commit setelah Enter/keluar fokus sebagai satu Undo; audition
tetap memakai not hasil koreksi. Koreksi hanya mengubah interpreted notes,
sedangkan raw detected notes, Hz/periodicity dan WAV tetap utuh.

**Lock note** mempertahankan seluruh not terpilih. **Lock phrase** membekukan
not dan rest pada rentang source-relative frasa. Kunci bagian yang sudah
dikoreksi agar strength/re-analysis tidak menggantinya. Unlock tetap tersedia
untuk evidence stale; editing memerlukan evidence current, take unlocked dan
recording/analisis berhenti. Jika not detector berubah jumlah atau timing baru
bertabrakan dengan bagian locked, interpretasi lama dipertahankan disertai
peringatan; aplikasi tidak mengikat lock ke not baru secara sembarang.

**Lock take** melindungi seluruh interpretasi. **Lock pitch** atau **Lock
rhythm** mempertahankan bidang tersebut ketika strength berubah atau analisis
diulang. Bila jumlah not baru berbeda dan lock tidak dapat dipetakan dengan
aman, hasil sebelumnya dipertahankan dengan pesan untuk diperiksa.

Hubungan ke **Song section** merupakan konteks ide. Menghubungkan atau mengubah
panjang section tidak memindahkan, memotong, atau mengubah WAV. Menghapus section
melepas hubungannya; menghapus sumber membersihkan record Raw Idea terkait.

## A/B Raw dan interpreted MIDI

Pilih instrumen audition lalu gunakan **A · Raw audio** atau **B · Interpreted
MIDI** untuk mendengar
seluruh take pada rentang yang sama. Preview mengisolasi salah satu versi dan
berhenti pada akhir sumber melalui worker audio, termasuk ketika tempo berubah.
Preview tidak menambahkan clip MIDI, mengubah Undo, atau menyimpan mute/solo dan
checkpoint baru. **Stop preview** atau tindakan lain mengembalikan proyek utama.
Preview menyelesaikan latensi plugin; tail efek yang panjang dibatasi oleh
preview. Gunakan playback arrangement atau export untuk mendengar tail penuh.

## Tahap berikutnya

Harmony Fusion multi-layer, kandidat key/akor dan Follow Existing Harmony kini
tersedia melalui tab **Harmony**, memakai interpreted notes dan lock yang
tersimpan. **Analyze all pitched layers** menganalisis sumber pilihan/range di
worker, lalu review kandidat dan Apply ke timeline/MIDI. [Panduan Harmony](HARMONY.md)
menjelaskan seed, koreksi, audition serta batas ranking heuristik.

Bass generation harmony-aware tersedia; **Bass setup → Humming reference** memakai
interpreted contour/ritme take ini dengan Reference Strength dan lock. Drums/beatbox
memakai **Rhythm Capture** dengan kalibrasi pengguna dan raw hit evidence terpisah
dari pitch. [Panduan Humming/Rhythm](RHYTHM.md) menjelaskan koreksi, rapid counts,
MIDI dan batas classifier. Audio gitar polifonik/strum masih lanjutan; rekaman
mono tidak dianggap sudah mendeteksi akor polifonik.

Bug pemisahan input fisik **AUDIO-001** tetap terbuka dan investigasinya ditunda.
