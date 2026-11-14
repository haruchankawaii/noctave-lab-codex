# Harmony Fusion dan Noctave Harmony

Buka **Harmony** dari toolbar Arrange/Ideas atau tab editor bawah. Semua proses
komposisi berjalan native di worker Rust. Kandidat adalah preview sementara;
WAV asli, MIDI lama dan timeline tidak berubah sebelum Apply.

## Tiga alur

- **Discover harmony** memakai interpreted notes layer Idea yang sudah dianalisis
  dan masih current. Not diselaraskan menurut clip start + beat lokal. Bass,
  melody dan pitched rhythm guitar mempunyai bobot peran berbeda; pitch bass
  atau melody tidak otomatis dianggap sebagai root akor. Engine membandingkan
  24 tonal center major/minor dan memberikan tiga alternatif key/progresi.
- **Generate harmony** membuat tiga progresi dari key/mode manual, genre, mood,
  complexity, creativity, chord span dan seed yang dipilih. Proyek kosong dapat
  menghasilkan MIDI; audio asli yang belum dianalisis tidak menjadi pitch
  evidence buatan. Profil original mencakup modern metal, djent, shoegaze,
  post rock, J-rock, pop dan Japanese math rock.
- **Follow existing harmony** mengikuti label akor pada harmony lane dalam
  range terpilih. Nama yang didukung mencakup major/minor, diminished, power,
  6/7/maj7/m7, sus2/sus4, add9/maj9/m9 serta slash inversion dari chord tone.
  Label yang tidak dipahami atau range yang mempunyai gap menghasilkan pesan
  koreksi; aplikasi tidak menggantikannya dengan C major secara diam-diam.

Key fit/compatibility adalah ranking heuristik berbasis durasi, periodicity
detector, chord-tone fit, peran sumber dan aturan genre/voice leading. Nilai
tersebut bukan probabilitas bahwa key/akor pasti benar. Beberapa interpretasi
dapat cocok dengan pitch yang sama; dengarkan dan koreksi sebelum Apply.

## Mode manual dan Japanese math rock

Pilihan mode mencakup **Major**, **Minor** (natural minor), **Dorian**,
**Mixolydian** dan **Lydian**. Memilih mode mematikan Automatic key dan memakai
tonic yang dipilih. Discover otomatis tetap membandingkan 24 key major/minor;
kesamaan pitch class saja tidak menentukan pusat modal sebuah lagu.

Dorian memiliki minor third dan major sixth; Mixolydian memiliki major third
dan minor seventh; Lydian memiliki raised fourth. Triad/seventh diatonik dibentuk
dari derajat scale sebenarnya. Contoh dalam C: tonic Dorian adalah Cm/Cm7,
tonic Mixolydian C/C7, sedangkan F# diminished adalah #iv dalam C Lydian.
Soft/Strong section ending memakai seventh/triad tonic tersebut. Open memakai
seventh pada fifth degree dalam tiga mode baru, sehingga Gm7 berlaku untuk C
Dorian/Mixolydian dan Gmaj7 untuk C Lydian. Perilaku ending major/minor lama
tetap dipertahankan.

Genre **Japanese math rock** mengambil cabang graph Japanese Math Rock yang
sudah dipakai Chord Map: extended chords, nada bersama dan perpindahan suara
yang dekat. Seed memilih jalur melalui hubungan yang tersedia; creativity
mempengaruhi pilihan cabang. Hasil ini merupakan generator harmoni dengan
acuan pendekatan Ichika Nito, bukan transkripsi riff atau model permainan
sang gitaris. Bass memberi anchor dan chord-tone connections; starter drums
tetap pola dasar. Tapping, susunan meter, melodi gitar dan produksi tidak
dihasilkan oleh pilihan genre ini.
Mood tidak memberi bias pada profil graph Japanese math rock; kontrol ini
berlaku pada enam profil genre lainnya. Complexity mengatur pilihan seventh
awal, sementara kreativitas mulai membuka parallel colors pada 25%, semua root
pada 50%, dan applied dominants pada 75%; pilihan extension tetap mengikuti
kosakata graph. Surprise berarti pilihan melalui hubungan yang dijelaskan,
bukan perpindahan root acak tanpa konteks.

Dasar mode: [Open Music Theory — Diatonic Modes](https://viva.pressbooks.pub/openmusictheory/chapter/diatonic-modes/)
dan [Modal Schemas](https://viva.pressbooks.pub/openmusictheory/chapter/modal-schemas/).
Rujukan Ichika dan penjelasan interpretasi algoritma tersedia di
[Chord Map](CHORD_MAP.md).

## Sumber, section dan seed

**Use all pitched Idea audio in range** memilih take Idea yang overlap dengan
range. Audio memerlukan evidence current; **Analyze all pitched layers**
menganalisis take yang dipilih pada worker sebagai satu Undo. Take fresh tidak
dianalisis ulang dan take locked tetap memakai hasil tersimpan. Take stale yang
locked perlu di-unlock/re-analysis. Drum/beatbox belum menjadi pitch evidence.

Normal MIDI dapat dipilih sebagai referensi secara eksplisit, termasuk clip
yang ditrim. Audio track biasa perlu disalin/diimpor ke layer Idea dahulu.
Not velocity nol adalah rest, sehingga tidak dipakai untuk menebak key/akor.

Pilih **Custom range** atau section yang sudah dibuat. Section memakai start
dan panjang sebenarnya, termasuk meter seperti 7/8. Seed tersimpan sebagai
integer 64-bit; input dan seed yang sama menghasilkan output musikal yang sama.
**New seed** membuat variasi berikutnya. Koreksi manual disimpan dalam output
chord/MIDI saat Apply; koreksi tersebut bukan hasil yang direproduksi seed saja.

## Review, audition dan Apply

1. Periksa tiga kartu alternatif, Roman numeral, penjelasan dan compatibility
   setiap layer. Voicing roll menggambar pitch dan timing MIDI hasil engine.
2. Koreksi root/quality tiap akor atau transpose kandidat. Perubahan ini tetap
   berada dalam preview dan tidak menambah Undo proyek.
3. Pilih Noctave Synth atau VST3 pada MIDI track sebagai **Audition instrument**, lalu **Preview
   chords**. Hanya track audition terdengar; instance/state/efek instrumen lain
   tetap dipertahankan. Preview berhenti melalui sample-clock worker dan kembali
   ke posisi/checkpoint sebelumnya.
4. **Apply as new MIDI alternative** mengisi harmony lane dalam range terpilih
   dan membuat MIDI baru yang dapat diedit. **Include accompaniment** juga
   membuat alternatif interpreted parts yang source-linked. MIDI lama dan WAV
   tetap utuh; bandingkan/mute layer alternatif lama sesuai kebutuhan.

Apply membutuhkan kandidat current. Mengubah sumber, not/lock, tempo, section,
chord context atau parameter generator membuat preview stale dan perlu
generation ulang. Job yang dibatalkan/terlambat tidak menimpa hasil baru.
Apply dan analisis stack masing-masing menjadi satu transaksi Undo.

## Chord lock dan partial regeneration

Klik kanan chord pada harmony lane dan pilih **Lock chord**. Chord locked tidak
dapat dipindah, ditrim, diganti nama atau dihapus sebelum **Unlock chord**.
Generation dalam range tertentu mempertahankan ID, timing, label dan voicing
chord locked, termasuk akor yang overlap batas range. Bagian akor unlocked di
luar range dipertahankan; straddling chord dipisah secara aman.

Generated chord menyimpan root/quality, voicing MIDI, Roman numeral, explanation
dan seed. Mengganti label dengan teks manual membersihkan metadata typed agar
tidak menyatakan voicing lama masih valid. Proyek lama tetap memuat annotation
manual dengan default unlocked dan generator controls default.

## Batas tahap ini

Analisis audio Idea tetap monofonik per layer. Polyphonic guitar/strum recognition
dan deteksi pusat modal otomatis merupakan tahap lanjutan. Rhythm Capture
terkalibrasi, generator Bass harmony-aware dan metadata energy/tension section
tersedia di panel masing-masing; pengaruh langsung seluruh metadata pada
generator Harmony masih lanjutan. Noctave Synth dan VST3 menyediakan suara
pitched; Noctave Drums ditujukan untuk drum MIDI. Apply tanpa instrumen tetap
membuat MIDI yang dapat dipasangi instrumen kemudian.
