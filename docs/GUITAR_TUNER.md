# Guitar Tuner — direct tuning

Versi 0.10.4 menambahkan tuner monofonik langsung dari input fisik gitar.
Tekan **Tuner** di toolbar atau **View → Guitar tuner**. Audio engine harus
aktif, tetapi transport boleh Stop, track tidak perlu armed, dan monitoring
boleh mati. Tuner tidak mulai merekam atau mengubah rack efek.

## Cara memakai

1. Pilih **Input 1** atau **Input 2** sesuai kanal gitar yang dipetakan di Audio.
   Label di bawah Source menampilkan nama kanal driver yang sebenarnya.
2. Pilih tuning: **Standard E**, **Drop D**, **D Standard**, **Drop C**, **Open D**,
   **Open G**, **DADGAD**, **7 String B**, **8 String F#**, atau **Chromatic**.
3. Pilih **Auto string** atau klik not senar yang ingin dituning. Chromatic
   mengikuti not terdekat tanpa target senar tetap.
4. Petik satu senar, redam senar lain, dan tunggu serangan awal mereda.
   Tampilan menunjukkan not beserta oktav, Hz aktual, dan deviasi cent terhadap
   target. Nilai negatif berarti nada terlalu rendah; positif terlalu tinggi.
   Jarum hijau berada dalam ±2 cent. Angka cent tetap menunjukkan deviasi penuh
   meskipun jarum berhenti di tepi skala ±50.
5. **A4** biasanya 440 Hz. Kalibrasi tersedia 400–480 Hz, dengan tombol reset
   **440**. Menutup panel menghentikan analisis tuner.

Ketika memilih target manual, nada satu oktav berbeda tetap ditampilkan sebagai
perbedaan oktav, bukan dianggap sudah tepat. Auto string memilih target terdekat
berdasarkan tinggi nada dan oktav aktual.

Tampilan native pada ukuran laptop, memakai fixture E2 sintetis yang diukur
oleh detector sebenarnya:

![Native Guitar Tuner, synthetic E2 fixture](design/native-tuner-v0104.png)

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

Source dan A4 disimpan lokal di `tuner-settings.json`, di folder runtime DAW.
Tuner selalu mulai nonaktif saat aplikasi dibuka. Preferensi ini terpisah dari
proyek: membuka, mengkalibrasi, atau menutup tuner tidak mengubah audio routing,
arming, transport, Undo, cache, atau efek. Kasus pemisahan kanal DS-ORCA tetap
ditracking terpisah di [status implementasi](IMPLEMENTATION_STATUS.md).

## Ketepatan dan batas pengukuran

Estimator memakai squared difference/cumulative normalization dari penelitian
[YIN oleh de Cheveigné dan Kawahara](https://doi.org/10.1121/1.1458024), dengan
perbandingan residual pada lag pecahan dan refinement period untuk menghindari
salah oktav akibat pembulatan sampel. Implementasi ini ditulis untuk tuner DAW;
bukan salinan kode/library peneliti. Rentang analisis 35–1400 Hz mencakup senar
rendah gitar 8 string dan nada fretted gitar biasa.

Window analisis 128 ms dan pembaruan 16 ms; tiga estimasi stabil diperlukan
sebelum menampilkan nada. First lock pada fixture terjadi sekitar 160 ms,
ditambah buffer/penjadwalan perangkat. Ini respons tampilan tuner, bukan delay
audio. Pengujian nada sintetis stabil pada 44,1/48/96 kHz menguji error di bawah
0,5 cent, termasuk detuning kecil, harmonik kedua lebih kuat, decay, noise/hum
di bawah nada, serta batas chunk capture.

Angka tersebut berlaku untuk fixture uji, bukan jaminan setiap petikan fisik.
Serangan petikan, vibrato, inharmonisitas senar, clipping, noise dominan, dan
akurasi clock interface memengaruhi hasil. Bar confidence mengukur periodicity;
bukan probabilitas nada pasti benar. Tuner monofonik tidak memisahkan chord dan
tidak selalu bisa membedakan hum murni dari nada yang periodik. Gunakan satu
senar pada satu waktu; sumber WAV tetap utuh.
