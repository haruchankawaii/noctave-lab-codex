# Guitar & Bass Tuner

Tuner membaca satu senar dari input fisik gitar atau bas. Buka
**View → Guitar & Bass Tuner** lalu centang **Enable Tuner** saat audio engine
aktif. Tuner dapat digunakan saat transport berhenti.

## Cara memakai

1. Pilih **Input 1** atau **Input 2** sesuai kanal instrumen yang dipetakan di Audio.
2. Pilih preset instrumen dari daftar berikut.

   | Instrumen | Tuning |
   | --- | --- |
   | Gitar 6 senar | E Standard, Drop D, Drop C#, Drop C, Drop B, Drop A |
   | Gitar 7 senar | B Standard, Drop A, Drop G#, Drop G, Drop F# |
   | Bas 4 senar | E Standard, Drop D, Drop C |
   | Bas 5 senar | B Standard, Drop A, Drop G, Drop F# |

3. Pilih **Auto** atau klik nomor senar untuk mengunci target. **Chromatic**
   mengikuti not terdekat pada skala kromatis.
4. Petik satu senar, redam senar lain, dan tunggu serangan awal mereda.
   Tampilan menunjukkan not beserta oktav, Hz aktual, dan deviasi cent terhadap
   target. Nilai negatif berarti nada terlalu rendah, sedangkan nilai positif
   berarti terlalu tinggi. Penanda hijau berarti deviasi kurang dari 5 cent.
   Angka cent tetap menunjukkan deviasi penuh
   meskipun jarum berhenti di tepi skala ±50.
5. **A4** biasanya 440 Hz. Kalibrasi tersedia dari 400 sampai 480 Hz.
   Menutup panel menghentikan analisis tuner.

Ketika memilih target manual, nada satu oktav berbeda tetap ditampilkan sebagai
perbedaan oktav, bukan dianggap sudah tepat. Auto string memilih target terdekat
berdasarkan tinggi nada dan oktav aktual.

Tangga nada standar dan not dasar preset mengikuti rujukan pabrikan.
[Gitar 7 senar Ibanez](https://www.ibanez.com/usa/products/detail/icms721_1p_01.html) · [Bas 5 senar Ibanez](https://www.hoshinogakki.co.jp/pdf/ibanez/products/EB/sr505e_1p_01.pdf) · [Panduan drop tuning Fender](https://www.fender.com/articles/setup/alternate-guitar-tuning)

## Jalur sinyal dan status

Tuner membaca kanal yang dipetakan **sebelum** gain/input noise processing,
Guitar Denoise, Pitch Shift, distorsi, fuzz, dan efek track/master. Pengukuran
tetap membaca nada asli senar meskipun efek menaikkan atau menurunkan nadanya.
Analisis berjalan di worker terpisah, tidak menambahkan delay ke suara gitar.
Callback capture hanya menyalin sampel ke antrean terbatas tanpa lock/alokasi.

Nada dan jarum kosong saat sinyal senyap, belum stabil, input terputus,
Source/A4 berubah, atau data analisis tertinggal. Recovery capture memulai
window baru agar pembacaan sebelum gangguan tidak muncul kembali. Input 2
yang tidak tersedia tidak digantikan dengan Input 1.

Source, preset, dan A4 disimpan lokal di `tuner-settings.json`, di folder runtime DAW.
Tuner selalu mulai nonaktif saat aplikasi dibuka. Preferensi ini terpisah dari
proyek: membuka, mengkalibrasi, atau menutup tuner tidak mengubah audio routing,
arming, transport, Undo, cache, atau efek. Kasus pemisahan kanal DS-ORCA tetap
ditracking terpisah di [status implementasi](IMPLEMENTATION_STATUS.md).

## Ketepatan dan batas pengukuran

Estimator memakai squared difference/cumulative normalization dari penelitian
[YIN oleh de Cheveigné dan Kawahara](https://doi.org/10.1121/1.1458024), dengan
perbandingan residual pada lag pecahan dan refinement period untuk menghindari
salah oktav akibat pembulatan sampel. Rentang analisis 20–1400 Hz mencakup B0
standar pada bas 5 senar dan F#0 pada preset terendah.

Window analisis 128 ms dan pembaruan berlangsung setiap 16 ms. Tiga estimasi
stabil diperlukan sebelum menampilkan nada. Pengujian sintetis pada 44,1, 48,
dan 96 kHz mencakup penyimpangan nada, decay, harmonik kuat, dan senar bas rendah.

Angka tersebut berlaku untuk fixture uji, bukan jaminan setiap petikan fisik.
Serangan petikan, vibrato, inharmonisitas senar, clipping, noise dominan, dan
akurasi clock interface memengaruhi hasil. Bar confidence mengukur periodicity;
bukan probabilitas nada pasti benar. Tuner monofonik tidak memisahkan chord dan
tidak selalu bisa membedakan hum murni dari nada yang periodik. Gunakan satu
senar pada satu waktu; sumber WAV tetap utuh.
