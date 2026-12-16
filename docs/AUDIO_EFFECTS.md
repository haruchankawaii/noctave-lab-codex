# Browser dan rantai efek audio

## Mengatasi frekuensi yang bertabrakan

1. Pilih track yang ingin diberi ruang, misalnya piano yang menutupi vokal. Tambahkan **Effects → Spectrum Balance** pada piano. Saat pertama dipasang, insert ini meneruskan audio tanpa mengubah sampel.
2. Putar bagian saat piano dan vokal berbunyi bersama. Buka **Open analyzer** untuk tampilan besar. Pilih **Compare → vokal** atau **Other tracks** untuk membandingkan dengan gabungan energi track lain. Jangan solo piano.
3. Atur **Strength**. Matikan **Allow gentle boost** jika hanya ingin memotong frekuensi. Klik **Auto Correct** dan biarkan bagian tersebut diputar selama pengukuran. Gunakan bagian yang mewakili lagu.
4. Hasil muncul sebagai band EQ di insert itu saja. Klik band untuk mengubah frekuensi tengah, gain, Q, atau menonaktifkannya. Bandingkan dengan bypass. **Ctrl+Z** memulihkan setelan sebelumnya. **Reset curve** mengembalikan kurva datar.

Auto Correct mengukur sinyal track yang aktif setelah efek, pan, dan fader. Pengukuran memerlukan sekitar dua detik audio yang berbunyi bersamaan dan dibatalkan setelah sepuluh detik jika data kurang. Kurva baru menggantikan kurva Spectrum Balance pada track terpilih. Track pembanding, instrumen, nada MIDI, dan insert EQ lain tetap utuh. Pada bus dan master, gunakan alat pemantauan dan referensi.

Analisis memakai FFT stereo 8.192 sampel dengan jendela Hann dan 30 pita sepertiga oktaf. Kekuatan relatif pada pita yang sama menjadi petunjuk potensi masking. Koreksi penuh dibatasi hingga tiga potongan sebesar maksimal 3,5 dB per band dan satu penguatan maksimal 1,2 dB pada area yang lebih bebas jika tersedia ruang level. Tanpa overlap yang cukup kuat, kurva lama dipertahankan. Ini pengaturan statis berdasarkan bagian yang diukur. Tumpang tindih bisa menjadi bagian penting dari aransemen, jadi dengarkan juga bagian lain.

**Freeze** menahan grafik. **Clear peak** menghapus jejak puncak. **Capture reference** mengambil spektrum saat ini sebagai pembanding selama sesi panel. Dua angka relatif menandai perbedaan terbesar pada pita yang sama-sama memiliki sinyal setelah level disetarakan. Korelasi L/R yang mendekati −1 menunjukkan kemungkinan sinyal saling menghilangkan saat dijumlahkan ke mono.

## Dinamika

- **Dynamic EQ** mengubah gain satu pita ketika level detektor melewati threshold. Gunakan preset Vocal de-ess untuk sibilans atau Kick bloom untuk resonansi bass. Gunakan **Solo band** untuk mendengar pita terpilih dan matikan kembali sebelum ekspor. Pasang beberapa instance untuk bekerja pada beberapa area secara independen.
- **Bus Compressor** menyediakan detektor RMS atau Peak, filter Key HP pada detektor, makeup, dan campuran paralel. Mulai dengan Gentle glue untuk bus atau Drum parallel untuk mempertahankan transien.
- Kedua efek mendukung sidechain dari track atau bus lain. Misalnya, gunakan vokal sebagai sidechain Dynamic EQ piano untuk meredam area vokal hanya saat vokal masuk.

Browser sidebar mengelompokkan instrumen VST3 menurut vendor, efek audio native
menurut kategori, EQ/mastering, serta file audio proyek menurut track. Folder
dapat dibuka/ditutup dan pencarian membantu menemukan item tanpa menggulir semua
instrumen. Kategori ini merupakan browser library proyek, bukan pemindahan file
plugin pada disk.

## Menambahkan dan mengatur efek

Pilih track lalu tarik efek dari browser ke panel **Effects**, atau langsung
ke track/channel strip. Tab Effects tersedia bersama editor clip/instrumen,
termasuk piano roll, string roll dan preview audio. Rack tersedia pada **track,
bus/group, return dan Master**. Target **Master** memproses gabungan keluaran
yang diarahkan kepadanya. Project lama tetap memakai jalur langsung ke Master.

Kartu efek mengikuti urutan pemrosesan dari kiri ke kanan. Tarik judul kartu
atau pegangan di sebelah namanya, lalu lepas di garis biru untuk menyisipkan
efek di posisi baru. Tahan kursor dekat tepi rack untuk menggulir saat drag.
Gunakan bypass untuk membandingkan hasil.
Perubahan parameter dan urutan dapat di-Undo/Redo dan disimpan dalam proyek.
Project lama terbuka dengan rantai kosong sehingga suaranya tetap sama.

## Automasi knob efek bawaan

Buka lane automasi di Arrange atau **Channel automation** di Mixing. Pilih
**Drive** untuk Saturation, Overdrive, Distortion atau Fuzz, **Gain** untuk Amp &
Cab, **Decay** untuk Reverb, atau **Feedback** untuk Delay. Nilai titik memakai
satuan knob dan mendukung kurva Linear dan Step. Lane pada track, bus dan Master
ikut diproses saat playback dan ekspor. Bypass lane untuk memakai nilai knob
yang ditetapkan di rack.

## Routing mixer dan VST3 effects (0.28)

Di **Mix**, gunakan **+ Bus** untuk grup atau **+ Return** untuk return Reverb/
Delay dengan wet mix 100%. Pilih strip, lalu tentukan **Output**: Master,
bus lain, atau **No output**. **+ Send** menyalin sinyal ke bus lain sehingga
keluaran utama tetap dapat dipakai. Send baru dimulai pada −12 dB; ubah level,
enable dan pre/post-fader pada panel Routing. Pre-fader dan post-fader sama-sama
sesudah insert; pre-fader mendahului gain/pan, post-fader mengikutinya. Mute
mematikan kedua tap. Solo bus memasukkan kanal yang menuju bus tersebut;
jalur paralel yang tidak melewati bus solo tetap dikecualikan.

Folder **VST3 Effects** memuat hasil scan efek x64. Drag ke rack atau strip,
atau double-click untuk menambahkannya ke rack yang dipilih. Efek native dan
VST3 dapat disusun dalam satu rantai. Pilih kartu VST3 untuk membuka editor
vendor atau mengubah parameter generik. State komponen/controller dan parameter
disimpan bersama proyek. Tidak ada efek atau lisensi pihak ketiga yang dibundel.

Compressor native mempunyai pilihan **Sidechain**. Pilih sumber track/bus dan
tap pre/post-fader, lalu atur Key gain. Sumber hanya menggerakkan detector;
audio sumber tetap mengikuti Output dan send miliknya. **No output** membuat
sumber hanya terdengar melalui send atau dipakai sebagai key. Mute mematikan
key. **Internal / self** memakai sinyal Compressor sendiri. Input key VST3
ditampilkan setelah instance menyatakan mempunyai auxiliary input mono/stereo.
Koneksi feedback, termasuk lingkaran yang melewati sidechain, ditolak sebagai
satu transaksi sehingga edit yang gagal tidak mengubah proyek.

Tersedia paling banyak 32 bus, 16 send per sumber, 128 koneksi sidechain dan
32 insert VST3 per proyek; tiap rack mengikuti batas 24 efek. Kompensasi delay
mengikuti jalur bus/send dan menyelaraskan key pada posisi insert yang dituju,
dengan batas dua detik dan storage delay 64 MiB. Sinyal wet monitor pada proyek
ber-routing melewati worker graph yang sama. Lihat [routing mixer](MIXER_ROUTING.md)
dan [cakupan VST3](VST3.md) untuk batas serta perilaku ekspor.

## Efek yang tersedia

- **Parametric EQ:** delapan band dengan high-pass, low/high shelf, bell dan
  low-pass. Grafik respons frekuensi memperlihatkan gabungan band. Frequency,
  gain, Q dan enable dapat diatur untuk masing-masing band.
- **Reverb:** ruang stereo, wet/dry mix, ukuran, damping dan predelay.
- **Delay:** waktu echo, feedback dan wet/dry mix.
- **Chorus:** modulation rate, depth dan wet/dry mix.
- **Compressor:** threshold, ratio, attack/release, soft knee dan makeup gain.
- **Saturation:** drive dan wet/dry mix.
- **Guitar Focus:** high-pass, body center/gain, upper-mid Definition,
  pre-drive trim dan mix untuk membentuk gitar sebelum clipping.
- **Guitar Denoise:** reduksi noise per frekuensi saat not dimainkan,
  noise floor/sensitivity, transient protection, release, hum Off/50/60 Hz
  dan dry/wet. Tempatkan sebelum drive untuk menjaga noise tidak ikut
  diperkuat dan terdistorsi.
- **Pitch Shift:** interval/cents untuk gitar dan chord, Tone preserve dan
  Pick protect, mode Quick/Live/Detail, Output dan dry/wet yang disejajarkan.
- **Distortion:** high gain dengan bass tightening, tone, presence, gate,
  output dan wet/dry mix.
- **Overdrive:** clipping asimetris dengan tone, bite/mid push, output dan mix.
- **Fuzz:** drive, tone, bias dan envelope sag untuk tekstur padat atau kasar.
- **Super Thin:** low/high cut, resonant focus dan edge untuk suara gitar
  sangat tipis, seperti kawat, kaca atau radio kecil.
- **Stereo Width:** side level 0–2× sambil mempertahankan mid/mono sum.
  0 membuat mono; 1 menjaga stereo asli. Perubahan diperhalus 5 ms tanpa
  latensi/tail. Preset Mono, Controlled dan Original tersedia. Memperbesar side
  tidak mengembalikan informasi yang hilang dalam mono. Master Assistant dapat
  menyarankan narrowing ringan berdasarkan side energy/correlation.
- **Limiter:** sample-peak ceiling dan release.
- **Utility Gain:** gain dalam dB.

Keenam belas efek memiliki factory preset yang tetap dapat diedit. Distortion
menyediakan tujuh pilihan, termasuk Glass Wall untuk shoegaze yang lebih terbuka.
Overdrive, Fuzz, Super Thin, Guitar Focus, Guitar Denoise dan Pitch Shift masing-masing
menyediakan enam pilihan genre. Stereo Width menambah tiga preset mid/side;
seluruh bank berisi 62 preset original. Dropdown preset
menampilkan nama dan genre; arahkan pointer ke pilihan untuk membaca karakter
dan saran pemakaiannya. Mengubah kontrol menampilkan **Custom settings**.
Preset mengganti parameter efek terpilih sebagai satu Undo, mempertahankan
ID, urutan dan status bypass. **Reset** mengembalikan parameter default.
Setiap efek menyimpan state dropdown sendiri; berpindah dari Reverb yang
mempunyai dua preset tidak memotong enam pilihan preset efek gitar (perbaikan
0.6.1).

Editor native memakai warna per efek dan visual sesuai fungsinya: respons EQ,
refleksi ruang, echo trail, orbit chorus, kurva dinamika, karakter clipping,
spectral window dan transformasi gain. **RESPONSE SKETCH** adalah ilustrasi
parameter, bukan analyzer atau meter audio live. Knob dapat di-drag vertikal
atau horizontal; **Shift** memperhalus gerakan, arrow keys mengatur knob yang
fokus, double-click mereset kontrol, dan nilai angka dapat diketik langsung.
Grafik EQ tetap dapat di-drag untuk frequency/gain tiap band.

Guitar Focus menampilkan **FILTER RESPONSE**, yaitu respons gabungan filter
DSP, trim dan dry/wet pada sample rate aktif. Area Low end, Body dan Definition
membantu membaca bagian spektrum yang dibentuk. Garis abu-abu menunjukkan
trim tanpa filter, sedangkan ruler trim menampilkan nilai kontrol yang disetel;
keduanya bukan meter sinyal live.

Pada track gitar, **Guitar tone → Replace rack with Shoegaze Clarity** mengganti
seluruh efek track dengan **Guitar Focus Shoegaze Separation → Distortion Glass
Wall → cleanup EQ**. Satu Undo mengembalikan rack sebelumnya; audio sumber dan
rack master tetap terjaga. Tambahkan reverb sesudah recipe jika diinginkan.
Gunakan Pre-drive trim dan Drive untuk mengatur kepadatan clipping. Output
efek dan fader mengatur level sesudah clipping. Lihat [panduan gitar](GUITAR_EFFECTS.md)
untuk langkah penyesuaian dan perbandingan pada volume yang setara.

**Guitar tone → Add Guitar Denoise first** menambahkan denoiser di awal rack
track sebagai satu Undo, mempertahankan semua efek lama, clip/WAV dan rack
master. Bila denoiser sudah ada, perintah memilihnya tanpa membuat duplikat;
periksa agar urutannya tetap sebelum drive. Pilihan ini dapat dijalankan
setelah recipe Shoegaze Clarity. Urutan umum: **Denoise → Focus → drive → EQ
→ efek ruang**. Enam preset denoiser mencakup Clean Shoegaze, Tight High Gain,
Djent Detail, Post Rock Sustain, Gentle Clean dan Strong Hiss; tiga pertama
memakai hum 50 Hz, sisanya Off. Frekuensi hum dapat diubah sesuai rekaman.
Mode hum memakai satu notch sempit pada fundamental 50 atau 60 Hz. Harmonik
lebih tinggi tidak diberi notch otomatis karena dapat berimpit dengan not
gitar; sisa hum yang tumpang tindih tidak dijamin terpisah.

Guitar Denoise menurunkan gain bagian spektrum yang mendekati perkiraan noise,
termasuk ketika bagian lain mengandung not gitar. Ia memakai FFT 512 sampel
dengan window sqrt-Hann, hop 128, smoothing gain dan proteksi onset. Noise
floor adalah perkiraan RMS broadband yang disetel pengguna; bentuk spektral
diperkirakan dari input pelan selama proses, dengan digital zero dilewati.
State perkiraan ini tidak disimpan sebagai profil proyek. Visual denoiser
merupakan **RESPONSE SKETCH** dari kontrol, bukan analyzer live. Pengurangan
berlebihan tetap dapat merusak sustain/overtone; efek tidak menjamin pemisahan
sempurna atau menghilangkan semua noise yang tumpang tindih dengan gitar.
State notch dikosongkan sesudah 128 sampel input persis nol berturut-turut
untuk menghindari ringing pada padding digital. Buffer spectral tetap utuh
dan sustain nonzero tetap diproses; ini tidak memakai gate amplitudo.

[Panduan efek gitar dan susunan genre](GUITAR_EFFECTS.md) menjelaskan voicing,
preset dan penggunaan Super Thin sebagai layer terpisah.

**Guitar tone → Add Clear Octave before drive** menyisipkan Pitch Shift dengan
preset −12 semitone/Live/Mix 100% setelah denoiser di depan dan sebelum rack
lainnya, satu Undo tanpa mengganti efek lama atau source. Efek yang sudah ada
dipilih tanpa duplikasi. Phase locking peak/partial, koreksi envelope tone
dan reset fase onset mempertahankan detail relatif terhadap pemindahan bin
yang terpisah. Tidak ada dry note yang sengaja ditambahkan oleh Tone preserve
atau Pick protect. Quick memiliki latency 1280 frame (26,67 ms pada 48 kHz),
Live bawaan 2304 frame (48 ms), dan Detail 4096 frame (85,33 ms); delay hardware
tetap ditambahkan saat monitoring. Live menganalisis 4096 sampel dengan output
crop 512; Quick memakai analisis 2048/crop 512. Detail memakai window penuh.
Dry/wet sejajar, playback/ekspor mengompensasi latency. Neutral pitch mempunyai
latency nol; Mix 0/bypass memelihara dry tepat. Resolusi Quick lebih rendah;
chord senar rendah yang rapat dapat meleset, sehingga Live disetel sebagai
mode bawaan. Semua mode masih bisa mempunyai artefak. Visual harmonic shift adalah konfigurasi,
bukan analyzer. Perubahan interval/mode memerlukan pengisian buffer baru.

Pada master, EQ → Compressor → Limiter menyediakan rantai mastering dasar yang
bisa disusun dan disesuaikan sendiri. Limiter ini membatasi sample peak; belum
merupakan true-peak limiter atau sistem auto-master/LUFS.

## Playback, monitoring dan rekaman

Efek track diproses sebelum gain/pan track. Efek master diproses sesudah gain
master. Audio, MIDI/VST3 dan Idea menggunakan rantai yang sama untuk playback
serta export WAV. Tail efek delay/reverb ikut dipertimbangkan saat export.

Jika efek aktif pada track audio yang dimonitor, pada master, atau routing
bus/send digunakan, monitoring
wet melewati render worker. Jalur tersebut dapat memiliki latensi lebih tinggi
daripada monitoring dry callback. Rantai kosong atau seluruh efek dibypass
mempertahankan jalur dry rendah latensi bila proyek tidak memakai routing.

Mode rekaman rendah latensi juga membypass sementara Pitch Shift nonneutral
dan Guitar Denoise aktif di **rack bus**, selain track dan Master. Pengaturan
tersimpan tetap utuh; menonaktifkan mode memakai edit terbaru. Kebijakan ini
tidak menjanjikan latensi rendah untuk setiap efek VST3 vendor.

File rekaman mempertahankan sumber sebelum rantai efek track/master. Preset
capture Raw/Noise Isolated dan gain input tetap merupakan pengaturan input
tersendiri. Freeze menyimpan sumber sebelum efek; mengganti efek pada track
frozen tidak membakar efek dua kali ke cache dan tidak mengubah audio sumber.

Empat efek gitar memakai oversampling 4× pada tahap nonlinear, filter DC dan
parameter gain/mix yang diperhalus. Dry/wet disejajarkan; latensi 16 frame per
stage gitar aktif diperhitungkan dalam kompensasi antar-track, preview dan
trimming ekspor. Pada 48 kHz nilainya sekitar 0,33 ms per stage. Mix 0 dan bypass
mempertahankan sumber dry. Filter tone bukan cabinet impulse response.
Guitar Focus memakai filter linear dengan gain/mix yang diperhalus; ia tidak
menambah clipping, oversampling atau latensi stage nonlinear.
Guitar Denoise menambah latensi 512 frame ketika aktif (sekitar 10,67 ms pada
48 kHz), dengan dry/wet sejajar serta kompensasi antar-track dan trimming
ekspor. Mix 0 atau bypass memberi sumber dry dengan latensi denoise nol.

Bug pemisahan input fisik DS-ORCA (**AUDIO-001**) tetap terbuka dan ditunda;
fitur efek ini tidak menyatakan bug tersebut sudah terselesaikan.
