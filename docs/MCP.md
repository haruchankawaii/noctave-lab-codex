# Noctave Lab · MCP untuk Codex

## Membuka sesi

Jalankan **Open Noctave Lab MCP.cmd** pada rilis Windows atau jalankan `noctave-lab.exe --mcp` dari folder kerja aplikasi. Sesi yang dibuka biasa tetap terpisah, kecuali variabel lingkungan `NOCTAVE_MCP=1` atau penanda `%LOCALAPPDATA%\Noctave Lab\mcp\enabled` diaktifkan. Tutup DAW untuk mengakhiri akses ke sesi tersebut.

Untuk mendaftarkan ulang setelah memindah folder, jalankan dari folder yang berisi `noctave-mcp.exe` di PowerShell.

```powershell
codex mcp add noctave -- (Resolve-Path -LiteralPath '.\noctave-mcp.exe').Path
codex mcp get noctave
```

Buka percakapan baru di Codex. Jika daftar alat belum diperbarui, jalankan ulang Codex. Untuk melepas pendaftaran gunakan `codex mcp remove noctave`. Nama server ini dipakai oleh Codex di profil pengguna saat ini.

Server STDIO dan penghubung DAW ditulis dalam Rust. Jalur ke sesi aktif menggunakan TCP loopback IPv4 dengan port acak dan token per proses dalam profil Windows. Aplikasi lain yang bisa membaca token di profil itu juga dapat mengendalikan sesi. Gunakan hanya pada akun tepercaya. Hindari membuka proyek dan plugin dari sumber yang tidak dikenal. Perintah `confirm` atau `overwrite` merupakan argumen alat dan tidak meminta konfirmasi terpisah di layar DAW.

## Contoh permintaan ke Codex

- “Baca proyek Noctave yang terbuka. Tampilkan track beserta efek dan levelnya tanpa mengubah proyek.”
- “Buat track MIDI, pasang Noctave Piano dan isi empat bar di 120 BPM. Tambahkan reverb tipis. Simpan ke proyek baru.”
- “Cari parameter Sustain Hold di piano, ubah ke 1 detik jika rentang dan konversinya bisa dipastikan, lalu baca ulang nilainya.”
- “Turunkan gitar 3 dB dari nilai sekarang, geser pan ke kiri 25%, dan cek mixer.”
- “Ekspor WAV ke lokasi baru, tunggu sampai selesai, lalu periksa berkasnya.”

## Kontrak alat

Semua nama diawali `noctave_`. Mulai dengan `sessions` dan `status`. Bila lebih dari satu sesi aktif, pilih UUID lewat `session`. Sertakan `project_id` dan `revision` dari hasil terbaru untuk menolak edit yang sudah kedaluwarsa. Baca ulang setelah perubahan interaktif. Konfirmasikan proyek dengan nama dan lokasi sebelum menulis. Simpan salinan untuk eksperimen besar.

| Alat | Pemakaian |
| --- | --- |
| sessions, status | Lihat sesi, status engine, playhead, rekaman, meter, antrian tugas dan pesan aplikasi. |
| read | Tanpa path untuk ringkasan track. Gunakan JSON Pointer seperti `/tracks/0/clips`, `/tracks/0/effects` atau `/routing`. Array memakai offset dan limit. Data biner plugin dan cache peak tidak dikirim. |
| catalog | `topic=actions` untuk signature perintah UI, `topic=edits` untuk operasi proyek. Gunakan `search` untuk menyaring aksi. Daftar mencakup aksi internal dan aksi yang dialihkan ke alat khusus. |
| edit, history | Batch 1–256 operasi dengan satu checkpoint. Gunakan `dry_run=true` untuk validasi. `direction=undo` atau `redo` untuk riwayat proyek. |
| action | Unit seperti `Play` tanpa data. `SetPlaybackStart` dengan data angka dalam beat. `GenerateHarmony`, `AnalyzeMix` dan `GenerateAutoMix` diproses asinkron. Gunakan `@jobs`, `@assistants` dan `@candidates`. |
| view | Atur pilihan track dan clip, tab, sidebar, snap, zoom dan panel. Baca `@ui`. |
| plugins, load | Temukan class ID dari hasil scan, lalu muat pada track MIDI atau rack tujuan. Lihat `@effects` untuk 17 efek native. |
| parameters, editor | Parameter VST3 yang diekspos host, berdasarkan ID. Gunakan `track` untuk instrumen, `target` dan `effect` untuk insert. Nilai 0–1 ternormalisasi, bukan nilai dB atau ms. Baca ulang `value` dan `display` setelah perubahan. Editor privat bisa dibuka atau ditutup, kontrol privat yang tidak diekspos VST3 memerlukan interaksi manual. |
| midi | Kirim array `events` berisi objek `bytes` untuk pesan kanal MIDI. Rute mengikuti track MIDI armed atau instrumen terpilih. Kirim note-off dan reset controller. Untuk timing presisi tulis note dan lane di clip. |
| file | Path absolut untuk proyek, impor WAV/MP3/MIDI dan ekspor MIDI/WAV/FLAC/stems/parts. Periksa status, keberadaan berkas dan hasil decode. |

Contoh argumen `noctave_edit` di proyek kosong. ID `$0` mengambil hasil operasi pertama dalam batch yang sama.

```json
{"ops":[
  {"op":"track","kind":"Midi","name":"Keys"},
  {"op":"native","track":"$0","kind":"Synth"},
  {"op":"midi","track":"$0","start":0,"length":4,"notes":[{"pitch":60,"start_beat":0,"length_beats":2,"velocity":0.7}]},
  {"op":"effect","target":{"Track":"$0"},"kind":"Gain","settings":{"gain_db":-3}},
  {"op":"track_set","track":"$0","fields":{"pan":-0.25,"gain":0.5}}
]}
```

Nilai `gain` adalah pengali linear. Sebagai contoh 0,5 setara sekitar −6,02 dB. Perintah `Play` memakai titik mulai tersimpan. Untuk memainkan dari beat tertentu tetapkan `SetPlaybackStart` terlebih dahulu.

## Batas operasi

- `dispatched` berarti perintah masuk ke jalur aplikasi. `pending` menandakan perubahan masih perlu dibaca ulang. Periksa `status`, `@jobs` dan hasil aktual sebelum melaporkan keberhasilan. Bila terjadi timeout, baca ulang karena perintah mungkin sudah dijalankan.
- Beberapa aksi membuka dialog native. Rekaman dan konfigurasi perangkat bergantung pada driver lokal. Fitur pemisahan stem dan transkripsi tetap memiliki kebutuhan worker lama.
- Batasi permintaan menjadi bagian kecil. Batas pesan penghubung lokal 4 MiB. Batch edit tidak membatalkan efek eksternal seperti penulisan file.
- Endpoint resource tersedia di `noctave://guide/edits`, `noctave://live/status` dan `noctave://live/tracks`. Gunakan tools dengan ID sesi jika membuka beberapa instans.
