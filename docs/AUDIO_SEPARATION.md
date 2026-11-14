# Pemisahan audio di DAW dan Google Colab

Noctave 0.22.0 menambahkan **File → Separate audio…**. Fitur ini memisahkan
audio menjadi track stereo; konversi MIDI tetap merupakan proses terpisah.
Piano, flute, strings, dan vokal memakai model serta metode yang sama dengan
eksperimen Ruu sebelumnya. Ini prediksi sumber, bukan jaminan stem sepenuhnya
bebas kebocoran. Remaining audio menyimpan sisa rekaman dan selisih prediksi;
track tersebut bukan instrumen kelima yang teridentifikasi.

Mulai 0.25.0, opsi **Separate stereo positions** dapat memperinci kategori
yang sama menjadi dua kelompok posisi, misalnya dua flute yang memiliki
posisi stereo berbeda. Batasnya lima jalur perkiraan instrumen secara total,
di luar salinan original dan Remaining audio. Lima adalah batas maksimum;
engine tidak memaksa hasil menjadi lima jalur.

![Panel pemisahan audio dengan opsi posisi stereo](assets/separation-stereo.png)

## Dari DAW

1. Buka **File → Separate audio…**.
2. Pilih klip audio yang sudah ada, atau **Choose audio…** untuk WAV, MP3,
   FLAC, OGG, atau M4A. Untuk klip, hanya bagian yang terlihat diproses,
   termasuk source offset serta panjang berdasarkan tempo proyek.
3. Pilih satu sampai empat kategori sumber. Aktifkan **Separate stereo positions**
   bila ingin mencari kelompok posisi dalam kategori yang sama, lalu
   **Separate audio**.
4. Proses berjalan di latar belakang. Persentase menunjukkan tahapan penyiapan
   dan bagian analisis yang sudah selesai. Tidak ada hitungan waktu palsu.
   Panel boleh ditutup; status pekerjaan tetap dapat dibuka kembali.
5. Setelah selesai, pilih **Add stems to project**. File disalin ke aset proyek,
   semua stem sejajar, dan perubahan dapat di-Undo sekali. Salinan original baru
   selalu dimute. Untuk sumber dari klip, **Mute source track** adalah pilihan
   eksplisit; ini memute seluruh track sumber dan Undo mengembalikannya.

**Cancel** mempertahankan bagian analisis yang sudah selesai. **Resume separation**
melanjutkan pekerjaan pada sesi yang sama bila sumber dan pengaturan belum berubah.
Jika aplikasi sudah ditutup, hasil dan checkpoint tetap ada di `separation-jobs`;
checkpoint juga dapat dilanjutkan melalui CLI yang didokumentasikan di
[engine pemisah](../scripts/separation/README.md). Membuka proyek lain membatalkan
pekerjaan lama; hasilnya tidak otomatis dimasukkan ke proyek baru.

Start/Resume/Import/Apply tidak tersedia saat recording atau export. Cancellation
tetap tersedia. Input, MIDI, track lain dan proyek tidak diganti ketika analisis
selesai; penambahan stem memerlukan tindakan Add stems dari pengguna.

## Penyiapan lokal

Pada komputer ini runtime sudah disiapkan di `dist/separator-runtime`. Untuk
pemasangan baru, Start pertama menyiapkan environment terisolasi dan mengunduh
model sekitar **1,37 GB**, selain paket inference. Internet diperlukan untuk
penyiapan pertama, bukan untuk mengirim audio. Python 3.11 atau 3.12 diperlukan
bila runtime belum ada. Python sistem dan konfigurasi perangkat audio tidak diubah.

CPU adalah penyiapan lokal default. Penyiapan CUDA untuk GPU NVIDIA yang kompatibel
dapat dilakukan dengan `scripts/separation/setup.ps1 -Device cuda`; engine memakai
GPU bila runtime tersebut mendukungnya. Colab menyediakan jalur GPU alternatif.
Uji model dan proses aplikasi dilakukan pada CPU; GPU Colab belum diuji langsung
pada perangkat keras dalam pengerjaan ini.

Audio hingga 30 menit didukung. Input non-44,1 kHz diubah ke sample grid model
44,1 kHz; mono diduplikasi menjadi stereo. Kanal stereo, timing serta gain
rekaman dipertahankan sepanjang grid tersebut, tanpa normalisasi tiap stem.

## Dari Google Colab

Gunakan [Noctave_Audio_Separation_Colab.ipynb](../notebooks/Noctave_Audio_Separation_Colab.ipynb)
dan [panduan Colab](../notebooks/README.md). Notebook mandiri menggunakan source
engine, model dan checksum yang sama; tidak memerlukan checkout repository.

1. Upload notebook ke Google Colab, pilih GPU, lalu jalankan sel berurutan.
2. Pilih audio dan kategori sumber. Drive bersifat opsional untuk menjaga cache
   serta checkpoint ketika runtime berganti atau terputus.
3. Unduh ZIP hasil.
4. Di DAW, buka **Separate audio → Import Colab results…**, pilih ZIP, tunggu
   pemeriksaan hasil, lalu **Add stems to project**. Manifest JSON beserta WAV
   yang sudah diekstrak juga dapat dipilih.

Menjalankan notebook di Colab mengirim audio yang dipilih ke runtime Google.
Pemisahan lokal DAW tidak mengunggah audio. ZIP hasil tidak menyertakan bobot
model atau checkpoint besar. Import memeriksa nama file, ukuran, checksum,
panjang/sample rate serta penjumlahan stem sebelum mengubah proyek.

## Kelompok posisi stereo

Tahap ini berjalan setelah model memisahkan kategori instrumen. Engine mengukur
perbandingan amplitudo dan koherensi kanal kiri/kanan dalam potongan frekuensi
dan waktu, mencari dua puncak posisi yang stabil, lalu memeriksa apakah keduanya
memiliki dukungan waktu bersamaan. Satu pemain yang hanya berpindah pan secara
bergantian tidak cukup untuk menghasilkan dua kelompok.

Masker frekuensi/waktu mengalikan kedua kanal kompleks asli. Hasil mempertahankan
fase, panjang dan posisi stereo, tanpa repan atau normalisasi. Pan pada nama
hasil merupakan estimasi koordinat amplitudo stereo, bukan sudut akustik.
Fader pan track impor tetap di tengah karena posisi sudah tersimpan dalam WAV.
Confidence adalah skor bukti heuristik, bukan probabilitas identitas pemain.

Dasarnya terinspirasi pengelompokan spasial pada
[DUET, Yilmaz dan Rickard](https://www.ee.columbia.edu/~dpwe/papers/YilR02-bsstfm.pdf)
dan [ADRESS, Barry, Lawlor dan Coyle](https://mural.maynoothuniversity.ie/id/eprint/8829/).
Implementasi ini memakai aturan konservatif untuk musik; tidak mengklaim
memulihkan setiap instrumen dalam campuran. Dua posisi tidak membuktikan dua
pemain. Sumber mono, pan yang terlalu dekat, unison identik, reverb lebar atau
bukti yang lemah dipertahankan sebagai satu kategori. Bagian ambigu dari kategori
yang berhasil dibagi masuk ke Remaining audio, sehingga penjumlahan semua stem
tetap mengikuti sumber asli.

Laporan `report.json` mencatat histogram posisi, dukungan waktu, alasan pembagian
atau penolakan, parameter algoritme, checksum kode serta jumlah jalur. Checkpoint
mengikat opsi dan versi analisis; Resume memakai pengaturan pekerjaan semula.
Notebook Colab menyertakan source spatial yang sama. Paket hasil stereo memakai
manifest schema 2; impor tetap menerima hasil schema 1 lama. MIDI tetap dibuat
melalui proses Convert audio to MIDI terpisah.
