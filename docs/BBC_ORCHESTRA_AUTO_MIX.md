# Cahaya Pertama — BBC Orchestra dan uji Auto Mix

Pada 17 Oktober 2026, komposisi orisinal **First Light / Cahaya Pertama**
dirender memakai BBC Symphony Orchestra Discover yang terpasang, lalu diuji
dengan mesin Auto Mix DAW yang sebenarnya. Paket lokal ada di
`dist/experiments/bbc-orchestra-auto-mix`. Ini studi komposisi dan mixing;
belum merupakan fitur pembuat orkestra otomatis di antarmuka DAW.

## Musik dan sumber suara

Partitur berisi 637 nada, 32 bar, 4/4, D minor, 112 BPM. Badan musik sepanjang
68,571 detik memiliki empat frase, mulai 0:00, 0:17,14, 0:34,29 dan 0:51,43.
Tujuh bagian: Violins I, Violins II, Violas, Celli, Basses, Flutes a3 dan Horns a4.
MIDI ditulis langsung; tidak memakai audio atau hasil transkripsi Ruu.

Setiap bagian memakai state dari NKS vendor yang sudah terpasang, kemudian
disimpan sebagai state native VST3. Render berjalan bergantian, maksimal satu
BBC aktif. Cache float stereo 48 kHz menyimpan suara BBC sebelum mixer,
sedangkan MIDI dan state plugin tetap tersedia untuk diedit. Tidak ada Synth
pengganti. Sampel, NKS, dan plugin vendor tidak disertakan dalam repository.

Preset memakai artikulasi Long. Expression dan Dynamics teramati pada 1,0;
tidak ada automation dinamika kontinu atau keyswitch tambahan. Perubahan
velocity, panjang frase, jeda dan kepadatan ada di partitur, tetapi crescendo
di dalam satu nada panjang dan attack cello terpendek sekitar 214 ms tetap
terbatas oleh artikulasi ini.

Level awal dipilih sebelum Auto Mix, karena patch horn lebih keras daripada
violin utama pada fader seragam. Gain linear awal: violin I 0,60; violin II
0,45; viola 0,40; cello 0,42; bass 0,30; flute 0,70; horn 0,14; Master 0,50.
Posisi panggung dari partitur dipertahankan. Ini penataan musikal awal,
**bukan koreksi yang dihasilkan Auto Mix**. Receipt `initial-balance.json`
memisahkannya dari koreksi otomatis.

## Hasil uji yang sebenarnya

Semua kandidat memakai tujuh cache BBC yang sama, MIDI yang sama dan rentang
analisis 0–128 beat. Empat section diukur, dengan energy hint default 0,5.
Helper memanggil `auto_mix::generate_cancellable` dan
`auto_mix::apply_candidate`, kemudian menyimpan proyek dan mengekspor audio.
Hash input diperiksa sebelum apply dan setelah seluruh pekerjaan selesai.

- **Natural:** enam EQ bell sekitar −1,4 dB, Q 0,8, pada pendamping; melodi
  violin I tidak diubah. Violin II/flute dipotong di 1.900 Hz, viola/cello/horn
  di 780 Hz, bass di 315 Hz.
- **Punchy dan Wide:** enam EQ yang sama pada −2 dB. Tidak ada tambahan
  kompresi atau panning yang memenuhi syarat pada sumber dan posisi ini.
  Kedua WAV **identik byte demi byte**, walaupun sasaran penilaian setiap
  gaya membuat skor heuristiknya berbeda.
- Natural dijadikan hasil awal karena koreksinya lebih kecil. Ini pilihan
  konservatif, bukan bukti bahwa nilainya paling enak didengar.

SoundFile/NumPy dan FFmpeg mengukur **file float hasil ekspor**, tanpa memakai
ulang skor DAW. Original terukur −30,00 LUFS / −12,39 dBTP; Natural
−30,44 LUFS / −12,72 dBTP; Punchy/Wide −30,61 LUFS / −12,86 dBTP. Semua
finite, berbunyi dan tidak memiliki sampel di luar full scale. Crest Natural
berubah hanya sekitar +0,089 dB dari original. Korelasi stereo turun sedikit
dari 0,143 menjadi 0,132; jumlah pasangan overlap tetap 20. Hasil ini tidak
menunjukkan bahwa masking sudah selesai atau stereo membaik.

Ekspor penuh berdurasi 72,571 detik: badan 68,571 detik, release cache dua
detik, lalu tail ekspor dua detik. Analisis native mengukur badan musik;
pengukuran file independen mencakup seluruh ekspor. Karena itu RMS/crest
kedua laporan dapat sedikit berbeda.

File `original.wav`, `natural.wav`, `punchy.wav`, `wide.wav` dan versi float
tetap merupakan premaster asli. `listen-original.wav` dan
`listen-natural.wav` adalah salinan dengar dengan **gain linear tetap per
file** menuju −20 LUFS: +10,00 dB dan +10,44 dB. Hasilnya −20,00/−19,99 LUFS,
dengan true peak −2,39/−2,28 dBTP. Tidak ada limiter, kompresi atau EQ tambahan;
penguatan ini tidak diterapkan pada proyek dan tidak diklaim sebagai Auto Mix.

## Membuka hasil

Jalankan **Open Natural.cmd** di folder paket untuk hasil yang disarankan,
atau Open Original/Punchy/Wide untuk perbandingan. Tujuh MIDI editable dan
audio Freeze tersedia di setiap proyek. Gunakan Draft untuk mengekspor
sumber Freeze yang sama. Edit MIDI akan membuat cache bagian terkait tidak
berlaku dan memerlukan render ulang.

Semua proyek berbagi tujuh berkas cache yang telah diperiksa hash dan
validitasnya setelah pemindahan. MIDI terpisah dan gabungan, score JSON,
panduan pendengar, laporan render BBC, koreksi Auto Mix, pengukuran independen,
serta receipt pengiriman tersedia di paket.

Ini uji render offline. Tidak membuka perangkat audio atau membuktikan
stabilitas beberapa BBC live sekaligus. [AUDIO-002](issues/AUDIO-002_BBC_MULTI_INSTANCE.md)
tetap terbuka dan ditunda. [MIDI-001](issues/MIDI-001_AUDIO_TO_MIDI_ACCURACY.md)
juga tetap ditunda; komposisi ini tidak menguji ketelitian transkripsi.

## Reproduksi

Composer membutuhkan Python 3.10+ dan `mido`. Pengukuran membutuhkan NumPy,
SoundFile, serta FFmpeg di PATH atau `imageio-ffmpeg`. Pakai lingkungan Python
terisolasi yang sesuai; alat ini tidak mengunduh model atau sample library.
Setiap folder output harus baru agar hasil lama tetap utuh.

```powershell
python scripts/demo/compose_first_light.py .validation/new-orchestra-score
python scripts/demo/validate_first_light.py .validation/new-orchestra-score
. .\scripts\asio-build-env.ps1
cargo build --release --offline --features ui-screenshot --example bbc_orchestra_render --example orchestra_auto_mix
$bbcModule = 'C:\Program Files\Common Files\VST3\BBC Symphony Orchestra (64 Bit).vst3'
$bbcNks = 'C:\path\to\Spitfire Audio - BBC Symphony Orchestra\NKS'
& .\target\release\examples\bbc_orchestra_render.exe $bbcModule $bbcNks .validation/new-orchestra-score/score.json .validation/new-bbc-source
& .\target\release\examples\orchestra_auto_mix.exe .validation/new-bbc-source/arrangement.noctave.json .validation/new-orchestra-mixes
python scripts/orchestra_auto_mix_measure.py .validation/new-orchestra-mixes
& .\target\release\examples\orchestra_auto_mix.exe --verify .validation/new-orchestra-mixes/natural.noctave
```

BBC harus sudah terpasang dan dapat mengakses library sampelnya. Render pertama
dalam sandbox yang membatasi akses library menghasilkan silence dan ditolak;
binary yang sama dengan akses library yang diizinkan menghasilkan audio valid.
Tidak ada preset yang diedit untuk mengatasi kasus itu.

Validator MIDI memeriksa 637 nada hingga round-trip delapan file MIDI, pitch,
timing, velocity, note-off dan endpoint. Dua keluaran composer identik dan
overwrite ditolak tanpa mengubah berkas lama. Delapan tes helper Rust dan
Clippy `-D warnings` lulus. Empat proyek pengiriman dibuka ulang melalui
validator native; cache persisten tetap valid. Tes ini memeriksa integritas
dan perilaku alat, bukan penilaian subjektif atau kemampuan pemain orkestra.
