# Noctave Lab Studio

## Memilih suara

1. Buka **Library → Presets**. Cari nama suara atau batasi daftar ke satu instrumen.
2. Hentikan transport, lalu pilih baris dengan mouse atau ↑ dan ↓. Tekan **Enter** atau **Preview** untuk mendengar contoh selama 1,5 detik. Lepaskan fokus dari kolom pencarian bila tombol panah masih menggerakkan kursor.
3. Klik dua kali untuk memuat suara. Periksa tulisan di tombol bawah sebelum memuat. Jika ada track MIDI yang dipilih, instrumen pada track itu akan diganti. Jika tidak ada, aplikasi membuat track MIDI.
4. Klik bintang untuk menyimpan favorit. Riwayat menyimpan hingga 24 pilihan yang dimuat. Preview saja tidak menambah riwayat.

Katalog lengkap berisi 1.338 program dari 9 instrumen VST3 Noctave dan 20 preset synth serta drum internal. Daftar yang tampil mengikuti instrumen yang terdeteksi. Jika ada instrumen yang hilang, periksa folder Plugins dan pindai ulang VST3. Preset pihak ketiga tetap dipilih melalui editor masing-masing.

### Noctave Orchestra

Pilih **Library → Instruments → Noctave Orchestra** untuk membuka koleksi orkestra. Tab bagian menyaring 432 preset. Klik bintang untuk menyimpan favorit. Di preset Ensemble, tombol nama bagian mengaktifkan atau membisukan pemain. Di preset tunggal, baris itu menawarkan artikulasi, vokal, atau instrumen serumpun. Buka **Details** untuk parameter lanjutan. Klik angka di bawah kontrol untuk mengetik nilai.

Saat proyek lama dibuka, Noctave Lab memindahkan referensi Strings, Winds, Voices, dan Cinematic Percussion ke Orchestra. Preset dan parameter tersimpan ikut berpindah. Simpan salinan terpisah jika proyek masih perlu dibuka di Noctave Lab lama. Lihat README dan berkas kredit dalam folder Resources plugin untuk ketentuan sampel masing-masing.

Preview VST menggunakan proses terpisah dan tidak memakai instrumen di track. Memuat bank sampel besar dapat memakan waktu. Sebagian instrumen hanya berbunyi dalam rentang nada tertentu. Jika nada contoh tidak berbunyi, coba rentang yang sesuai di editor instrumen.

## Menyimpan tata letak

Pilih **Tools → Workspaces**, lalu **Save** di salah satu dari tiga slot. Pilih nomor slot untuk memanggil tata letak atau **Update** untuk menggantinya. Slot menyimpan tampilan aktif, tab bawah, visibilitas dan ukuran panel, zoom serta tema.

Favorit, riwayat dan slot berada di `studio-v1.json`. Pada paket dengan penanda `.noctave-installed`, lokasinya di `%LOCALAPPDATA%\Noctave Lab`. Build pengembangan tanpa penanda memakai direktori kerja. Preferensi ini terpisah dari data lagu.

## Menjalankan VST secara terpisah

- **Noctave Lab.exe** membuka mode standar.
- **Open Noctave Lab Isolated.cmd** mengaktifkan `--isolated-vst`. Tiap instans VST3 yang diproses dalam sesi mendapat proses sendiri. Jika proses mati, instrumen berhenti berbunyi dan efek meneruskan sinyal tanpa pemrosesan. Periksa status dan muat ulang plug-in yang bermasalah.
- **Open Noctave Lab MCP.cmd** membuka sesi untuk Codex. Lihat [panduan MCP](MCP.md). Kedua opsi bisa digabungkan melalui `& '.\Noctave Lab.exe' --mcp --isolated-vst` di PowerShell.

Isolasi membantu membatasi dampak crash. Proses plug-in tetap memiliki hak akses pengguna. Pemindahan audio dan kontrol antarproses menambah beban. Coba mode standar jika sesi besar mengalami putus-putus. Preview di Library tetap memakai isolasi dalam kedua mode.

## Pemulihan proyek

Autosave menyimpan satu salinan sebelumnya yang lolos validasi di samping recovery terbaru. Versi identik tidak menggusur salinan lama. Jika berkas utama rusak, urutan pencarian adalah recovery terbaru, recovery sebelumnya, lalu backup proyek. Setelah pemulihan, gunakan **Save As** dan periksa media sebelum mengganti berkas lama. Backup ini hanya mencakup data proyek. Simpan juga salinan terpisah untuk audio dan sampel.

## Uji pengembangan tanpa input soundcard

Di root repositori jalankan

```powershell
cargo test --locked --lib --features ui-screenshot -- --test-threads=1
cargo test --locked --release --test studio -- --test-threads=1 --nocapture
.\scripts\check-studio-catalog.ps1 -ReleaseDirectory '.\output\Noctave-Studio'
```

Uji beban merender 375 blok stereo berukuran 128 frame pada 48 kHz per sesi. Setiap track memakai satu synth internal dan Gain. Periksa angka p95 dan maksimum terhadap durasi blok 2,67 ms. Tes memastikan ada sinyal tanpa NaN atau nilai tak hingga. Waktu render dipengaruhi beban komputer. Ini tidak mengukur latensi perangkat atau kapasitas sesi berisi banyak VST.

Sesuaikan direktori rilis di perintah terakhir. Skrip memeriksa ID kelas, pilihan parameter dan urutan nama program pada plug-in yang tersimpan di folder Plugins. Pemeriksaan ini tidak memutar seluruh preset.

Di folder rilis, jalankan perintah berikut satu per satu. Tunggu proses selesai untuk melihat status keluar.

```powershell
Start-Process '.\Noctave Lab.exe' -ArgumentList '--studio-check' -Wait -PassThru
Start-Process '.\Noctave Lab.exe' -ArgumentList '--vst-guard-check "Plugins\Noctave Prism.vst3"' -Wait -PassThru
```

Pemeriksaan pertama merender program kedua dari setiap bank VST bawaan. Pemeriksaan kedua sengaja menghentikan proses plug-in uji setelah pemrosesan audio. Hanya jalankan pemeriksaan ini dengan plug-in tepercaya.

### Catatan pengukuran lokal 1.0.5

Hasil tiga kali uji setelah kompilasi selesai, dalam milidetik per blok.

| Track | Rentang p95 | Blok terlama |
| ---: | ---: | ---: |
| 14 | 0,252–0,288 | 0,916 |
| 32 | 0,666–0,793 | 1,692 |
| 64 | 1,290–1,401 | 2,206 |

Pada pengukuran awal terpisah, sesi 64 track sempat mencapai 5,904 ms untuk satu blok. Hasil di atas tidak menjamin audio bebas putus dalam semua kondisi. Uji tambahan mencakup kegagalan proses Prism, Piano dan Denoiser, serta pemulihan autosave saat berkas utama dan recovery terbaru sama-sama rusak. Perekaman fisik melalui soundcard tidak diuji.
