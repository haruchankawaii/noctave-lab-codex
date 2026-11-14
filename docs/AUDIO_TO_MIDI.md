# Konversi instrumen audio menjadi MIDI

Noctave 0.23.0 menyediakan **File → Convert audio to MIDI…**. Analyzer Raw Ideas
tetap tersedia untuk humming sederhana. Panel baru memproses klip audio atau
file dengan model sesuai instrumen dan mempertahankan nada bersamaan.

1. Pilih klip audio hasil pemisahan, lalu buka **Convert audio to MIDI…**.
   Peran vocal/piano/flute/strings pada track otomatis memilih profil yang sesuai.
   **Choose audio…** juga menerima WAV, MP3, FLAC, OGG, dan M4A; file eksternal
   ditambahkan pada awal lagu.
2. Pilih profil. Piano membaca seluruh 88 tombol, termasuk bass dan melodi
   tinggi bersamaan. Strings mempertahankan suara yang saling bertumpuk. Flute
   menggunakan bukti serangan dan napas untuk membedakan tiupan ulang dari vibrato.
   Vocal memverifikasi fundamental satu melodi bernyanyi pada setiap kanal.
3. Tekan **Convert audio to MIDI**. Progres mengikuti pekerjaan model dan pemeriksaan
   nada. **Cancel** menghentikan worker; **Resume MIDI conversion** memakai window
   model yang sudah selesai selama input dan pengaturan tetap sama dalam sesi ini.
4. Periksa jumlah nada, rentang, serta catatan hasil. **Add MIDI track** membuat
   track MIDI baru yang dapat diedit dan didengar melalui Noctave Synth. Pilih
   instrumen lain melalui panel Instrument bila diperlukan. Audio sumber,
   track MIDI sebelumnya, serta edit lain tetap tersimpan; satu Undo membatalkan
   penambahan track baru.

Gunakan Solo pada track MIDI baru untuk mendengar hasilnya sendiri, lalu bandingkan
dengan audio sumber. Penambahan MIDI tidak memute track sumber secara otomatis.

Tidak ada quantize otomatis, pelipatan oktav, batas satu suara pada piano/string,
atau daftar nada yang ditulis untuk lagu tertentu. Timing klip, source offset,
dan perubahan tempo proyek diperhitungkan saat memetakan waktu audio ke MIDI.
Kanal kiri dan kanan dianalisis secara independen agar nada tidak hilang akibat
pembatalan fase ketika stereo dijadikan mono. Serangan yang cocok digabungkan;
pengulangan pitch yang memiliki bukti artikulasi tetap terpisah.

Mulai 0.25.0, piano tidak langsung membuang kandidat dengan skor frame rendah
jika onset cukup kuat dan pitch itu sendiri didukung selama setidaknya 50 ms.
Ini membantu tombol pelan yang berbunyi bersamaan dengan bass, sementara spike
singkat dan onset lemah tetap ditolak. Decoder flute juga memeriksa penurunan
energi pitch yang singkat dan pemulihan tajam di dekat onset kuat: tiupan berulang
yang berjarak teratur tetap dapat menjadi not terpisah, tanpa memecah vibrato
halus atau mengikuti serangan instrumen lain.

Perubahan ini diterapkan pada bukti model; tidak menambahkan daftar not khusus
lagu. Window neural terverifikasi dapat dipakai ulang setelah perubahan decoder
tanpa mengulang inference yang sama.

Decoder piano 1.0.2 memberi waktu paling lama 40 ms bagi aktivitas
frame untuk menyusul onset yang sudah ditemukan model. Pitch yang sama harus
didukung selama sekurangnya 50 ms sebelum serangan berikutnya; aktivitas pitch
lain, spike, dan aktivitas yang datang terlalu lambat tidak dihitung. Decoder
memakai salinan sementara untuk tahap ini, sehingga probabilitas, cache model,
threshold penerimaan dan waktu onset asli tetap terjaga.

Decoder flute/strings sejak 1.2.2 juga mempertahankan serangan ulang yang sudah
terkonfirmasi ketika ekor region sebelumnya bertumpang tindih. Nada sebelumnya
berakhir sebelum serangan baru, sehingga dua tiupan tidak kembali digabungkan
menjadi satu nada panjang. Pengujian mengikuti hasil sampai penggabungan kanal
stereo dan event note-off/note-on MIDI. Vibrato dan fragmen tanpa serangan baru
tetap menjadi satu nada.

Pada decoder sustained 1.2.3, perubahan warna suara saja memerlukan onset model
yang kuat untuk menjadi tiupan baru pada profil flute/wind. Penurunan energi
pitch yang jelas tetap dapat mengonfirmasi serangan dengan onset lebih pelan.
Aturan artikulasi vokal tetap dipertahankan karena perubahan suku kata memiliki
bukti yang berbeda dari tiupan. Tidak ada waktu atau nada khusus Ruu dalam
aturan ini. Sebanyak 71 tes Python lulus, mencakup warna suara tanpa putusnya
pitch, onset kuat, interupsi pitch, vibrato, stereo dan event MIDI; hasilnya bukan ukuran persentase akurasi
pada lagu yang belum memiliki anotasi nada acuan.

## Runtime dan model

Penyiapan pertama menggunakan environment proyek terisolasi yang sama dengan
pemisah audio. Model MIDI sekitar 172 MB diunduh dari penerbit dan diperiksa
dengan SHA-256; input audio tetap lokal. Model pemisahan 1,37 GB tidak diperlukan
untuk pemasangan yang hanya memakai konversi MIDI. Python 3.11 atau 3.12 diperlukan
untuk membuat runtime baru. Runtime komputer ini sudah disiapkan.

Piano memakai [model high-resolution Kong](https://github.com/qiuqiangkong/piano_transcription_inference)
untuk onset, offset, frame, velocity dan pedal. Strings/flute menggunakan
[Basic Pitch Spotify](https://github.com/spotify/basic-pitch) ONNX dengan
verifikasi energi, artikulasi, dan timestamp window berdasarkan sampel aktual.
Vocal menambahkan verifikasi pYIN untuk menghindari partial penyanyi dianggap
nada lain. Raw model windows serta bukti disimpan dalam `transcription-jobs`.
Penutupan aplikasi menghentikan job; hasil dan window tetap tersedia, sedangkan
Resume pada panel berlaku dalam sesi aplikasi yang sama.

Backend piano memakai GPU CUDA bila runtime mendukungnya. Backend Basic Pitch
ONNX saat ini memakai CPU. Pengujian lokal menggunakan CPU; GPU belum diuji
langsung dalam pengerjaan ini. Analisis model berlangsung di worker terpisah
dan tidak berjalan pada callback audio.

## Batas hasil

Model tetap dapat melewatkan nada pelan, menganggap harmonik sebagai tombol,
atau mengikuti kebocoran antarsumber. Gunakan audio instrumen terpisah dan
tinjau piano roll. Confidence menunjukkan dukungan model, bukan persentase
kebenaran musikal. Perbaikan teknis diuji menggunakan fixture dan rekaman Ruu;
jumlah nada yang bertambah sendiri tidak membuktikan akurasi meningkat.

Pengujian terbaru memakai seluruh `ruu's melody.mp3`, **89,414 detik**,
dengan pemisahan model baru. Empat estimasi vocal/piano/flute/strings dipertahankan;
bukti pan belum cukup untuk sumber kelima. Hasil terakhir memuat **590 nada**:
vokal 45, piano 385, flute 34, strings 126. Proyek, MIDI dan render stereo 48 kHz
mempertahankan pitch serta waktu sumber; file MP3 asli tidak berubah.

Pada window model baru yang sama, decoder piano berubah dari 371 menjadi 385
nada. Bagian 52–60 detik memuat 46 onset, termasuk 21 pada MIDI pitch 72 ke atas;
hanya satu onset baru di bagian tersebut berasal dari perbaikan acquisition.
Keberadaan register tinggi lainnya tidak diklaim sebagai hasil perubahan decoder.
Pemeriksaan flute menemukan split yang hanya didukung perubahan warna suara;
aturan wind baru membuang dua kandidat itu, termasuk split tambahan pada E5
sekitar 55,63 detik. Dua serangan E5 sekitar 55,30 dan 55,80 detik tetap terpisah.
Vokal dan strings tetap identik. Perbandingan memakai 364 window neural yang
terverifikasi, tanpa inference ulang atau daftar not khusus lagu.

Hasil terbaru berada di `dist/experiments/ruu-midi-0.28`. **Open Ruu.cmd** membuka
proyek dengan Noctave Synth; audio asli serta stem tersedia sebagai track mute
untuk pembanding. MIDI gabungan mempertahankan CC64 piano. Folder preview
menyediakan audio asli, stem piano, semua MIDI dan MIDI piano saja pada interval
52–60 detik, sejajar tanpa normalisasi tambahan. Suara Synth berbeda dari rekaman;
berkas verifikasi membuktikan integritas dan playback, bukan akurasi musik 100%.

Uji decoder 0.25.0 mencakup 62 tes Python, termasuk postprocessor piano asli,
not pelan bersamaan dengan bass, spike/leakage serta enam tiupan pitch sama
dengan kontrol vibrato. Pada cache full song Ruu, kandidat piano otomatis berubah
dari 1.009 menjadi 1.011, flute tetap 53 dan strings 341. Bagian piano 52–60 detik
tetap sama; perbaikan melodi tinggi pada bagian itu belum diklaim. Beberapa
kandidat atas bertepatan dengan harmonik tombol lebih rendah atau kebocoran flute,
sehingga menaikkan sensitivitas global belum memiliki dukungan yang cukup.

Salinan studi lokal 0.25.0 berada di `dist/experiments/ruu-midi-0.25`:
project Noctave Synth, MIDI gabungan dengan CC64 piano, output otomatis/provenance,
WAV full song serta perbandingan 52–60 detik. Pembuka vocal 40/piano 26 yang sudah
disetujui dipertahankan sebagai kurasi project, terpisah dari output otomatis.
Sumber dan project versi sebelumnya tetap tersimpan; assignment BBC disalin
sebagai referensi tanpa render atau investigasi BBC baru.

Pedal dan key release piano tersimpan sebagai bukti. File `transcript.mid`
menyimpan CC64, sementara clip MIDI DAW memakai perkiraan durasi sustain karena
format clip belum menyimpan pedal; resonansi pedal dan velocity tetap perkiraan.
Vocal melody memeriksa satu fundamental per kanal, sehingga bukan model
transkripsi choir yang bertumpuk. Audio hingga 30 menit dapat diproses.

Engine CLI:

```powershell
dist\separator-runtime\venv\Scripts\python.exe scripts\transcription\engine.py `
  --input "piano.wav" --output "new-midi-job" `
  --assets-dir "dist\separator-runtime\transcription-assets" --role piano --device auto
```

Output manifest memuat detik onset/durasi, MIDI pitch, velocity, channel evidence,
hash input/model, statistik, dan peringatan. `transcript.mid` dapat diimpor melalui
fitur **Import MIDI** biasa. Audio sumber tidak ditulis ulang.
