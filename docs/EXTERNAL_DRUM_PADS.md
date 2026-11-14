# MT-PowerDrumKit: satu kit, seluruh pad

Versi 0.20.0 memakai **satu instance MT-PowerDrumKit pada track drum induk**.
Kick, Snare, hi-hat, tom dan cymbal adalah pad yang mengirim MIDI ke kit yang
sama. Sublane menyimpan pola MIDI tiap suara tanpa memuat plugin atau sample
library lain. Menekan pad tidak menambah track atau memuat instance MT baru.
Plugin dan sample vendor tetap berasal dari instalasi pengguna dan tidak
dibundel; file `.pdkmap` serta mapping internal MT tidak diubah.

## Mulai bermain

1. Pilih track MIDI dengan MT-PowerDrumKit dan buka **Instrument**.
2. Tekan **Create drum MIDI lanes**. Layout berisi 17 suara default dan pitch
   tambahan yang dipakai MIDI sumber. Sublane ini berbagi satu instrumen.
3. Tekan **Open MT kit**. Pada MT free, tekan **SKIP** pada layar donasi sekali
   untuk instance kit tersebut. Setelah itu semua pad memakai kit aktif yang
   sama. Membuka ulang project atau mengganti/reload instrumen dapat membuat
   instance baru yang memerlukan SKIP lagi.
4. Tekan pad untuk audition. Pilih pad lalu **Edit MIDI lane** untuk mengedit
   pola suaranya pada satu baris, tanpa memilih tuts di piano roll penuh.
   Untuk efek satu suara, pilih sublane lalu buka **Effects → + Add effect**.
   Kick, Snare dan suara factory yang dikenal mendapat output sendiri secara
   otomatis. Efek sublane diproses sebelum seluruh output dijumlahkan ke root.
5. Arm track induk untuk menerima seluruh suara dari MIDI input. Arm satu
   sublane untuk merekam suara itu saja; arming induk dan sublane yang sama
   dideduplikasi sehingga pukulan tidak dimainkan atau direkam dua kali.

Track induk menyatukan seluruh kit; daftar sublane dapat dibuka di bawahnya.
Sublane yang dipilih menampilkan satu suara dengan grid waktu, velocity dan
durasi not. Editor ini tetap mengedit MIDI biasa yang tersimpan pada project.
Not hasil edit lama di luar pitch lane tetap disimpan; playback lane mengirim
pukulan ke suara yang dipetakan pada lane tersebut.

Pad memakai label nada MT: **MIDI 36 = C1** dan **MIDI 60 = C3**. Nomor MIDI
menentukan suara. Piano roll umum memakai label octave aplikasi yang berbeda;
editor drum satu baris menghilangkan kebutuhan mencari tuts tersebut. Nama
pad mengikuti mapping factory. Mapping custom MT dapat menghasilkan suara
berbeda, sehingga periksa mapping di editor kit bila diperlukan.

Kartu pad mempertahankan warna kelompok Kick, Snare, Hi-hat, Tom dan Cymbal,
ikon instrumen, nomor MIDI, hover, seleksi dan kilatan pukulan. Semua kartu
dapat dimainkan melalui instrumen induk. Jika lane dihapus, memainkan pad
tetap tidak membuat track baru; **Create MIDI lane** adalah tindakan eksplisit
untuk mengembalikan tempat edit pola suara tersebut.

## MIDI, mixer dan efek

MIDI serta state plugin asli pada track induk tetap tersimpan. Saat rack aktif,
playback memakai pola pada sublane dan satu instrumen induk; MIDI arsip induk
tidak ikut dimainkan sehingga pukulan tidak terduplikasi. Suara dari output
MT yang dirutekan melewati efek, gain dan pan pemilik output pada sublane.
Output tersebut dan suara lainnya kemudian dijumlahkan sekali, melewati efek
serta fader/pan root, lalu master. Reverb pada Snare tidak melewati audio Kick;
reverb pada root tetap memproses seluruh kit. Mute/solo lane mengatur suara
MIDI yang dikirim ke kit, termasuk ketika beberapa artikulasi berbagi output.

MT menyediakan **delapan output stereo** dan tiga belas strip mixer internal.
Out 1 menampung suara yang belum dipisahkan; tujuh output tambahan tersedia
untuk efek sublane. Penambahan efek pertama otomatis memilih output yang
kosong. Saat routing efek sublane aktif, DAW mengatur output strip yang
memiliki efek ke bus khusus dan strip lainnya ke Out 1, sehingga preset MT
yang sebelumnya memakai output lain tidak mencampur suara ke bus efek. Timbre,
volume, pan, mapping MIDI dan state lain tetap berasal dari kit tersebut.
Semua output diproses oleh satu instance MT, satu kali per blok audio; buffer
dipakai ulang, dan sublane tidak memuat instrumen atau FX processor duplikat.

Artikulasi yang memakai strip mixer MT yang sama berbagi satu pemilik efek.
UI menunjukkan pemilik tersebut dan membuka rack yang sama. Pemilihan strip
untuk half-open hi-hat, pedal, choke, splash atau mapping custom harus dilakukan
secara eksplisit pada kontrol routing, karena suara aslinya tidak dapat
disimpulkan dari nomor MIDI saja. Bila tujuh output tambahan penuh, UI
menampilkan keterbatasan tersebut dan tidak menambahkan efek yang diam.

Efek lama dari arsitektur per-pad tetap diarsipkan sampai routing sublane
diaktifkan atau efek baru ditambahkan. Instrumen tetap berbagi choke state
internal MT. Lihat [multi-output MT](https://www.powerdrumkit.com/help-page.php?topic=multi_output)
untuk batas output dari plugin.

Recording induk menempatkan take pada lane yang cocok tanpa mengubah MIDI
arsip. Source dan lane yang sama-sama armed menerima satu jalur input.
Clip terkunci tetap melindungi replacement recording; batch beberapa lane
merupakan satu Undo. Pitch custom yang belum mempunyai lane perlu dibuat
secara eksplisit untuk menyimpan pola atau take pada lane itu.

Edit MIDI arsip tidak otomatis menimpa pola lane. **Restore lanes from source**
secara eksplisit mengganti MIDI lane dari source, menambah pitch baru yang
dipakai dan membuang cache lane, sambil mempertahankan metadata mixer/efek
lama. Tindakan dibatalkan bila clip lane terkunci atau track pengganti tidak
lagi dimiliki rack. Create, penambahan lane dan Restore dapat di-Undo.

## Project lama dan render

Rack 0.18 yang dahulu memakai satu MT per pad dimigrasikan **di memori saat
project dibuka**. MIDI hasil edit, ID/timing clip, lock serta mixer/efek/cache
lama dipertahankan. Referensi dan state plugin pad lama dipindahkan ke arsip
yang tidak dimuat sebagai instrumen aktif. Track independen yang mengganti
pad tidak diambil alih. MIDI/state asli induk tetap dipertahankan.

File sumber tidak ditulis saat migrasi. Project shared tanpa routing audio
tetap memakai **format 3**. Routing efek sublane memakai **format 4**, yang
didukung 0.20; versi sebelumnya menolaknya agar tidak mengabaikan routing.
Project biasa tetap format 1. Simpan salinan sebelum memakai versi
baru bila project harus dapat dibuka kembali pada DAW lama.

Auto-Freeze pada kit induk dan sublane dinonaktifkan saat create/migrasi agar
kit yang telah diaktifkan tetap live. Sublane tidak mempunyai instrumen untuk
di-Freeze sendiri. Freeze kit mencakup campuran efek/gain/pan sublane sebelum
efek root; cache mengikuti MIDI, mapping, mute/solo serta routing dan kontrol
audio sublane. Edit salah satunya membuat cache kit kedaluwarsa. Fader dan
efek root tetap diproses live. Delay/reverb sublane tetap memiliki tail, dan
latensi efek sublane disejajarkan sebelum memasuki root.

Stems mengekspor **satu track drum bersama**, bukan satu WAV per pad. MIDI
generated parts memakai pola lane yang benar-benar dimainkan. Draft dapat
memakai cache kit valid; HQ, render offline dan analisis dapat memuat satu
instance kit baru. SKIP pada kit live tidak membuktikan bahwa instance offline
free langsung aktif. MT yang dipicu MIDI namun tidak mengeluarkan audio
menghasilkan error inisialisasi/mapping, dan hasil diam tidak dipublikasikan
sebagai ekspor sukses. Audio MT nyata setelah SKIP dan render offline free
tetap perlu pemeriksaan pada instalasi pengguna.

Pengurangan jumlah instrumen dari satu per pad menjadi satu per kit adalah
perubahan arsitektur. Angka RAM, underrun serta kualitas suara setelah SKIP
belum dinyatakan terverifikasi hanya dari pengujian model atau cache sintetis.
Pengguna telah mengonfirmasi seluruh pad bersuara pada 0.19; angka beban dan
isolasi audio efek 0.20 pada kit yang telah melewati SKIP memerlukan uji live.
Riwayat 0.18 di status implementasi mencatat desain lama dan batas bukti saat
itu; panduan ini menjelaskan perilaku 0.20.

Lihat [VST3](VST3.md), [cache](COMPOSITION.md#cache),
[export](MASTERING_EXPORT.md#export) dan [format project](PROJECT_FORMAT.md).
