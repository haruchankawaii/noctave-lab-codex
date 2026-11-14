# MIDI-001 — Validasi dan peningkatan ketelitian audio ke MIDI

**Status:** Open, pekerjaan lanjutan ditunda atas permintaan pengguna.

**Tanggal:** 17 Oktober 2026 (Asia/Jakarta).

**GitHub issue:** Belum diterbitkan; konektor GitHub tidak memiliki akses ke repository. Catatan ini disimpan dan diversi di repository proyek.

## Permintaan terbaru

Pengguna meminta melewati dulu pekerjaan MIDI dan mencatatnya sebagai issue.
Jangan melanjutkan eksperimen, inference, atau perubahan decoder untuk issue
ini sebelum pengguna meminta dilanjutkan. Perbaikan yang sudah dibuat tetap ada.

## Masalah yang perlu ditinjau

Laporan sebelumnya mencakup piano yang kehilangan melodi tinggi ketika bass
bermain arpeggio, strings yang terasa dimainkan satu per satu, dan dua tiupan
flute pada pitch sama yang berubah menjadi satu nada panjang. Bagian yang
ditunjuk adalah piano mulai sekitar detik 52 dan flute sekitar detik 55–60.

Hasil otomatis terakhir sudah memperbaiki beberapa jalur decoder, tetapi belum
memiliki anotasi MIDI acuan atau konfirmasi pengguna bahwa seluruh hasil telah
sesuai. Permintaan menunda ini bukan laporan terukur bahwa semua gejala lama
masih identik pada paket terakhir; sisa kesalahan perlu diidentifikasi saat
issue dilanjutkan.

## Kondisi terakhir yang dipertahankan

- Native DAW 0.28.0: routing mixer pada commit `4fadf30`.
- Decoder piano 1.0.2: acquisition frame maksimal 40 ms, dengan dukungan
  same-pitch minimal 50 ms; threshold pitch dan probabilitas asli tetap.
- Sustained 1.2.3 pada commit `1837099`: reattack tidak digabungkan kembali oleh
  release overlap; perubahan brightness pada wind memerlukan onset kuat.
  Kebijakan fonem vokal dipertahankan.
- Sumber terbaru `ruu's melody.mp3`, 89,413878 detik, SHA-256
  `67338bbda8fa04c8ce7772f78ca97aacc252c0cb3e19758f3413f2ef4209e0bf`.
  Ini berbeda dari studi Ruu lama sepanjang sekitar 216 detik.
- Hasil 590 nada: vokal 45, piano 385, flute 34, strings 126. Piano memiliki
  46 onset pada 52–60 detik, termasuk 21 pada MIDI pitch 72 ke atas.
- Pada window yang sama, piano berubah 371→385. Filter wind menghapus dua
  kandidat brightness-only, termasuk split tambahan E5 sekitar 55,63 detik;
  dua serangan E5 sekitar 55,30 dan 55,80 detik tetap terpisah.
- 71 tes Python lulus. Hasil sumber, cache dan job lama dipertahankan;
  364 window neural revisi digunakan ulang setelah pemeriksaan hash.
- MIDI dan proyek native mempunyai jumlah nada/pitch/timing yang konsisten.
  Render Noctave Synth stereo 48 kHz finite, berbunyi dan tanpa clipping.
  Bukti integritas ini bukan pengukuran akurasi musikal atau validasi BBC.

## Pekerjaan ketika dilanjutkan

1. Minta pengguna menunjukkan kesalahan yang masih terdengar pada hasil terbaru,
   beserta track, waktu dan instrumen playback; jangan menganggap preview Synth
   memiliki timbre yang sama dengan rekaman.
2. Buat anotasi acuan pada frasa terpilih: nada hilang/tambahan, octave, onset,
   key release, sustain dan artikulasi. Bandingkan stem, hasil model, MIDI dan
   playback agar kesalahan transkripsi tidak tercampur masalah instrumen.
3. Verifikasi bass dan treble piano bersamaan, voice strings yang bertumpuk,
   serta tiupan flute berulang dengan kontrol vibrato dan perubahan timbre.
4. Ukur dampak perubahan pada kumpulan rekaman lain dan pembuka vokal; hindari
   threshold global yang hanya menaikkan jumlah not atau aturan khusus Ruu.
5. Tinjau representasi pedal: MIDI ekspor memiliki CC64, sedangkan clip native
   masih memakai estimasi durasi audible sustain.

## Kriteria selesai

Kasus tersisa yang dikonfirmasi pengguna memiliki reproduksi dan acuan musikal;
perbaikannya lolos regresi lintas materi tanpa menghapus edit/sumber asli.
Jumlah not yang bertambah, tes teknis, atau render yang berbunyi saja tidak
cukup untuk menutup issue. Penutupan memerlukan pemeriksaan hasil kasus nyata.

## Referensi

- [Konversi MIDI](../AUDIO_TO_MIDI.md).
- Hasil lokal: `dist/experiments/ruu-midi-0.28` beserta preview 52–60 detik,
  `verification.json`, `final-checks.json`, dan provenance per sumber.
- Bukti privat: `.validation/midi-precision/full-song-revised/` dan
  `.validation/midi-diagnosis/`. Audio, checkpoint dan state pengguna tidak
  diunggah ke issue atau Git.
