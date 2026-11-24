# Efek gitar dan preset genre

Tambahkan efek melalui **Browser → Audio Effects → Guitar & Drive** atau
**Effects → + Add effect**. Pilih kartu efek, pilih preset pada dropdown, lalu
sesuaikan terhadap gitar, pickup, level input dan arrangement. Preset adalah
starting point original, bukan salinan preset berlisensi atau model amp tertentu.
Nama genre membantu memilih karakter; knob tetap dapat diedit dan disimpan.

## My Tone, Tone Library, dan Metalcore DI

Di **Arrange** yang kosong, klik **Mono 1** atau **Mono 2** di samping **Guitar DI**, sesuai masukan gitar pada pasangan input perangkat. Satu klik menambah track audio dengan input tersebut, mengaktifkan arm dan monitoring, serta membuka rack **My Tone**. Tekan **R** saat siap merekam. Di proyek yang sudah berisi track, perintah yang sama tersedia di **Library → Drop Target → Add Guitar DI Track**. Track lain yang sudah di-arm tetap ikut saat merekam.

Pilih track audio gitar, buka **Effects**, lalu klik **My Tone**. Pada pemakaian pertama, tombol ini memasang **Metalcore DI**. Guitar Focus memakai preset *Tight Foundation* untuk mengurangi penumpukan frekuensi rendah sebelum drive. Amp & Cab memakai *Tight Precision Cab*, dengan kabinet 4×12 dan gain 24 dB. Dengarkan satu riff berisi palm mute dan akor terbuka sambil mengatur gain sesuai level pickup. Jika ingin mendengar efek saat bermain, aktifkan monitor pada track.

Untuk menyimpan hasilnya, pilih **Guitar tone → Save rack as My Tone**. Urutan, parameter, dan status bypass efek bawaan disimpan secara lokal untuk akun Windows. Klik **My Tone** pada track audio di proyek lain untuk memanggilnya. **Guitar tone → Use Metalcore DI** selalu tersedia untuk kembali ke preset awal.

Untuk menyimpan beberapa rack, isi **New tone name** di menu **Guitar tone**
dan klik **Save new**. Klik nama preset untuk memanggil rack. **Favorite**
menetapkan preset yang dipanggil tombol **My Tone**, sedangkan **Update**
menyimpan rack aktif ke preset itu. Rack My Tone lama muncul dengan nama
**My Tone** ketika pustaka pertama dibuka.

Pemanggilan tone mengganti rack insert pada track terpilih. Satu **Undo** mengembalikan rack beserta otomasinya. WAV hasil rekam tetap menyimpan sinyal sebelum rack gitar. Pengaturan input perangkat tetap berlaku saat merekam. Rack berisi VST3 dapat disimpan bersama proyek, sedangkan **Save rack as My Tone** tersedia untuk rack berisi efek bawaan.

## Tujuh karakter utama

- **Pitch Shift** mengubah nada gitar/chord dengan pemindahan peak spektral
  yang mempertahankan hubungan fase, koreksi envelope tone dan proteksi onset.
  Mode Live mempertahankan analisis panjang dengan output pendek; Quick lebih
  responsif untuk solo tetapi chord rendah rapat dapat meleset. Detail memakai
  synthesis penuh dengan delay lebih besar.

- **Guitar Denoise** mengurangi hum dan noise spektral sebelum drive. Tiap
  bagian spektrum mempunyai gain sendiri, sehingga noise dapat dikurangi
  ketika not gitar tetap berbunyi. Transient protect menjaga onset petikan;
  hum 50/60 Hz memberi satu notch sempit pada fundamental pilihan.
  Efek ini tidak bergantung pada gerbang volume seluruh sinyal.

- **Guitar Focus** membentuk sinyal sebelum drive: high-pass untuk low end,
  bell untuk body/low mid, Definition untuk upper mid dan top end, serta
  Pre-drive trim untuk mengatur level yang masuk ke clipping. Efek ini linear;
  ia tidak menambah distorsi. Grafik menampilkan respons filter DSP sebenarnya
  pada sample rate aktif, termasuk trim dan campuran dry/wet.

- **Distortion** memberi clipping high gain. Tightness mengurangi bass sebelum
  clipping untuk palm mute yang lebih rapat; Tone membatasi high frequency,
  Presence menambah upper attack, dan Gate mengontrol sustain/noise. Output
  mengatur level wet. Untuk tail panjang, gunakan threshold gate rendah.
- **Overdrive** memberi breakup asimetris. Bite mengurangi low end dan
  mendorong mid sebelum clipping. Drive rendah dapat dipakai sebelum
  Distortion; drive lebih tinggi cocok untuk crunch atau lead.
- **Fuzz** memberi clipping lebih padat. Bias mengubah ketidaksimetrian,
  sedangkan Sag mengurangi drive mengikuti envelope input untuk respons lebih
  lunak pada bagian kuat. Tone mengatur terang/gelap dan Mix menjaga sebagian
  attack dry bila diinginkan.
- **Super Thin** memangkas body melalui high-pass bertingkat, membatasi top
  end, memusatkan upper mid lewat Focus/Resonance, dan menambah grit lewat Edge.
  Low cut lebih tinggi menghasilkan suara lebih tipis. High cut selalu di atas
  low cut. Gunakan sebagai suara utama untuk interlude atau sebagai layer
  tipis di samping rhythm guitar yang penuh.

## Preset gitar

Bank efek bawaan berisi 76 preset. Distortion punya sembilan pilihan, termasuk
Glass Wall, Parallel Crunch, dan Tight Attack. Guitar Focus punya tujuh pilihan.
Guitar Denoise dan Pitch Shift masing-masing punya enam preset.

- **Pitch Shift:** Clear Octave (−12), Drop Tune (−2), Baritone (−5),
  Sub Octave (−24), Shoegaze Fifth (−7) dan Octave Layer (−12 dengan Mix 50%).
  Semua memakai mode Live; Clear Octave memakai Mix 100% agar nada asli tidak
  sengaja dicampur. Octave Layer memang merupakan blend nada asli/oktaf bawah.

- **Guitar Denoise:** Clean Shoegaze, Tight High Gain dan Djent Detail memakai
  hum 50 Hz. Post Rock Sustain, Gentle Clean dan Strong Hiss memulai dengan
  hum dimatikan. Pilih 60 Hz atau Off bila cocok dengan interferensi rekaman;
  nama genre tidak menentukan frekuensi hum sumber.

- **Guitar Focus:** Shoegaze Separation (Shoegaze), Tight Foundation (Modern
  metal), Pick Separation (Djent), Open Layers (Post rock), Clean Chime
  (Clean/alternative), Warm Definition (J-rock/alternative).

- **Distortion:** Glass Wall (Shoegaze), Iron Precision (Modern metal), Polyrhythm (Djent), Wall of
  Light (Shoegaze), Crescendo (Post rock), Obsidian (Doom/sludge), Neon Rhythm
  (J-rock/alternative).
- **Overdrive:** Tight Boost (Modern metal), Pick Architect (Djent), Velvet
  Bloom (Shoegaze), Horizon (Post rock), Amber Touch (Blues/soul), City Lights
  (J-rock/indie).
- **Fuzz:** Black Alloy (Modern metal), Fractal Teeth (Djent), Velvet Avalanche
  (Shoegaze), Slow Sunrise (Post rock), Wool Mountain (Doom/stoner), Broken
  Speaker (Garage/noise).
- **Super Thin:** Steel Filament (Modern metal), Needle Pick (Djent), Glass
  Thread (Shoegaze), Distant Wire (Post rock), Pocket Radio (Lo-fi/indie),
  Chrome Sliver (Industrial/experimental).

## Shoegaze yang lebih terbaca

Pada track gitar, buka **Effects → Guitar tone → Replace rack with Shoegaze
Clarity**. Perintah ini mengganti seluruh rack track dengan **Guitar Focus
Shoegaze Separation → Distortion Glass Wall → cleanup EQ**. Satu Undo
mengembalikan rack sebelumnya. Clip, WAV sumber dan efek master tetap utuh.
Tambahkan Reverb, Delay atau Chorus sesudahnya sesuai kebutuhan ruang/tekstur.

Guitar Focus mengurangi penumpukan low mid sebelum clipping, mengangkat
definition secara moderat dan menurunkan level masuk. Glass Wall memakai Drive
lebih rendah dan Tone lebih terbuka daripada Wall of Light. Wall of Light
tetap tersedia dengan karakter padat sebelumnya; preset tersimpan pada project
lama tidak diganti otomatis.

Mulai dari recipe lalu sesuaikan gitar:

1. Jika attack masih kabur, kurangi **Pre-drive trim** atau **Drive** dahulu.
   Output Distortion dan fader track berada setelah clipping: keduanya mengatur
   volume hasil, sehingga tidak mengembalikan attack yang sudah terkompresi.
2. Cari low mid yang menumpuk lewat **Body center**, lalu kurangi **Body gain**
   secukupnya. Pertahankan body yang dibutuhkan chord; Low cut terlalu tinggi
   akan membuat gitar tipis.
3. Tambahkan **Definition** dan buka **Tone** bila perlu, sambil memeriksa fizz
   dan pick noise. Hindari menaikkan semuanya sekaligus.
4. Bandingkan dengan volume yang setara. Setelah attack terbaca, tambahkan
   ruang; tail reverb sebelum drive ikut masuk ke clipping dan menambah density.

Perubahan ini dapat membantu definisi gitar entry level melalui EQ dan gain
staging. Karakter pickup, setup gitar, cara bermain dan kualitas capture tetap
memengaruhi hasil. Efek tidak merekonstruksi pickup gitar mahal atau detail
yang telah hilang karena clipping pada WAV yang sudah diproses.

Pada satu uji A/B lokal, sumber raw tidak menunjukkan clipping digital.
Distortion shoegaze sebelumnya mempunyai crest factor sekitar **6,43 dB**;
recipe Clarity sekitar **11,54 dB**, setelah keduanya disamakan ke **RMS
−18 dBFS**. Selisih peak terhadap RMS bertambah sekitar **5,11 dB**, yang
menunjukkan lebih banyak perbedaan attack dan level rata-rata pada take itu.
Ini pengukuran satu bahan uji, bukan klaim hasil dengar atau jaminan untuk
semua gitar. RMS matching juga bukan pengukuran loudness LUFS.

## Noise ketika gitar tetap dimainkan

Pada track gitar, pilih **Effects → Guitar tone → Add Guitar Denoise first**.
Perintah ini menambahkan Guitar Denoise di awal rack sebagai satu Undo dan
mempertahankan semua efek yang sudah ada, clip, WAV sumber dan rack master.
Jika track sudah mempunyai Guitar Denoise, perintah memilih efek tersebut
tanpa menambah duplikat. Periksa urutannya; tempatkan sebelum Guitar Focus
dan drive untuk mengurangi noise sebelum ikut diperkuat dan terdistorsi.

Susunan untuk definisi gitar: **Guitar Denoise → Guitar Focus → Distortion,
Overdrive atau Fuzz → EQ → Chorus/Delay/Reverb**. Shoegaze Clarity tetap
merupakan perintah penggantian rack dengan tiga efek; jalankan **Add Guitar
Denoise first** sesudah memilih recipe tersebut bila membutuhkan denoise.

Mulai dari preset yang sesuai, lalu sesuaikan perlahan:

1. Pilih **Hum 50 Hz** atau **60 Hz** hanya ketika interferensi berulang ada.
   Off mempertahankan bagian ini tanpa notch. Mode hum memakai satu notch
   sempit pada fundamental pilihan. Harmonik lebih tinggi dapat bertumpang
   tindih dengan not gitar, sehingga tidak diberi notch otomatis; sisa hum
   pada frekuensi tersebut tidak dijamin hilang.
2. Mulai **Noise floor** secara konservatif. Nilai ini merupakan perkiraan
   level RMS noise broadband, bukan threshold gate. Default −70 dBFS memberi
   starting point; menaikkan nilainya membuat lebih banyak energi dianggap
   noise. Dengarkan not pelan dan decay chord sambil menyesuaikannya.
3. **Reduction** mengatur batas maksimum pengurangan, bukan kenaikan gain.
   **Sensitivity** mengubah seberapa kuat bagian spektrum dianggap noise.
   Tingkatkan secukupnya; nilai besar dapat menghilangkan overtone dan sustain.
4. **Transient protect** mempertahankan lebih banyak detail onset petikan.
   **Release** memperhalus perubahan gain per frekuensi; decay yang terputus
   atau bunyi berair berarti pengaturan perlu lebih ringan. Bandingkan dengan
   Mix penuh lalu bypass pada volume yang setara.
5. Bila drive masih terlalu padat, kurangi Pre-drive trim atau Drive.
   Output efek dan fader berada sesudah clipping; keduanya tidak mencegah
   clipping input atau mengembalikan detail yang sudah terkompresi.

Kontrol tersimpan bersama proyek: Noise floor −100 sampai −25 dBFS (default
−70), Reduction 0–30 dB (16), Sensitivity 0,5–3 (1), Transient protect 0–1
(0,8), Release 20–500 ms (120), Hum Off/50/60 Hz (Off), serta Mix 0–1 (1).

DSP memakai FFT 512 sampel, window sqrt-Hann dan hop 128 dengan gain per bin
yang menyerupai Wiener, smoothing antar-frekuensi/waktu dan proteksi transient.
Bentuk noise diperkirakan dari bagian pelan yang masuk selama pemrosesan;
digital zero dilewati agar padding ekspor tidak dianggap profil noise baru.
Perkiraan ini adalah state runtime yang tidak disimpan. Noise floor tetap
perlu disesuaikan terhadap capture, khususnya bila tidak ada jeda noise saja.
Setelah 128 sampel input yang persis nol berturut-turut, state notch hum
dikosongkan untuk mencegah ringing pada padding digital. Buffer spectral
tetap diproses; aturan ini tidak memakai threshold amplitudo dan tidak
memotong sustain gitar yang masih mempunyai sampel nonzero.
Gambar **RESPONSE SKETCH** menunjukkan konfigurasi, bukan spektrum sinyal live
atau pembacaan profil noise yang sudah dipelajari.

Pada bahan uji lokal, raw mempunyai komponen stabil sekitar **50,052 Hz**
pada **−48 dBFS RMS**, termasuk ketika gitar dimainkan. Kandidat jeda singkat
di akhir masih berisi residual gitar; bagian setelahnya berupa digital zero.
Karena itu, hasil ini mendukung pilihan hum 50 Hz tetapi tidak membuktikan
adanya profil noise murni yang panjang atau mengukur semua noise pickup.

Pada reamp final, komponen 50,052 Hz selama bagian dimainkan turun 18,46 dB
di raw, 13,28 dB di Shoegaze dan 12,40 dB di high gain. Pembanding efek
disamakan ke RMS −18 dBFS, tanpa clipping; kandidat jeda pendek tidak menjadi
lebih keras. Angka ini mengukur fundamental interferensi pada satu take,
bukan seluruh noise, hasil dengar atau loudness LUFS.

Guitar Denoise mengurangi noise stasioner saat bermain; ia bukan model
pemisahan suara/speech dan tidak menjamin seluruh noise hilang. Noise dan
gitar yang menempati frekuensi sama tidak selalu dapat dipisahkan tanpa
mengubah nada. Gunakan pengurangan secukupnya untuk menjaga attack, body
dan sustain. Prinsip profil noise dan batas artefak dijelaskan dalam
[manual Noise Reduction Audacity](https://manual.audacityteam.org/man/noise_reduction.html);
[panduan notch](https://manual.audacityteam.org/man/notch_filter.html) menjelaskan
penanganan interferensi pada frekuensi tertentu.

## Turun oktaf untuk bermain langsung

Pilih **Effects → Guitar tone → Add Clear Octave before drive**. Pitch Shift
ditambahkan setelah denoiser yang ada di depan, sebelum rack lainnya, sebagai
satu Undo. WAV sumber, efek lama dan master tetap utuh. Jika Pitch Shift sudah
ada, perintah memilihnya tanpa membuat duplikat; periksa urutannya sendiri.
Mulai dengan **Clear Octave**, mode **Live**, Semitones **−12**, Cents **0**
dan Mix **100%**. Urutan awal: **Denoise → Pitch Shift → Focus → drive → EQ
→ efek ruang**. Bersihkan noise dan shift sinyal clean sebelum drive; memindah
pitch sesudah fuzz/distorsi juga memindahkan noise serta harmonik clipping.

Tone preserve mengoreksi envelope spektral sumber pada harmoni yang sudah
dipindahkan. Kontrol ini menjaga lebih banyak warna tone tanpa mencampurkan
not asli. Pick protect mengatur reset fase ketika onset terdeteksi; ia juga
tidak menambahkan dry note. Output mengatur level wet, sementara Mix menambah
dry yang sudah disejajarkan. Mix di bawah 100% menghasilkan dua nada sebagai
blend; gunakan 100% untuk menurunkan tuning suara utama.

Mode **Quick** memakai FFT 2048/hop 128 dengan synthesis crop 512 sampel:
latency 1280 frame (**26,67 ms pada 48 kHz**, 29,02 ms pada 44,1 kHz).
Mode **Live** bawaan memakai FFT 4096/hop 256 dan crop 512: latency 2304 frame
(**48 ms pada 48 kHz**, 52,24 ms pada 44,1 kHz). Crop dinormalisasi terhadap
window analisis agar tetap overlap-add yang sejajar. Mode **Detail** memakai
FFT 4096/hop 256 dengan synthesis penuh 4096: latency 4096 frame (**85,33 ms
pada 48 kHz**). Delay perangkat/buffer audio masih
ditambahkan saat monitoring. Playback antar-track dan ekspor mengompensasi
latency; kompensasi tersebut tidak menghapus waktu tunggu fisik saat bermain.
Dengan Guitar Denoise dan satu stage distorsi aktif, total delay algoritmik
pada 48 kHz menjadi sekitar **37,67 ms untuk Quick** atau **59 ms untuk Live**,
sebelum delay perangkat. Pilih Quick bila respons solo lebih penting;
bandingkan Live untuk power chord yang membutuhkan pitch lebih stabil.
Gambar **HARMONIC TRANSPOSE / CONFIGURED SKETCH** menunjukkan konfigurasi dan rasio,
bukan analyzer live atau jaminan spektrum output.

Kontrol proyek: Semitones −24 sampai +12, Cents −100 sampai +100, Tone preserve
0–1, Pick protect 0–1, Output −24 sampai +12 dB, Mix 0–1 dan Quick/Live/Detail.
Semitones+Cents dibatasi DSP pada rentang total −24 sampai +12. Pitch netral
tanpa gain memelihara bit sumber dengan latency nol; Mix 0/bypass juga dry
tepat. Perubahan pitch atau mode mengosongkan state lama dan memerlukan buffer
diisi ulang; hindari menggerakkan interval terus-menerus di tengah sustain.

FFT Quick yang lebih pendek mempunyai resolusi lebih rendah: fundamental chord
rapat di senar rendah dapat berbagi peak dan pitch dapat meleset. Gunakan Quick
untuk solo atau voicing sederhana; pilih Live untuk power chord rendah, Detail
untuk menilai sustain/render. Live dan Detail juga dapat memiliki artefak pada
chord rapat atau dua oktaf turun; keduanya memakai resolusi analisis yang sama.
Efek tidak menciptakan detail
yang sudah hilang dari pickup/rekaman dan tidak menjamin semua interval sama
jernihnya. Bila bass oktaf bawah terlalu berkurang, periksa Low cut di Focus/EQ
sesudah Pitch Shift: E2 sekitar 82 Hz menjadi E1 sekitar 41 Hz. Pengaturan lama
tetap dipertahankan dan tidak otomatis diturunkan.

Pendekatan peak-region didasarkan pada prinsip yang dijelaskan oleh
[Signalsmith Audio](https://signalsmith-audio.com/writing/2023/stretch-design/)
dan [Laroche/Dolson](https://www.ece.uvic.ca/~peterd/48409/Dobson1999.pdf).
Implementasi Rust di sini bersifat mandiri, bukan bundel library tersebut.

## Preset untuk petikan dan lapisan gitar

| Efek | Preset | Karakter |
| --- | --- | --- |
| Reverb | Bright Arpeggio Hall | Hall terang dengan predelay 48 ms dan decay nominal 3,4 detik. |
| Reverb | Long Bloom | Lapisan shoegaze dengan predelay 62 ms, damping lebih kuat, dan decay nominal 9 detik. |
| Guitar Focus | Pick Detail | Merapikan low-mid dan mengangkat definisi pick sambil menjaga dinamika gitar clean. |
| Distortion | Parallel Crunch | Crunch menengah yang menyisakan serangan dari sinyal clean. |
| Distortion | Tight Attack | Low end lebih rapat sebelum clipping untuk ritme modern metal. |
| Delay | Soft Repeats | Pengulangan 370 ms yang makin gelap pada setiap putaran. |
| Delay | Short Studio Echo | Slap 105 ms dengan feedback rendah untuk gitar clean. |
| Chorus | Slow Double | Ayunan stereo pelan dengan modulasi pitch ringan. |

**Decay** mengatur waktu nominal ekor reverb turun 60 dB. **Link to Room**
mengembalikan decay sesuai ukuran ruang. Predelay memberi jeda sebelum reverb
terdengar, sehingga awal petikan bisa terbaca. Damping membantu mengendalikan
frekuensi tinggi di sepanjang ekor. [FabFilter Pro-R 2](https://www.fabfilter.com/help/pro-r/using/maincontrols) · [Valhalla DSP](https://valhalladsp.com/2011/05/18/valhallaroom-the-late-controls/)

Pada Delay, **Filter repeats** mengatur low-pass untuk gema dan loop feedback.
Cutoff lebih rendah membuat gema lebih gelap. Pilihan rate, depth, dan mix di
Chorus menentukan kecepatan, kedalaman, dan porsi modulasi. [Strymon Brigadier](https://www.strymon.net/manuals/Brigadier_UserManual.pdf) · [Strymon Ola](https://www.strymon.net/manuals/Ola_UserManual.pdf)

Untuk drive, kedua preset memakai jumlah clipping dan pembentukan low end yang
berbeda. Pilih **Parallel Crunch** untuk akor dengan sebagian petikan clean,
atau **Tight Attack** untuk ritme high gain. [Panduan drive BOSS](https://articles.boss.info/whats-the-difference-between-a-ds-1-sd-1-and-bd-2/)

## Susunan yang bisa dicoba

**Modern metal / djent:** Overdrive dengan Tight Boost atau Pick Architect →
Distortion dengan Iron Precision atau Polyrhythm → EQ Rhythm Clarity. Kurangi
Drive jika attack menjadi terlalu padat; atur Gate agar note yang diinginkan
tetap terdengar. Tambahkan Limiter Peak Guard pada bus bila dibutuhkan.

**Shoegaze:** Fuzz Velvet Avalanche → Chorus Silver Drift → Delay Haze Echo →
Reverb Cloud Cathedral. Reverb sebelum fuzz memberi tekstur lain karena tail
ikut terdistorsi; ubah urutan kartu dan bandingkan lewat bypass. Overdrive
Velvet Bloom atau Distortion Wall of Light memberi alternatif density.

**Post rock:** Overdrive Horizon → Chorus Clean Tide → Delay Cascading Lines →
Reverb Wide Horizon. Delay menggunakan milidetik; 480 ms pada preset bukan
sinkronisasi tempo otomatis. Tambahkan Fuzz Slow Sunrise atau Distortion
Crescendo untuk bagian klimaks.

**Super thin:** Super Thin Glass Thread atau Distant Wire → Chorus → Delay →
Reverb. Pocket Radio cocok untuk interlude sempit; Needle Pick untuk lapisan
pick attack. Menaruh Super Thin setelah Distortion/Fuzz menghilangkan body
hasil drive tanpa mengubah audio sumber. Gunakan track duplikat dengan level
lebih rendah jika ingin mempertahankan rhythm guitar penuh.

## Kontrol, audio dan penyimpanan

Drag knob ke atas/kanan untuk menaikkan nilai; Shift untuk penyesuaian kecil.
Klik nilai untuk mengetik, arrow keys untuk knob fokus, double-click untuk
default kontrol dan Reset untuk default seluruh efek. Preset/parameter,
urutan dan bypass ikut Save/Undo. Ilustrasi di atas knob merespons parameter;
label RESPONSE SKETCH membedakannya dari pengukuran audio langsung. Guitar
Focus memakai **FILTER RESPONSE**: kurva DSP aktual dengan garis abu-abu untuk
trim tanpa filter. Ruler trim menunjukkan nilai yang disetel, bukan meter
headroom atau analyzer live.

Playback, monitoring wet dan export menggunakan DSP yang sama. Rekaman WAV
tetap mempertahankan sumber sebelum rack; freeze menyimpan audio sebelum efek.
Tahap nonlinear gitar memakai oversampling 4× dengan kompensasi latensi dry/wet
dan antar-track. Guitar Denoise menyelaraskan dry/wet dengan latensi 512 frame
(sekitar 10,67 ms pada 48 kHz), yang diperhitungkan oleh kompensasi playback
dan trimming ekspor. Mix 0 atau bypass memberi dry tanpa latensi denoise.
Efek ini menyediakan pedal/tone shaping; cabinet IR dan
VST3 audio-effect hosting masih tahap lanjutan.
