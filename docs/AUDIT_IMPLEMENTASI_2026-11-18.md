# Audit fungsional Noctave Lab

18 November 2026 · Windows · versi 0.30.0 · commit `7461167`

Ada **23 temuan** pada implementasi yang tersedia. Delapan berprioritas tinggi karena menyangkut integritas audio, pemulihan pekerjaan, penghentian proses, atau alur yang gagal selesai. Pada temuan VST3, proses yang berhenti sudah teramati. Komponen penyebabnya masih terbuka.

Audit mengikuti alur dari kontrol antarmuka ke model proyek, renderer, penyimpanan, dan ekspor. Bukti mencakup sesi sintetis, interaksi egui tanpa perangkat audio, dekoder eksternal, pengujian bawaan, dan pemeriksaan kode. Seluruh nomor baris mengacu ke commit di atas.

## Prioritas tinggi

### 1. FLAC stereo dapat mengubah kedua kanal saat diputar kembali

Encoder menghitung sinyal tengah dan selisih kanal, lalu menuliskan kode kanal **8** ketika bentuk itu lebih hemat. Kode 8 menyatakan *left-side*. Kode untuk *mid-side* adalah **10**. Dekoder uji internal mengulangi interpretasi encoder sehingga tes bawaan lulus. [Encoder](../src/flac.rs#L173) · [Dekoder uji](../src/flac.rs#L913) · [RFC 9639 §9.1.3](https://www.rfc-editor.org/rfc/rfc9639.html#section-9.1.3)

**Bukti.** Saya menyandikan 4.096 frame PCM 24-bit pada 16 kHz. Untuk indeks `i` mulai dari nol, kanal kiri bernilai `10000 + 7*i` dan kanal kanan selalu 200 lebih rendah. libsndfile membaca frame pertama sebagai 9.900 dan 9.700. Nilai sumbernya 10.000 dan 9.800. Seluruh 4.096 frame berbeda. FFmpeg dan libsndfile menghasilkan MD5 PCM yang sama satu sama lain, tetapi berbeda dari MD5 masukan yang tersimpan dalam FLAC. Ekspor master sintetis juga memperlihatkan ketidakcocokan checksum.

**Perbaikan.** Gunakan penanda kanal yang sesuai. Verifikasi keluaran master dan stem terhadap PCM masukan dengan dekoder independen, termasuk stereo berkorelasi dengan besar kanal yang berbeda.

### 2. Proses uji integrasi VST3 berhenti saat menggunakan Bertom Denoiser

**Bukti.** Empat tes integrasi FX dijalankan berurutan dalam satu proses dengan Bertom Denoiser yang terpasang, tanpa membuka editor atau perangkat audio. Satu tes selesai, lalu Windows menghentikan proses dengan `0xC0000374 / STATUS_HEAP_CORRUPTION`. Proses tidak sempat melaporkan hasil tiga tes berikutnya. Hasil ini belum menetapkan apakah penyebabnya ada di host, plugin, atau interaksi keduanya. [Uji rack campuran](../src/audio_effects.rs#L1209) · [Uji kontrol FX](../src/audio_effect_control.rs#L392) · [Uji plugin offline](../src/plugins/effect.rs#L506)

**Perbaikan.** Catat tahap pemuatan, penggunaan, dan pelepasan instance di batas host/plugin agar komponen yang gagal dapat diidentifikasi. Kriteria perbaikannya adalah seluruh rangkaian selesai dalam satu proses dan perubahan parameter tetap terbaca.

### 3. New dan Open dapat mengganti sesi setelah penulisan recovery gagal

Pada dialog perubahan yang belum disimpan, pilihan **Keep recovery and continue** membuang hasil `save_recovery` dan selalu mengizinkan penggantian sesi. Untuk proyek bernama khusus, jalur ini juga selalu menulis `session.noctave.json.recovery` di direktorinya. Autosave dan pemulihan standar menggunakan nama dokumen aktif. Jika tujuan gagal ditulis, perubahan terakhir bisa hilang. Jika penulisan berhasil, salinannya bisa berada di nama yang tidak dicari saat memulihkan dokumen tersebut. Temuan ini berasal dari jalur kode. [Penggantian sesi](../src/main.rs#L1156) · [Pemilihan jalur autosave](../src/main.rs#L4798) · [Pencarian recovery](../src/model.rs#L2016)

**Perbaikan.** Gunakan jalur recovery dokumen aktif dan lanjutkan penggantian hanya setelah penulisan berhasil. Uji proyek bernama khusus serta tujuan yang gagal ditulis.

### 4. Penyuntingan lane Tempo dapat memotong rekaman yang sudah ada

Lane Arrange mengubah `tempo_map` langsung ketika titik ditambah, dipindah, dihapus, atau dibersihkan. Model sudah memiliki operasi yang menghitung ulang panjang klip WAV agar durasinya dalam detik tetap benar. **Bukti.** Pada proyek dengan BPM dasar 120 dan titik 60 BPM di awal, saya mengklik **Clear All Tempo Points**. Rentang rekaman turun dari **1,00 menjadi 0,50 detik**. Melakukan perubahan peta yang sama lewat model mempertahankan 1,00 detik. [Aksi Clear All](../src/views/arrange.rs#L1235) · [Drag titik](../src/views/arrange.rs#L2198) · [Perubahan tempo pada model](../src/model.rs#L1171)

**Perbaikan.** Lewatkan seluruh edit lane melalui `Project::set_tempo_map`. Uji tambah, drag, hapus, dan Undo pada WAV utuh maupun hasil trim.

### 5. Mengganti birama menulis ulang durasi audio dan isi MIDI

Pemilih birama mengalikan posisi dan panjang semua klip serta nada MIDI dengan rasio panjang bar. Operasi ini juga menyentuh klip terkunci dan membulatkan posisi klip ke seperempat beat. **Bukti.** Mengklik preset **3/4** dari **4/4** mengubah durasi WAV terkunci dari **2,00 menjadi 1,50 detik**, pada BPM yang sama. Titik otomasi track tetap pada posisi lama saat materi musiknya bergeser. [Pemilih birama](../src/views/top_bar.rs#L1062) · [Penulisan ulang aransemen](../src/views/top_bar.rs#L1150)

**Perbaikan.** Jadikan perubahan birama sebagai perubahan meter dan grid. Jika peregangan aransemen memang diinginkan, sediakan operasi eksplisit dengan penanganan audio, otomasi, dan kunci yang konsisten.

### 6. Freeze track mengubah volume atau gagal pada otomasi FX Mix

Renderer cache menetralkan fader dan menghapus insert, tetapi mempertahankan lane otomasi track dan master. Volume dapat masuk ke WAV cache lalu diterapkan lagi saat playback. Lane FX Mix juga dapat merujuk insert yang sudah dihapus dari salinan render. **Bukti.** Pada dua pengujian terpisah dengan volume konstan 0,5 pada track atau master, RMS setelah Freeze menjadi **50% dari RMS sebelum Freeze**, sekitar −6,02 dB tambahan. Proyek valid dengan otomasi FX Mix gagal dibekukan dengan pesan `Automation FX Mix target effect no longer exists`. [Persiapan sumber Freeze](../src/audio.rs#L6936) · [Evaluasi gain track](../src/audio.rs#L4183) · [Validasi target FX](../src/automation.rs#L243)

**Perbaikan.** Lepaskan otomasi milik tahap mixer yang dikeluarkan dari render cache. Bandingkan audio sebelum dan sesudah Freeze, lalu ubah fader, pan, dan FX Mix saat cache aktif.

### 7. Freeze Section gagal karena ID klip sintetis sama dengan ID section

Pemotongan proyek menyalin section asli sekaligus membuat klip MIDI dengan ID section itu. Validator memerlukan ID unik di seluruh proyek. **Bukti.** Satu track synth dan satu section yang berisi nada menghasilkan `Duplicate song section identifier` saat render cache. Ada masalah kedua di jalur yang sama. Untuk nada tiga beat yang mulai dalam section sepanjang satu beat, klip sintetis hanya mengembalikan satu beat efektif. [Pembuatan klip sintetis](../src/model.rs#L972) · [Validasi ID](../src/model.rs#L1671) · [Pemanggilan renderer cache](../src/cache_app.rs#L456)

**Perbaikan.** Beri klip sintetis identitas stabil yang berbeda dari section dan dari klip sintetis track lain. Pertahankan bagian nada yang melewati batas section. Uji Freeze manual dan Auto-Freeze dengan membandingkan render terhadap MIDI asli.

### 8. Skrip rilis membutuhkan tiga berkas yang tidak tersedia

`scripts/build.ps1` meminta `README.md` di root, notebook Colab pemisahan audio, dan `notebooks/README.md`. Ketiganya tidak ada di checkout. Skrip memakai `$ErrorActionPreference = 'Stop'`, sehingga penyalinan akan menghentikan packaging setelah executable terbangun. Dua kelas uji notebook juga benar-benar gagal pada `setUpClass` karena notebook tersebut hilang. Packaging penuh tidak dijalankan pada audit ini. [Penyalinan README](../scripts/build.ps1#L13) · [Penyalinan notebook](../scripts/build.ps1#L45) · [Uji notebook](../scripts/separation/test_notebook.py#L20)

**Perbaikan.** Selaraskan daftar berkas distribusi dengan lokasi README dan notebook yang benar. Periksa masukan packaging di awal dan verifikasi isi distribusi dari checkout bersih.

## Prioritas menengah

| No. | Perilaku dan bukti | Perbaikan dan pemeriksaan |
| --- | --- | --- |
| 9 | **Clipboard native tidak menjalankan Copy, Cut, dan Paste.** Adapter Windows egui-winit 0.33.3 mengirim `Event::Copy`, `Cut`, atau `Paste` dan mengakhiri pemrosesan tombol itu. Handler hanya membaca `key_pressed(C/X/V)`. Dalam uji UI, event Copy native membiarkan clipboard kosong dan Paste membiarkan jumlah klip tetap satu. Tes bawaan mengirim event tombol sintetis. Jalur paste sintetis juga menerima MIDI ke track Idea, yang kemudian ditolak validator saat disimpan. [Handler](../src/views/mod.rs#L329) · [Pemilihan track tujuan](../src/views/mod.rs#L747) · [Tes bawaan](../src/views/mod.rs#L1620) | Tangani event clipboard native dan sediakan cara paste internal saat clipboard sistem kosong. Validasi tujuan sebelum mengubah proyek. Uji dengan event adapter sebenarnya, termasuk pilihan track Idea. |
| 10 | **Piano Roll dan gambar klip memakai koordinat sumber setelah Split/Trim.** Pada belahan kanan dengan offset dua beat, klik Pencil menambahkan nada 72 pada beat sumber 0,5. Nada terlihat di data editor, tetapi tidak masuk ke daftar nada playback. Paste di awal belahan kanan juga menghasilkan nada yang tidak terdengar. Pada kartu WAV, kedua belahan digambar dari seluruh array puncak sumber. [Editor nada](../src/views/bottom_dock.rs#L979) · [Rentang playback](../src/model.rs#L2327) · [Gambar waveform](../src/widgets.rs#L738) | Petakan koordinat editor ke offset sumber saat menulis dan kembali ke rentang klip saat menggambar. Gunakan rentang yang sama pada Piano Roll, String Roll, clipboard, dan waveform. Uji WAV dengan paruh pertama senyap dan paruh kedua berbunyi. |
| 11 | **Editor Audio Clip melewati Lock Clip.** Kolom Start, Length, dan Offset tetap dapat menulis ketika klip terkunci. Dalam uji UI, drag mengubah panjang dari **2 menjadi 9,5 beat** sementara `locked` tetap aktif. Operasi trim pada model sendiri menolak klip terkunci. [Kontrol dan penyimpanan nilai](../src/views/bottom_dock.rs#L1300) · [Aturan trim](../src/model.rs#L1387) | Nonaktifkan perubahan geometri selama terkunci dan lewatkan edit melalui aturan model. Uji ketiga kolom sebelum dan sesudah membuka kunci. |
| 12 | **Audisi Piano Roll dapat senyap.** Satu klik mengirim Note On dan Note Off pada frame UI yang sama. Jika worker menerimanya dalam satu blok, keduanya mendapat offset sampel nol. Synth native menghasilkan puncak **0** untuk pasangan ini. Dengan Note Off pada sampel ke-1.000, nada yang sama menghasilkan puncak **0,059**. [Klik tuts](../src/views/bottom_dock.rs#L938) · [Antrian nada](../src/audio.rs#L3765) | Kaitkan pelepasan dengan pointer-up atau jadwalkan durasi audisi pendek pada jam sampel audio. Uji bunyi aktual ketika tuts dan nota diklik. |
| 13 | **Otomasi master memindahkan gain melewati insert.** Fader master statis diterapkan sebelum rack. Ketika ada lane volume aktif, gain berpindah ke sesudah rack. Dengan WAV, limiter −12 dB, dan volume 0,25 yang sama, RMS berubah dari **0,04056 menjadi 0,03048** hanya karena volume ditulis sebagai titik otomasi. [Jalur mixer biasa](../src/audio.rs#L4404) · [Jalur dengan routing](../src/audio.rs#L4240) | Evaluasi nilai statis dan otomatis pada tahap sinyal yang sama. Uji dengan efek nonlinear pada mixer sederhana dan mixer berbus. |
| 14 | **Mix, Auto Mix, dan Master menganggap hasil lama masih berlaku setelah otomasi berubah.** Sidik jari analisis melewatkan otomasi track dan master. Dalam pengujian, otomasi menurunkan RMS dari **0,012299 menjadi 0** dan ketiga sidik jari masukan tetap identik. Pemeriksaan sebelum Preview/Apply bergantung pada sidik jari ini. [Sidik jari mix](../src/mix_assistant.rs#L1414) · [Auto Mix](../src/auto_mix_app.rs#L117) · [Master](../src/master_app.rs#L160) | Sertakan target, status bypass, kurva, dan titik yang memengaruhi audio. Uji bahwa mengubah lane membuat laporan lama kedaluwarsa sebelum dipakai. |
| 15 | **Use Clip di Reference Track menganalisis seluruh WAV.** Aksi hanya meneruskan path berkas ke penganalisis. Pada klip terpilih sepanjang **0,60 detik** dari WAV **2,40 detik**, jalur analisis sumber menghasilkan profil **2,40 detik**. Potongan lain ikut menentukan loudness dan spektrum referensi. [Aksi Use Clip](../src/main.rs#L2487) · [Penganalisis berkas](../src/mix_assistant.rs#L764) | Teruskan offset dan durasi klip sesuai tempo. Proyek sudah memiliki pembaca rentang untuk pemisahan dan transkripsi. Bandingkan dua potongan dengan karakter suara berbeda dari WAV yang sama. [Pembaca rentang](../src/separation.rs#L563) |
| 16 | **Mengubah Start/Length dari tab Song meninggalkan otomasi section di posisi lama.** Dalam uji UI, Start berubah dari beat 0 ke 12 dan titik yang terikat pada section tetap di beat 1. Arrange sudah memiliki logika untuk memindah atau menskalakan titik terkait. [Penulisan dari Song](../src/views/bottom_dock.rs#L5524) · [Pemindahan dari Arrange](../src/views/arrange.rs#L2062) | Gunakan operasi perubahan section yang sama dari kedua editor. Uji hasil posisi titik serta Undo untuk gerakan dan perubahan panjang yang identik. |
| 17 | **Editor tidak bisa mengubah titik otomasi bus atau master yang sudah tersimpan.** Renderer membaca lane tersebut dan Mixing menampilkan nilai aktifnya. Editor Arrange selalu mencari track berdasarkan `track_id`, sedangkan indikator Mixing hanya merespons hover. Proyek yang sudah memakai lane ini bisa diputar, tetapi titiknya tidak dapat dikoreksi dari editor. Temuan dari penelusuran kontrol native. [Status fitur](../docs/IMPLEMENTATION_STATUS.md#L13) · [Pemilihan pemilik lane](../src/views/arrange.rs#L3063) · [Indikator Mixing](../src/views/mixing.rs#L597) · [Pembacaan oleh renderer](../src/audio.rs#L4247) | Hubungkan editor yang ada ke pemilik lane track, bus, dan master. Uji perubahan titik dari UI sampai hasil render. |
| 18 | **Direct monitoring dapat melewati otomasi volume dan pan.** Pada track audio armed dan monitor aktif tanpa bus atau efek pemicu worker, input memakai matriks yang dihitung dari fader/pan statis. Lane volume nol pada track atau master tidak ikut mengatur input yang dipantau di jalur itu. Temuan dari kode callback dan pemilihan jalur. [Pemilihan jalur](../src/audio_direct.rs#L45) · [Matriks monitor](../src/audio_direct.rs#L102) | Arahkan input dengan otomasi aktif melalui pemrosesan yang mengevaluasi lane, atau evaluasi lane pada callback. Bandingkan level monitor dan backing pada titik mute/pan yang sama. |
| 19 | **Limiter True Peak dapat melewati ceiling pada transien.** Pada 48 kHz, burst stereo 16 kHz selama 121 sampel, amplitudo 1,25, fase 2 radian, dan release 120 ms menghasilkan **−2,783 dBTP** untuk ceiling **−3,000 dBTP**, diukur dengan estimator proyek. Tes lama mengukur bagian sinyal kontinu sesudah 128 sampel awal. [Pengendalian gain](../src/dsp.rs#L1795) · [Pengukuran pada tes lama](../src/dsp.rs#L2704) | Selaraskan deteksi puncak dan gain keluaran pada awal serta akhir transien. Verifikasi seluruh keluaran, termasuk sampel awal dan ekor, pada beberapa fase. |
| 20 | **Metronom playback mengganti interval klik setelah count-in pada birama 6/8.** Count-in menghitung klik memakai penyebut birama. Playback memakai batas beat seperempat. Dengan BPM tetap, rumus keduanya memberikan enam klik per bar selama count-in dan tiga sesudahnya. Temuan dari kedua jalur penjadwalan. [Count-in](../src/audio.rs#L3479) · [Metronom playback](../src/audio.rs#L4387) | Gunakan kebijakan subdivisi yang sama pada batas antara count-in dan playback. Periksa posisi sampel klik pada 6/8 dan 3/8. |
| 21 | **Hasil kalibrasi loopback yang sudah dibatalkan masih bisa menulis offset.** Setelah capture dipindahkan ke thread korelasi, `CancelLoopbackTest` hanya dapat membatalkan sesi yang masih disimpan worker. Hasil sukses yang datang belakangan tidak memiliki ID permintaan dan tetap ditulis ke konfigurasi. Temuan dari urutan pesan asinkron. [Penyerahan ke thread](../src/audio.rs#L6262) · [Pembatalan](../src/audio.rs#L6019) · [Penulisan offset](../src/main.rs#L2410) | Kaitkan hasil dengan ID pengukuran aktif dan identitas konfigurasi perangkat. Uji Cancel setelah capture selesai tetapi sebelum hasil diterima. |
| 22 | **Tes regresi loopback bergantung pada penjadwalan Windows.** Target simulasi 18 ms terukur **13,30 ms** pada suite utama. Dari lima pengulangan terpisah, tiga gagal dengan 26,85, 29,42, dan 25,52 ms. Fixture memberi timestamp yang sama untuk semua sampel yang dikuras pada satu iterasi. Hasil ini menunjukkan ketidakstabilan tes. Akurasi perangkat fisik memerlukan pengukuran tersendiri. [Clock dan timestamp fixture](../src/audio.rs#L12819) | Gerakkan clock pengujian dari indeks sampel dan gunakan timestamp per frame. Pertahankan pengujian integrasi perangkat secara terpisah. |
| 23 | **Menggambar tanda Freeze menghitung ulang cache proyek per klip yang terlihat.** Setiap kartu memanggil validator yang menghitung sidik jari region. Perhitungan itu mengkloning proyek untuk menyusun potongan. Pada fixture 12 track × 16 klip, median tiga pengukuran debug untuk 64 kartu sekitar **58 ms** dengan empat cache per track dan **0,016 ms** tanpa cache. Ini waktu pemeriksaan tanda saja pada mesin audit. [Kartu Arrange](../src/views/arrange.rs#L1651) · [Validasi region](../src/model.rs#L1096) · [Klon proyek](../src/model.rs#L1024) | Hitung daftar region valid sekali per track/revisi dan gunakan kembali saat menggambar. Ukur lagi pada build rilis dan pastikan edit satu klip tetap membatalkan cache yang tepat. |

## Hasil pengujian

| Pemeriksaan pada checkout | Hasil |
| --- | --- |
| Rust library, semua fitur, empat thread | **762 lulus, 1 gagal, 26 diabaikan.** Kegagalan ada pada simulasi loopback di temuan 22. |
| Rust binary, semua fitur, empat thread | **149 lulus, 9 diabaikan.** Dijalankan terpisah karena Cargo berhenti setelah kegagalan library. Total kedua target rutin adalah **911 lulus, 1 gagal, 35 diabaikan**. |
| Clippy seluruh target dan fitur dengan `-D warnings` | Selesai dengan kode keluar **0**. |
| Python transkripsi dengan runtime audio lokal | **71 lulus.** |
| Python pemisahan dengan runtime audio lokal | `unittest` menghitung **43 tes**, satu dilewati, dan melaporkan **dua galat inisialisasi kelas notebook**. |
| Dua uji integrasi model yang biasanya diabaikan | Transkripsi piano dan pemisahan stem menjalankan model lokal pada frasa sintetis **2,40 detik**. Keduanya lulus hingga impor hasil dan Undo. |
| Empat uji tambahan FX VST3 yang biasanya diabaikan | Satu tes selesai sebelum proses berhenti sebagaimana dicatat pada temuan 2. |
| Pemeriksaan tambahan | Interaksi editor headless, render synth/WAV, Freeze, sidik jari analisis, pengukuran limiter, serta dekode FLAC dengan FFmpeg dan libsndfile. |

Perintah untuk rangkaian utama Rust dan Python tercatat di bawah. `python` merujuk interpreter runtime audio dengan dependensi proyek.

```powershell
cargo test --locked --all-targets --all-features --quiet -- --test-threads=4
cargo test --locked --all-features --bin noctave-lab --quiet -- --test-threads=4
cargo clippy --locked --all-targets --all-features --quiet -- -D warnings
python -B -m unittest discover -s scripts/transcription -p 'test_*.py' -q
python -B -m unittest discover -s scripts/separation -p 'test_*.py' -q
```

Uji Python dan model memakai dependensi serta bobot yang sudah terpasang secara lokal. Uji integrasi memakai salinan sementara bobot dan masukan sintetis. Pengukuran loopback kabel, pemisahan port fisik DS-ORCA, pengujian dengar BBC multi-instance, dan akurasi musikal pada rekaman berlabel masih memerlukan verifikasi tersendiri.
