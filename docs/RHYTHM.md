# Humming refinement dan Rhythm Capture

Versi 0.10.0 melanjutkan prioritas Humming → Rhythm Capture → Rapid Kick dalam
planning. Semua analisis/transformasi berjalan lokal pada worker. Mulai versi
0.12.0, **Noctave Drums** menyediakan kit sintesis bawaan untuk audition, Apply,
WAV export dan Freeze. VST3 drum tetap bisa dipilih untuk suara tambahan.
Lihat [Noctave Drums](NATIVE_DRUMS.md) untuk kit, preset genre dan mapping MIDI.

## Humming ke Bass

Rekam/import WAV pada Idea layer Melody atau Bass, lalu Analyze dan koreksi
hasil pitch jika perlu. Di **Bass setup**, pilih Humming reference dan Reference
Strength. Contour yang ditampilkan berasal dari interpreted notes aktual.

Strength penuh mempertahankan onset, durasi dan rests dalam overlap source dengan
range/section pilihan. Pitch soft dipetakan ke chord, register, senar dan batas
leap; interval yang harus disesuaikan dijelaskan. Pitch/timing/phrase locks adalah
constraint keras. Sustain harus cocok dengan seluruh chord yang dilewatinya;
konflik meminta koreksi/unlock, bukan memendekkan not terkunci secara diam-diam.
Reference tidak di-loop atau di-time-stretch. Apply menghasilkan alternatif MIDI
baru dengan provenance source; WAV, raw notes dan interpretasi lama tetap utuh.
Harmony Discover yang sudah ada dapat memakai humming sebagai evidence harmoni.

## Kalibrasi dan capture drum

Rekam empat contoh Kick yang terpisah pada Idea layer, lalu buka **Rhythm**,
pilih source dan gunakan **Use source as Kick calibration**. Ulangi untuk Snare
dan Hat dengan suara pilihan sendiri. Nama suara/katanya bebas: engine memakai
onset, energi band, FFT centroid, zero crossings dan envelope, bukan pemahaman
kata. Contoh terlalu mirip, clipped, kosong atau kurang dari empat onset ditolak
tanpa mengganti bank yang valid.

Pilih take pola drum dan **Detect**. Quiet input dianalisis berdasarkan noise
floor/SNR relatif; gain sumber tidak diubah. Review kelas, similarity akustik,
ambiguity, timing dan velocity. Unknown harus dipetakan secara eksplisit atau
di-mute sebelum Generate. Similarity adalah kemiripan dengan kalibrasi, bukan
probabilitas kebenaran musikal. Raw hits, feature dan raw burst count tetap
terpisah dari koreksi yang dapat di-Undo.

## Interpretasi dan rapid pulses

- **Literal:** hanya performed hits dan koreksi eksplisit; satu hasil.
- **Quantized:** timing ke grid tanpa menghapus hit yang bertabrakan; satu hasil.
- **Assist/Style transform:** tiga alternatif seeded dari Modern Metal,
  Breakcore, Drum & Bass, Rock atau Electronic. Strength/Chaos/Humanize/Swing
  mengendalikan pengembangan; strength nol menjaga skeleton. Energy dan drum
  activity section mengendalikan probabilitas/velocity tambahan di range aktual.

Burst kick berasal dari pulse yang benar-benar terdeteksi. Raw count tidak
ditimpa; count correction 1–32 adalah override eksplisit. Grid tersedia 1/16,
1/32, 1/16 triplet dan sextuplet. Collision ditampilkan sebagai warning dan
hit tetap tersedia. Lane/span/bar locks melindungi hit dan rests saat koreksi
serta transformasi. Bar mengikuti meter source, termasuk 7/8. Section yang
terkunci melindungi range overlap saat generation/detection merge.

Pilih MIDI track dengan drum VST dan sesuaikan mapping key (default Kick 36,
Snare 38, Hat 42). Live VST audition mengirim pada input channel 1, sesuai host
saat ini; gunakan drum plugin/setting yang menerima channel tersebut. Ekspor
MIDI track role `drums` menggunakan channel 10. Apply membuat track MIDI baru
sebagai satu Undo; original audio/evidence/MIDI tetap ada. Proteksi capture
berlaku pada interpretasi/regeneration; edit piano roll MIDI merupakan alur
terpisah dari lane locks pada capture.

## Source, cancel dan save

Sebelum Generate/Preview/Apply, worker membaca ulang window WAV dan memeriksa
fingerprint PCM. Perubahan source, tempo, calibration, controls atau locks
membuat hasil stale. Stop/Pause membatalkan preview yang masih dalam verifikasi;
hasil worker lama tidak dapat memulai audition kembali. Swap/stop audition
mempertahankan checkpoint transport dan state/UUID/FX instrumen asli.

Setelah source ditrim/dipindah, capture yang mempunyai koreksi/lock mungkin perlu
di-refresh. **Reset interpreted edits / lane locks** adalah tindakan eksplisit
satu Undo: hanya override dan lock lokal yang dibersihkan, raw evidence/WAV
tetap utuh. Unlock take/clip/section dahulu jika bagian itu dilindungi. Kemudian
Detect kembali. Save As merebase signature capture yang current sambil menjaga
audio fingerprint; capture stale tetap stale.

Window capture maksimum dua menit, 8192 hits, 32768 langkah grid, mono/stereo
WAV 8–192 kHz, dengan pembacaan bounded/cancellable. Hasil sintetik dan native
VST membuktikan jalur DSP/data, belum membuktikan pengenalan seluruh variasi
suara manusia, ruangan dan microphone. Classifier adalah fondasi kalibrasi
eksperimental; polyphonic drum separation, sample-chop map dan pengujian corpus
voice luas masih lanjutan. AUDIO-001 tetap ditunda sesuai permintaan pengguna.

## Verifikasi 0.10.0

524 tes rutin dan Clippy seluruh target/feature lulus. Dua tes native Dexed
memakai PCM aktual: humming → YIN → Bass, dan cue percussion → calibration →
Rhythm MIDI/channel 10. Keduanya memverifikasi audition, preset/FX/UUID,
float cache, WAV audible dan sumber yang tetap utuh. Delapan tes UI serta
sembilan tes aplikasi mencakup stale/Unknown/locks/Undo, fresh WAV fingerprint,
Stop/Pause saat verifikasi dan portable Save As. Screenshot native diperiksa
pada 1280×720 dan 1440×900 dengan fixture offline, tanpa membuka audio stream.

Executable paket `dist/DAW.exe` juga lulus probe dan smoke audio Dexed offline:
48128 frame, peak 0.132158 dan preset state round-trip berhasil. Hash binary
paket identik dengan release build 0.10.0.

## Pembaruan detector 0.11.0

Detector Idea dan Rhythm memakai versi 2. Pemilihan kanal memakai energy AC
setelah menghitung offset DC; stereo berlawanan polaritas tidak menghapus take
pelan. Rhythm menghapus DC sebelum onset/FFT dan memakai resampling sinc dengan
anti-alias filter agar frekuensi tinggi serta aksen lebih konsisten lintas rate.

Evidence lama, koreksi dan lock tetap tersimpan. Untuk generation baru, Analyze
ulang sumbernya; kalibrasi Kick/Snare/Hat lama juga harus direkam ulang empat
contoh per kelas. Template lama tidak dibandingkan diam-diam dengan feature v2.
Koreksi berdasarkan indeks lama tidak otomatis dipindahkan ke hasil detector
baru yang mempunyai jumlah/urutan hit berbeda.

Uji sintetik mencakup gain pelan, noise, DC, polaritas, sample rate, timing,
classification, aksen dan penolakan alias saat resampling. Uji ini menutup
masalah preprocessing tersebut; validasi corpus voice/mic luas dan pemisahan
drum polifonik masih belum selesai.
