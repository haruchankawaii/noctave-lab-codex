# AUDIO-002 — BBC multi-instance belum stabil pada penggunaan nyata

**Status:** Open, investigasi ditunda atas permintaan pengguna.  
**Tanggal:** 14 Oktober 2026 (Asia/Jakarta).  
**GitHub issue:** Belum diterbitkan; konektor tidak memiliki akses repository dan browser belum login. Catatan ini disimpan serta diversi di repository proyek.

## Status
Open. Investigasi dan coding ditunda atas permintaan pengguna pada 14 Oktober 2026 (Asia/Jakarta). Perbaikan 0.23.1 belum dianggap menutup kasus ini.

## Laporan pengguna
Pada alur penggunaan nyata, BBC pertama di track MIDI normal. Setelah BBC kembali di-drag ke track MIDI kedua, output underrun naik terus dan BBC kedua tidak aktif/tidak berbunyi. Pengguna menegaskan kejadian awal berlangsung saat transport sudah Stop.

Setelah paket 0.23.1 diberikan, pengguna masih melaporkan “masih belum sempurna” dan meminta pencatatan issue. Gejala lanjutan yang tepat, binary yang sedang dipakai, serta backend/preset saat laporan terakhir belum dikonfirmasi; jangan menganggap seluruh gejala awal sudah pasti identik pada 0.23.1.

## Perbaikan dan bukti yang sudah ada
Commit `7f42fd5` menambahkan satu owner UI VST process-wide dan startup sampler live di background, dengan stale-result guard, failure reporting, dan retry.

- Repro versi 0.23.0: BBC kedua timeout 30 detik setelah editor BBC pertama dibuka.
- Dua editor tersembunyi dan dua preset BBC menghasilkan audio; instance pertama tetap berbunyi setelah kedua dihapus.
- Fixture callback fisik dua BBC: tambahan underrun 0 saat pemuatan kedua, Stop, dan Play pada ASIO4ALL 44,1 kHz/128 serta WASAPI 48 kHz/480 frame aktual.
- Dua ekspor solo BBC dari paket 0.23.1 berbunyi; full-song native export tetap identik.
- 1.011 tes native dan Clippy lulus.

Bukti fixture ini belum membuktikan sesi, preset, beban MIDI, editor terlihat, dan interaksi pengguna sudah pulih sepenuhnya.

## Pekerjaan saat investigasi dilanjutkan
1. Konfirmasi binary/version, backend/device, buffer aktual, preset BBC, dan proyek yang mengalami masalah.
2. Reproduksi urutan drag BBC pertama → buka/pilih preset → drag BBC kedua saat Stop, lalu Play, menggunakan sesi nyata.
3. Rekam delta underrun, queue headroom, waktu load/attach, DSP block time, CPU/RAM, dan status setiap instance tanpa mengganti audio atau MIDI sumber.
4. Periksa loading sample/preset, lock contention controller/editor/processor, snapshot, dan lifecycle saat switch track.
5. Tambahkan regresi dari kasus pengguna yang terkonfirmasi.

## Kriteria selesai
Dua atau lebih BBC dalam sesi pengguna aktif dan berbunyi dengan preset masing-masing; penambahan, pergantian track/editor, Stop/Play, dan penutupan instance tidak mematikan yang lain atau menyebabkan underrun terus bertambah. Keberhasilan fixture saja tidak cukup untuk menutup issue; perlu verifikasi kasus nyata.

## Referensi
- `docs/VST3_MULTI_INSTANCE.md`
- `src/audio_bbc_multi_tests.rs`
- Log lokal privat `.validation/bbc-multi/` (audio, preset, dan state pengguna tidak diunggah ke issue).

