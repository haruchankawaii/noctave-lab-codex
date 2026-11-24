# Mixer routing

Di **Mix**, pilih **+ Bus** untuk membuat group, atau **+ Return** untuk
membuat reverb/delay bersama. Return dimulai dengan efek 100% wet. Pilih
channel, kemudian atur **Output** dan **Sends** pada panel Routing di atas
strip mixer. Bus memiliki fader, pan, mute, solo dan rak Effects sendiri.

Tombol **Mono** di header Mixer merata-ratakan kanal kiri dan kanan di
keluaran yang kamu dengar. Gunakan saat memeriksa lapisan gitar, chorus, atau
reverb. Ekspor mengambil sinyal dari master proyek.

![Routing mixer](assets/mixer-routing.png)

- **Output → Bus** memindahkan seluruh suara channel ke group itu. Output
  tidak tetap diduplikasi ke Master.
- **Send** membuat salinan tambahan ke bus. Nilai awalnya −12 dB. **Pre**
  mengambil suara setelah insert, sebelum fader/pan; **Post** mengambil suara
  setelah fader/pan. Mute membisukan keduanya.
- **No output** mematikan jalur utama, sehingga channel dapat dipakai hanya
  sebagai pengirim send atau detector sidechain.
- Bus boleh masuk ke bus lain atau mengirim send. Koneksi yang menghasilkan
  feedback ditolak sebelum mengubah proyek; Undo mengembalikan transaksi lengkap.

Solo bus memperdengarkan sumber yang masuk ke bus tersebut dan jalur keluar
bus itu. Output kering atau return paralel dari sumber yang sama tidak ikut
bocor ke Master. Solo track mengikuti output dan send miliknya. Sidechain
mengikuti mute/solo sumber; solo-kan juga sumber key bila diperlukan.

Pada **Effects**, pilih Compressor lalu pilih sumber **Sidechain**, tap dan
gain detector. Key memengaruhi kompresi dan tidak dicampur ke suara target.
Sumber silent yang tetap tersambung berbeda dari pilihan detector internal.
VST3 FX yang melaporkan auxiliary mono/stereo juga dapat menerima key eksternal.

**Browser → Audio Effects** memuat efek native dan hasil scan VST3 FX. Drag
FX ke track, bus atau Master, lalu pilih kartu insert untuk membuka parameter
atau editor asli. State dan parameter tersimpan dalam proyek. Perubahan
urutan, bypass dan fader mempertahankan instance yang sama. Loading/restore
live berjalan di background; slot itu dilewati sampai siap. Ekspor gagal
dengan pesan bila efek aktif tidak dapat diproses, sehingga tidak menerbitkan
hasil yang diam-diam kehilangan efek.

Playback, monitoring dan ekspor memakai graph yang sama. Kompensasi latensi
menyejajarkan jalur paralel, main/send dan detector pada input insert yang
dituju. Freeze tetap menyimpan sumber sebelum insert. Audition komposisi
memakai jalur terisolasi. Mode recording sementara juga dapat melewati efek
FFT berat pada bus tanpa mengubah setting proyek yang disimpan.

**Export stems** pada proyek dengan routing menghasilkan channel terakhir
yang menuju Master, termasuk group dan return. Semua sumber dan key tetap
aktif selama render bersama; anak yang sudah masuk group tidak dihitung dua
kali. Stem memuat FX/fader/pan channel dan alignment, sebelum gain/FX Master.
Jumlah stem menghasilkan input Master; pemrosesan Master nonlinear tetap
menjadi bagian export mix. Lihat [mastering dan export](MASTERING_EXPORT.md).

Batas saat ini: 32 bus, 16 send per channel, 128 koneksi sidechain, 32 VST3 FX
total dan satu key per insert. Kompensasi dibatasi dua detik dan penyimpanan
delay 64 MiB. FX VST3 memakai main mono/stereo, dengan auxiliary mono/stereo
bila tersedia; MIDI FX, surround dan automation timeline parameter belum
tersedia. Sublane milik satu shared MT kit tetap diproses oleh parent dan
tidak menjadi sumber bus/sidechain independen; route parent kit untuk
mengirimnya ke bus. BBC multi-instance tetap ditunda pada AUDIO-002.
