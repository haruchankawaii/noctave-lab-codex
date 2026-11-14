# Build ASIO pada Windows

Build Windows mengaktifkan backend ASIO CPAL, termasuk **ASIO4ALL v2** yang sudah
terpasang. Input dan output memakai satu driver terpilih. Capture didaftarkan
sebelum playback agar input callback tersedia dalam siklus output yang sama.
Nama channel, buffer aktual dan laporan latensi dibaca dari driver; label channel
tidak selalu mengidentifikasi port fisik tanpa memeriksa panel driver.

Jalankan `scripts/build.ps1`, atau dot-source `scripts/asio-build-env.ps1` sebelum
perintah Cargo. Build membutuhkan Visual C++ build tools, libclang
(`LIBCLANG_PATH`), dan direktori ASIO SDK (`CPAL_ASIO_DIR`). Helper menggunakan SDK
yang tersedia atau mengunduh ASIO SDK 2.3.4 dari Steinberg ke penyimpanan build
lokal yang diabaikan Git. Helper tidak memasang driver ASIO atau mengubah
konfigurasi audio Windows. SDK dan hasil build tidak disertakan dalam Git.

## Perubahan 0.3.6

Full reset ASIO saat pergantian sample rate diikuti unload/init driver ulang
secara otomatis. Pembukaan dan pemulihan runtime mempunyai batas percobaan;
reset berulang tetap menampilkan alasan serta kontrol Apply/panel, tanpa loop
yang mengunci UI. Capture difinalisasi dan playback berhenti sebelum restart.

- Konfigurasi memilih sample rate bersama dari kemampuan input dan output
  sebelum membangun stream. Rate ASIO 44,1 kHz yang tidak didukung pasangan
  WASAPI dapat diganti ke rate bersama, misalnya 48 kHz.
- UI mempertahankan nama perangkat tanpa engine aktif, menampilkan error Apply
  di atas area scroll, dan membedakan channel yang belum dimuat dari channel
  yang unavailable. Menu rate memakai kemampuan pasangan perangkat aktif.
- Notifikasi latensi saja dan sample rate ASIO yang sama tidak lagi meminta
  shutdown. Reset serta perubahan rate/buffer nyata tetap menandai restart.
- Pada mesin pengguna, profil ASIO4ALL khusus `dist/DAW.exe` diatur ke HD USB
  device `756ACCB6`, interface aktif `CA8E5E1E` dan pins `00000000`/`00000001`,
  pada 48 kHz / 128 frame. Pada flags, hanya bit ENABLE yang diubah;
  flag lain dipertahankan.
  Defaults dan aplikasi lain tidak diubah. Backup lokal ada di
  `.validation/audio-v036/asio4all-daw-before.reg`. Indeks pin KS tersebut tidak
  membuktikan pemetaan dua port mic/gitar fisik. Struktur profil dan ENABLE
  mengikuti [dokumentasi ASIO4ALL](https://asio4all.org/about/developer-resources/user-registry-settings/).

Sebanyak 258 tes rutin 0.3.6 lulus. Hasil native terkini tersedia pada
[status implementasi](IMPLEMENTATION_STATUS.md); hasil hardware 0.3.5 di bawah
tetap merupakan riwayat versi tersebut.

## Riwayat perubahan 0.3.5

- Pemilihan ASIO memuat hanya driver yang diminta melalui
  `AsioHost::device_from_name`, bukan menginisialisasi semua driver saat mencari
  nama. Kegagalan driver terpilih dikembalikan kepada aplikasi.
- `ASIODriverInfo` diinisialisasi ke nol sebelum `ASIOInit`, termasuk pointer
  `sysRef`, agar data stack tidak diteruskan sebagai handle jendela ke driver.
- Monitoring input berjalan di callback output pada ASIO dan WASAPI, terpisah
  dari render worker. WASAPI memakai buffer terbatas untuk menyelaraskan clock
  capture/playback; periode engine aktual tetap menjadi acuan saat ukuran paket
  callback bervariasi. Rekaman tetap memakai antrean capture terpisah.
- Timestamp playback WASAPI memakai frame yang sudah mengantre, bukan ruang
  buffer kosong. Laporan latensi tetap merupakan estimasi, bukan hasil uji
  loopback fisik.
- Permintaan reset, perubahan clock/rate/buffer/latency diterbitkan sebagai
  sinyal atomic. UI memfinalisasi capture dengan barrier asinkron berbatas waktu,
  menghentikan engine, lalu menampilkan instruksi Apply ulang. Snapshot parameter
  VST tetap selesai saat output berhenti, melalui process nol sampel. Versi 0.3.6
  membedakan notifikasi latensi/rate yang tetap dari perubahan nyata.

ASIO4ALL menyimpan pengaturan hardware per aplikasi menurut
[dokumentasi profil resmi](https://asio4all.org/about/developer-resources/user-registry-settings/). Panel dari aplikasi lain
atau panel offline belum tentu mengubah profil `dist/DAW.exe`; buka panel dari
DAW, pilih input/output DS-ORCA, lalu Apply ulang. Lihat
[panduan mikrofon dan gitar](AUDIO_INPUT.md). Tes software dan probe nama channel
tidak membuktikan pemisahan mic/gitar fisik DS-ORCA.

Validasi 0.3.5 menjalankan 255 tes rutin seluruh target/fitur, tujuh tes native
audio/VST dan 17 tes vendor audio; Clippy bersih.
Sembilan peluncuran dalam tiga siklus WASAPI–ASIO–WASAPI selesai tanpa crash.
Profil aplikasi uji sementara memilih HD USB input/output channel 1/2 pada
48 kHz / 128 frame; latensi driver 300 + 396 frame memberi estimasi 14,5 ms.
Profil pengguna dan Defaults tidak dijadikan profil uji. Uji ini memastikan
pemuatan/callback perangkat terpilih, bukan pemisahan sumber mic/gitar fisik.
Enam Apply pada UI native selesai tanpa crash. Probe Input2 pada 64 frame
selama 10 detik juga tidak mengalami input drop/monitor interruption;
latensi driver diperkirakan 11,83 ms, belum diukur dengan loopback fisik.

## Lisensi SDK

Patch binding `asio-sys` disimpan di `vendor/asio-sys`; crate tersebut dan CPAL
vendored berlisensi Apache-2.0. Lisensi kedua crate disertakan
di `dist/licenses`; lisensi ASIO SDK eksternal tetap berlaku terpisah.

ASIO SDK eksternal dari Steinberg menyediakan pilihan GPL versi 3 atau lisensi
proprietary Steinberg ASIO. `LICENSE.txt` SDK menyebut publikasi proprietary
memerlukan perjanjian Steinberg yang ditandatangani. Build lokal tidak mengubah
lisensi repository ini. Sebelum mendistribusikan binary yang ditautkan dengan
ASIO, pilih dan penuhi lisensi SDK yang berlaku. Source SDK tidak didistribusikan
ulang di repository ini. Lihat
[informasi developer Steinberg](https://www.steinberg.net/developers/).
