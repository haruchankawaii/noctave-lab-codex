# Mikrofon dan gitar DS-ORCA MK2

Gunakan mikrofon XLR pada input 1 dan gitar listrik pada input 2 dengan mode
Instrument/Hi-Z. Atur gain fisik pada interface agar sinyal jelas tanpa clipping.
Pengaturan DAW tidak mengubah preamp, phantom power atau switch Hi-Z perangkat.

Versi **0.17.0** menambah mode recording rendah latensi otomatis yang opsional.
Cadangan playback yang dapat dipilih, penyelarasan monitoring paralel, dan
koreksi residual penempatan take dari 0.16.0 tetap tersedia. Sumber rekaman tetap
tersimpan pada setiap track Audio/Idea sejak 0.3.7. Track mic
bisa memakai Input 1 dan track gitar memakai Input 2 dalam sesi yang sama.
Seluruh track Audio/Idea dan MIDI yang armed mulai bersama setelah satu count-in.
Perbaikan perangkat unavailable, sample rate bersama dan pesan error Apply dari
0.3.6 serta monitoring callback dari 0.3.5 tetap berlaku.

## Jika perangkat terdeteksi tetapi belum aktif

- Tekan **Apply audio settings** dan baca pesan error tepat di bawah tombolnya.
  **Apply to load channels** berarti channel belum dimuat; label itu berbeda
  dari channel yang benar-benar tidak disediakan driver.
- Sample rate harus didukung input dan output sekaligus. Jika ASIO sebelumnya
  memakai 44,1 kHz tetapi pasangan WASAPI hanya menerima 48 kHz, DAW memakai
  rate bersama yang tersedia. Setelah aktif, menu menampilkan rate yang valid
  untuk pasangan tersebut; periksa rate aktual setelah Apply.
- Pilihan perangkat tetap terlihat meskipun engine gagal dimulai. Untuk ASIO,
  panel driver terpilih dapat dibuka tanpa stream aktif agar input/output bisa
  diaktifkan sebelum mencoba Apply lagi.

Notifikasi latensi atau notifikasi sample rate ASIO yang nilainya tetap tidak
lagi menghentikan engine. Reset driver, perubahan sample rate nyata atau buffer
tetap memerlukan Apply ulang setelah aliran sebelumnya difinalisasi.

## ASIO4ALL v2

1. Buka **Audio**, pilih backend **ASIO**, lalu driver **ASIO4ALL v2**.
   Tekan **Apply audio settings**. Input dan output memakai driver yang sama.
2. Buka **ASIO control panel**. Di tampilan Advanced, aktifkan input dan output
   **HD USB Audio Device / DS-ORCA**. Matikan sumber lain seperti DroidCam atau
   Realtek jika tidak sedang dipakai. Nama channel berasal dari driver; nama
   `DroidCam` atau `Not Connected` perlu diperiksa sebelum menganggapnya sebagai
   input/output DS-ORCA.
3. Mulai dengan buffer **128 samples** di panel driver. Jika driver menolak
   ukuran tersebut atau audio masih dropout, pilih **256**. Gunakan sample rate
   yang tersedia pada driver. Tutup panel, lalu tekan **Apply audio settings** lagi
   agar DAW membaca ulang jumlah channel, nama, sample rate dan buffer.
   Jika 128 sudah stabil, ukuran **64** tersedia untuk mengurangi latensi lebih
   lanjut; kembalikan ke 128/256 bila suara terputus. Ukuran permintaan tidak
   selalu sama dengan buffer aktual yang diterima driver.
4. Di **Capture channels**, petakan slot **Input 1** ke channel mic interface dan
   slot **Input 2** ke channel gitar. Di **Playback channels**, pilih output kiri
   dan kanan interface yang menuju headphone. Tekan **Apply audio settings**.
5. Pilih preset **Raw** dan **Input gain 0 dB**. Tambahkan dua track Audio/Idea:
   pilih track mic lalu sumber **Input 1 · mono**, kemudian pilih track gitar
   lalu sumber **Input 2 · mono**. Source pada Arrangement, Settings dan Mix
   mengikuti track yang dipilih; dropdown pada channel strip Mix mengubah
   track tersebut. Aktifkan **Arm** dan **Monitor** pada track yang dibutuhkan.
6. Uji satu sumber pada satu waktu: bicara pelan lalu petik gitar. Perhatikan
   dua meter perangkat sebelum processing dan meter source track terpilih. Rekam take pendek,
   hentikan, lalu putar hasilnya untuk memeriksa channel yang benar.

## Sumber dan rekaman per track

Source tersimpan dalam proyek untuk setiap track Audio/Idea; mengganti source
track mic tidak mengubah track gitar. Perubahan source mendukung Undo/Redo.
Track baru mulai dengan Input 1. Pada proyek lama yang belum mempunyai source
per track, pilihan global yang tersimpan disalin ke track sekali saat dibuka;
setelah itu setiap track mempunyai pilihan sendiri.

**Input 1 · mono** dan **Input 2 · mono** menulis WAV satu channel dari slot
yang dipetakan. **Stereo** menulis WAV dua channel. Slot Input 1/2 di pengaturan
perangkat tetap merupakan peta channel driver yang dipakai seluruh proyek.
Source yang memerlukan channel yang tidak tersedia tidak dapat dipilih pada
engine aktif. Pemilihan source dikunci selama rekaman agar routing take tetap.

Arm kedua track untuk merekam mic dan gitar serentak. Tombol Record memberi
aba-aba satu bar sekali, kemudian semua track Audio/Idea yang armed mulai pada
boundary yang sama. Track MIDI yang armed dapat ikut sesi ini dengan count-in
yang sama. Setiap lane audio menampilkan clip dan waveform yang tumbuh sendiri;
Stop menyelesaikan seluruh take Audio/Idea sebagai satu perubahan proyek yang
dapat di-Undo bersama.

Preset **Raw/Noise Isolated** dan **Input gain** masih merupakan processing
capture bersama, sebelum source dipilih per track. Gunakan fader track untuk
mengatur level monitoring/playback mic dan gitar secara terpisah. Raw pada 0 dB
mempertahankan sampel tanpa gate DAW.

Dua meter perangkat yang berlabel **before processing** selalu membaca kedua channel
perangkat, meskipun track terpilih hanya memakai satu. Meter **Selected track ·
before processing** mengikuti source track tersebut: channel pertama untuk
Input 1, channel kedua untuk Input 2, atau peak keduanya untuk Stereo. Kedua
meter perangkat yang menyala tidak berarti track otomatis merekam kedua input.

Dengan rantai track/master kosong atau seluruh efek dibypass,
mode **Low-latency monitoring active** adalah monitoring software lewat callback
output pada **ASIO maupun WASAPI**. Sinyal input langsung (dry) tidak menunggu
render worker atau DSP VST3 sebelum terdengar. WASAPI menyelaraskan clock capture
dan playback melalui buffer terbatas dan interpolasi; ASIO menggunakan siklus
callback driver yang sama. Rekaman tetap menggunakan antrean capture terpisah,
bukan hasil interpolasi monitoring. Fader track/master, pan, mute/solo dan
Arm/Monitor tetap memengaruhi monitoring.

Efek aktif pada track yang dimonitor atau pada master membuat monitoring wet
melewati render worker. Pada 0.16.0, salinan input yang sama diselaraskan:
jika Input 1 dipantau melalui satu track dry dan satu track dengan efek, kedua
track melewati worker serta kompensasi latensi graf yang sama. Track Stereo
yang beririsan juga menghubungkan jalur Input 1/2 ke kelompok tersebut. Input
yang tidak beririsan dapat tetap memakai callback dry. Ini mengurangi selisih
waktu akibat mencampur salinan callback dengan salinan worker; delay/reverb
kreatif tetap mempunyai waktu efeknya sendiri.

Panel membedakan monitoring aktif, jalur wet, antrean aktual, target antrean
playback, dan latensi algoritmik graf dalam frame. **Estimated monitoring
latency** mencakup jalur aktif paling lambat: timestamp/laporan driver,
penyangga monitoring, antrean playback untuk jalur wet, serta kompensasi DSP
track/master. Latensi yang dilaporkan plugin dapat memengaruhi kompensasi graf.
Angka ini merupakan estimasi software, bukan pengukuran hardware loopback atau
jaminan latensi ketika worker/DLL tertahan.

File take tetap direkam sebelum efek track/master. Bypass efek untuk memakai
jalur dry rendah latensi apabila tidak ada jalur wet yang memakai input sama.
Lihat [Browser dan audio effects](AUDIO_EFFECTS.md).

Saat membandingkan dengan direct monitoring fisik DS-ORCA, dengarkan salah satu
jalur pada satu waktu. Dua jalur bersamaan dapat menghasilkan suara berlapis atau
comb filtering akibat selisih waktu. Direct monitoring fisik dapat lebih cepat
karena tidak melewati input/output komputer.

## Mode recording rendah latensi otomatis

Di **Audio**, aktifkan **Automatic low-latency recording** bila diperlukan.
Default **off**. Pilihan ini berlaku pada engine live tanpa menekan **Apply
audio settings** atau membuka ulang perangkat audio. Pengaturan dikunci selama
count-in, capture, dan finalisasi take yang masih tertunda.

Saat opsi aktif dan salah satu track di-**Arm**, engine sementara membypass
**Pitch Shift** dengan interval pitch nonnetral dan mix di atas nol, serta
**Guitar Denoise** dengan mix di atas nol. Kebijakan berlaku pada seluruh rack
track dan master, termasuk track backing yang tidak armed: latensi efek backing
dapat ikut menunda jalur monitoring melalui kompensasi graf. Rack menampilkan
**AUTO BYPASS**, sedangkan panel Audio melaporkan status aktual dari worker dan
jumlah efek yang sementara dibypass. **EQ, drive, reverb**, serta efek native
lainnya tetap mengikuti pengaturan yang disimpan.

Mode ini tidak mengubah flag enabled, UUID, parameter atau urutan efek pada
proyek dan tidak membuat langkah Undo. Edit manual selama mode aktif tetap
disimpan. Setelah seluruh track disarm atau opsi dimatikan, engine kembali
memakai pengaturan terbaru tersebut. Peralihan menyiapkan ulang buffer FFT dan
jalur output; guard handoff mencegah salinan input yang sama masuk melalui
antrean lama dan callback dry sekaligus. Jalur monitoring dapat mengalami jeda
singkat selama peralihan; ini bukan jaminan transisi tanpa artefak pada semua
perangkat.

Cache pre-FX track backing yang tidak armed tetap dapat dipakai. Track MIDI
frozen yang armed atau monitored mengikuti kebijakan instrumen live yang
dijelaskan di bawah. Suara playback/monitoring sementara dapat berbeda dari
hasil akhir: **export, analisis offline, dan A/B kandidat mix/master memakai
rack lengkap yang disimpan**, termasuk ketika track masih armed. Bypass
otomatis tidak dicetak ke WAV capture; source rekaman tetap mengikuti pilihan
input dan preset capture yang dipakai.

Mode ini tidak mengganti buffer hardware, **Playback safety buffer**, atau
koreksi residual penempatan take. Instrumen VST3 tetap dapat melaporkan latensi
dan memerlukan kompensasi. Latensi round-trip fisik belum diukur otomatis;
kalibrasi manual tetap diperlukan untuk mengoreksi residual timing. Kasus
pemisahan input **AUDIO-001 tetap terbuka dan investigasinya ditunda**.

## Cadangan playback dan instrumen live

**Playback safety buffer** pada Audio memilih cadangan kerja sequencer:
**Auto** memakai dua paket output pada WASAPI dan delapan periode pada ASIO,
untuk menampung callback yang datang setelah jeda scheduling. Pada WASAPI,
paket memakai ukuran terbesar antara periode aktual dan buffer endpoint;
sejak 0.21.4, kapasitas ring mengikuti hasil negosiasi perangkat, sehingga
permintaan buffer kecil dari ASIO tidak memotong cadangan WASAPI. Pilihan
**1–4 buffers** memberi kontrol eksplisit. Target dibatasi kapasitas antrean
dan sekurang-kurangnya memakai blok render 128 frame; periode perangkat yang
lebih kecil tidak membuat blok render mengecil. Tekan **Apply audio settings**
setelah mengubah pilihan dan lihat target serta antrean aktual di diagnostik.

Cadangan lebih besar memberi worker waktu untuk pulih dari keterlambatan
scheduling, dengan tambahan waktu respons untuk instrumen live dan monitoring
wet. Satu periode merespons lebih cepat tetapi mempunyai cadangan lebih kecil.
Pada 44,1 kHz/128 frame, target Auto ASIO adalah 1.024 frame (sekitar 23,2 ms).
Tambahan ruang ring dibanding versi sebelumnya hanya 4 KiB pada ukuran ini;
tidak menambah instance instrumen atau pekerjaan DSP per detik.
Jalur dry callback melewati antrean ini, sehingga pilihan tersebut tidak
menambah antrean dry. Buffer ini tidak menjamin plugin atau proyek berat selalu
bebas dropout; freeze track yang tidak perlu dimainkan live tetap berguna.

Track MIDI yang dibekukan sementara memakai instrumen aslinya ketika **Arm**
atau **Monitor** aktif pada engine live. Ini memungkinkan controller/piano roll
memainkan instrumen serta merekam MIDI baru. WAV cache dan clip asli tetap
disimpan; setelah Arm/Monitor dimatikan, cache yang masih valid dapat dipakai
lagi. Jika plugin asli tidak tersedia, playback cache dapat tetap terdengar,
tetapi input live memerlukan instrumen tersebut. Analisis dan export offline
mempertahankan kebijakan cache/quality masing-masing; status Arm/Monitor tidak
otomatis memaksa thaw pada render offline.

## Mengakhiri rekaman dan koreksi penempatan

Saat **Stop**, batas akhir ditetapkan dari timestamp capture. Packet input yang
baru tiba setelah tombol ditekan masih dapat berisi sampel sebelum batas itu;
worker tetap menerima bagian tersebut dan menolak sampel setelah batas. WAV
diselesaikan setelah clock capture mengonfirmasi batas akhir. Proses ini
asinkron, sehingga finalisasi take dapat berlanjut sesaat setelah playback
berhenti. Jika stream atau worker tidak mengonfirmasi batas, fallback dibatasi
dua detik dan menyelesaikan data yang sudah diterima. Periksa akhir take jika
perangkat terputus atau finalisasi mencapai batas tersebut.

**Recording placement → Residual offset** pada Audio mengoreksi sisa kesalahan
waktu yang sudah diukur. Default **0 ms**, rentang **−500 sampai +500 ms**.
Nilai positif memindahkan take audio berikutnya lebih awal; nilai negatif
memindahkannya lebih lambat. Nilai dikunci untuk satu batch sejak rekaman
dimulai dan diterapkan setelah Stop. Perubahan offset tidak menggeser clip yang
sudah ada dan tidak mengubah WAV atau MIDI. Jika koreksi melewati awal lagu,
hanya prefix sebelum beat zero yang disembunyikan melalui metadata source
offset. Take yang seluruhnya berada sebelum awal lagu tidak dimasukkan, tetapi
WAV-nya tetap dipertahankan.

Koreksi memakai detik, termasuk ketika melintasi perubahan tempo. Nilai kembali
ke zero setelah backend, perangkat, pemetaan channel, sample rate, buffer
perangkat, atau opsi RAW/periode rendah berubah. Ukur ulang pada konfigurasi
yang akan dipakai merekam.

Untuk kalibrasi manual:

1. Simpan pekerjaan dan buat proyek uji dengan tempo tetap. Set offset ke
   **0 ms**, preset **Raw**, gain **0 dB**, dan bypass efek track/master.
   Letakkan beberapa click pendek dari WAV yang diketahui pada posisi timeline
   yang jelas, sesudah count-in selesai.
2. Gunakan jalur loopback yang didukung interface/driver: output menuju input
   dengan koneksi dan level yang sesuai, atau channel loopback driver yang
   tersedia. Matikan **Monitor** pada track rekaman serta direct monitoring
   fisik untuk mencegah sinyal input kembali ke output. Pilih source input yang
   benar dan rekam playback click tersebut; jangan menilai ketepatan waktu dari
   permainan tangan atau suara yang didengar.
3. Setelah Stop dan finalisasi, bandingkan posisi onset click hasil rekaman
   dengan onset WAV referensi di timeline. Waveform DAW memakai preview peaks;
   untuk ketelitian dalam ms, periksa onset WAV dengan alat yang membaca posisi
   sampel. Pada proyek uji bertempo tetap dan offset zero, waktu onset hasil
   adalah `beat awal clip × 60 / BPM + indeks sampel onset / sample rate`.
   Kurangi waktu onset referensi lalu kalikan 1.000. Jika kedua onset sudah
   dinyatakan dalam beat, rumus yang sama adalah
   `(beat hasil − beat referensi) × 60.000 / BPM`.
   Hasil yang 12 ms terlambat berarti koreksi **+12 ms**; hasil yang 8 ms lebih
   awal berarti **−8 ms**. Gunakan selisih yang konsisten dari beberapa click,
   bukan satu lonjakan jitter.
4. Masukkan koreksi, rekam ulang sebagai take baru, lalu periksa apakah onset
   sudah sejajar. Jika selisih berubah-ubah, stabilkan perangkat/buffer terlebih
   dahulu; satu offset tetap tidak mengatasi jitter.

Jangan memasukkan angka **estimated monitoring latency** sebagai offset: angka
itu mencakup jalur mendengar dan berbeda dari residual penempatan take yang
harus diukur setelah count-in/capture. Langkah ini merupakan prosedur manual;
aplikasi belum menyediakan wizard atau hasil kalibrasi hardware otomatis.

## WASAPI RAW

Pilih backend **WASAPI**, input dan output **HD USB Audio Device**, lalu aktifkan
**RAW capture · bypass Windows voice processing** dan pilihan periode rendah.
Tekan **Apply audio settings**. Panel menampilkan RAW yang benar-benar diterima
serta periode capture/playback aktual dan batas minimum driver.

Preset **Raw**, gain **0 dB**, tidak memakai gate, high-pass, noise reduction,
normalisasi atau automatic gain di DAW. ASIO membaca channel driver secara
langsung; WASAPI RAW meminta Windows melewati processing suara yang bisa
mengurangi noise atau memotong suara pelan. Processing endpoint yang selalu aktif,
driver, firmware dan hardware tetap dapat berlaku, sesuai
[dokumentasi RAW Microsoft](https://learn.microsoft.com/en-us/windows/win32/api/audioclient/ne-audioclient-audclnt_streamoptions).

Preset **Raw** dan checkbox **RAW capture** adalah dua pengaturan berbeda.
Preset menjaga sampel di DAW; checkbox meminta bypass processing Windows.
Jika checkbox dimatikan, preset Raw saja tidak mengaktifkan WASAPI RAW. Periksa
status RAW yang diterima pada diagnostik sesudah Apply.

Jika driver menolak RAW, DAW menampilkan kegagalannya. Opsi RAW bisa dimatikan
secara eksplisit untuk compatibility mode; mode tersebut dapat memakai processing
Windows. **Noise Isolated** adalah pilihan terpisah yang memang memakai filter
dan pengurangan noise. Biarkan preset **Raw** saat mengecek keaslian sinyal.

Pada probe USB perangkat ini, shared RAW masih mempunyai periode minimum
**480 frame pada 48 kHz (10 ms)**. Permintaan 128 atau 256 frame tidak dapat
mengalahkan batas shared driver tersebut. ASIO memberi pilihan buffer driver
yang berbeda, tetapi ukuran aktual tetap harus dibaca dari perangkat.

## Jika input 1 dan 2 terlihat sama

**Issue AUDIO-001 masih terbuka.** Pengguna telah mencoba paket 0.3.7 dan
melaporkan pemisahan mic Input 1 dan gitar Input 2 tetap tidak berhasil pada
DS-ORCA, meskipun pemisahan bekerja di Ableton dengan ASIO4ALL. Investigasi
ditunda atas permintaan pengguna; panduan dan tes di bawah tidak berarti kasus
ini sudah selesai. Detail ada di [status implementasi](IMPLEMENTATION_STATUS.md).

Periksa nama channel dan pastikan kedua slot tidak memetakan channel yang sama.
Source track **Input 1 · mono** memilih channel slot pertama, sedangkan
**Input 2 · mono** memilih slot kedua; DAW tidak menjumlahkan keduanya. Dua meter
perangkat dibaca sebelum pemilihan source dan preset. Namun nama slot tidak membuktikan bahwa driver
mengirim port mic dan gitar secara terpisah.

Uji dengan satu sumber pada satu waktu dan bandingkan dengan aplikasi lain yang
sudah membaca gitar. Pengguna melaporkan mic dan gitar dapat terpisah di Ableton
melalui ASIO4ALL. Audit log Ableton mengonfirmasi input indeks 0/1 dengan format
yang sama seperti jalur CPAL DAW; interface HD USB yang terdaftar juga cocok.
Perbaikan 0.3.7 mempertahankan dua kanal capture sebelum source per track dipilih;
sebelumnya pilihan mono global menduplikasi satu kanal untuk semua track. Pada
WASAPI, pastikan checkbox RAW aktif dan diterima.
Pada ASIO4ALL, periksa pilihan HD USB dalam panel yang dibuka dari DAW ini;
ASIO4ALL menyimpan profil per aplikasi, sehingga pilihan dari aplikasi lain
belum tentu berlaku, sesuai [dokumentasi profil ASIO4ALL](https://asio4all.org/about/developer-resources/user-registry-settings/).
Jika kedua channel tetap sama, periksa routing USB/driver
dan dokumentasi perangkat sebelum menyimpulkan penyebabnya.

[Spesifikasi produsen DS-ORCA MK2](https://dolphinsound.id/product?id_product=8)
menyebut dua input dan stereo USB input/output. Spesifikasi tersebut tidak
menjelaskan apakah switch Mono memengaruhi capture USB atau hanya monitoring.
Kesamaan meter saja tidak membuktikan adanya penggabungan oleh hardware.

Input yang tidak disediakan driver ditandai unavailable; DAW tidak memalsukan
input gitar dengan menduplikasi mic. ASIO4ALL yang memakai perangkat lain atau
channel `Not Connected` perlu diatur kembali melalui panelnya.

Pada mesin pengguna, profil ASIO4ALL khusus `dist/DAW.exe` sebelumnya belum
memilih HD USB dan masih memakai DroidCam. Saat perbaikan 0.3.6, profil khusus
DAW diarahkan ke device/interface HD USB yang terdeteksi dan pin input/output,
dengan rate profil 48 kHz serta buffer 128. Salinan sebelumnya disimpan lokal
di `.validation/audio-v036/asio4all-daw-before.reg`. Defaults dan profil aplikasi
lain tidak diubah. Pemilihan profil ini belum membuktikan pemisahan mic/gitar
fisik. Proyek, preset Raw, gain, sumber mono dan opsi RAW Windows pengguna tidak
ditulis ulang oleh perubahan profil; rate konfigurasi DAW mengikuti hasil Apply
yang berhasil.

## Batas verifikasi

Regresi 0.3.7 melewati 275 tes rutin, termasuk source proyek/migrasi, routing
mono/stereo, rekaman serentak, waveform per lane, count-in bersama dan batch
Undo. Hasil native terbaru
dicatat pada [status implementasi](IMPLEMENTATION_STATUS.md); belum ada klaim
baru tentang pemisahan mic/gitar fisik berdasarkan tes software saja.

RAW Windows pada USB terbukti diterima dan noise rendah yang sebelumnya
tertekan kembali terlihat. Tes sampel memastikan suara pelan pada Raw unity
dipertahankan, termasuk setelah berpindah dari Noise Isolated. Tes monitoring
mencakup selisih clock, variasi ukuran paket output, render worker yang tertahan,
pergantian sumber dan pemulihan buffer. Periode engine yang dinegosiasikan tetap
dipakai sebagai acuan; ukuran paket callback yang berubah bukan periode baru.

Pada riwayat validasi 0.3.5, profil ASIO4ALL 2.17 sementara pada aplikasi uji memilih
HD USB input/output channel 1/2, **48 kHz / 128 frame**. Driver melaporkan latensi
300 + 396 frame, atau **14,5 ms estimasi**. Tiga siklus WASAPI–ASIO–WASAPI
menyelesaikan sembilan peluncuran tanpa crash. Ini berbeda dari probe 0.3.4 yang
memakai DroidCam/Not Connected dan tidak mengubah profil DAW pengguna.

Uji monitoring aktif 10 detik dengan render worker ditahan 300 ms melaporkan
input drop, monitor rebuffer dan output underrun **0** pada kedua backend.
WASAPI RAW memakai periode 480 frame dan estimasi sekitar **42 ms**; ASIO memakai
128 frame dan estimasi **14,5 ms**. Input tetap terbaca, sedangkan output monitor
dibisukan saat uji; hasil ini memeriksa callback dan buffer, bukan kualitas suara
yang didengar.

Probe RAW tiga detik menunjukkan dua channel USB sangat berkorelasi namun tidak
identik sebelum processing DAW; ambient ASIO juga berkorelasi. Belum ada uji
mic/gitar terpisah yang terkontrol. Pemisahan mic input 1 dan gitar input 2 fisik
serta kualitas monitoring pada kedua port masih perlu diuji pada perangkat.

Angka **estimated monitoring latency** berasal dari timestamp/periode atau
laporan latensi driver. Timestamp playback WASAPI kini memakai frame yang sudah
mengantre untuk dimainkan, bukan ruang buffer yang masih kosong. Angka tersebut
bukan pengukuran hardware loopback. Koreksi residual penempatan take tersedia
secara manual sejak 0.16.0 dan tetap memerlukan pengukuran pada konfigurasi
perangkat yang dipakai. Perhitungan antrean
mengikuti [GetCurrentPadding Microsoft](https://learn.microsoft.com/en-us/windows/win32/api/audioclient/nf-audioclient-iaudioclient-getcurrentpadding).
