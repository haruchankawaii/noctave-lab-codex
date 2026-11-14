# Noctave Lab — Sky v2

Prototype HTML/CSS lokal untuk meninjau ulang UX dan UI Noctave Lab, dengan JavaScript untuk interaksi. Buka `Open Sky Studio.cmd` di Windows atau `index.html` langsung di browser; tidak perlu memasang paket, menjalankan build, atau menghubungkan akun. Semua aset antarmuka berada di folder ini.

Palet tetap menggunakan sky blue, putih, abu kebiruan, dan biru tua. Perbedaan track dan perangkat ditunjukkan lewat nama, ikon, bentuk waveform/not, serta status—bukan kumpulan warna yang saling bersaing.

## Empat tampilan

- **Arrange:** timeline dengan Library tetap di kiri. Navigasi workspace dan transport berada di header. Tambahkan track lewat baris **Add track** sesudah lane terakhir; buka **Song Structure** melalui tombol di header.
- **Ideas:** alur **Capture → Interpret → Apply**. Original take dan MIDI turunan diperlihatkan sebagai dua sumber yang dapat dibandingkan; penentuan tujuan dilakukan sebelum Apply.
- **Mix:** channel, group/bus, return, send, dan Master menjadi fokus kerja. Pilihan channel menentukan konteks routing dan rack yang sedang diedit.
- **Guitar FX:** urutan pemrosesan, bypass perangkat, preset, dan kontrol efek terpilih dibawa ke satu alur yang lebih mudah dibaca.

## Perubahan UX yang disengaja

1. Navigasi workspace dan seluruh transport berada di header. Rail kiri dihapus; sidebar Project Navigator diganti dengan **Library** tetap yang menyediakan tab **All / Instruments / Effects** dan pencarian.
2. Instrumen dan efek dapat diseret dari Library ke track atau rack yang sesuai. Target penerima tetap terlihat, dan tindakan Add/Replace juga tersedia saat resource dipilih.
3. **Add track** berada tepat setelah lane terakhir. **Song Structure** dibuka dari header agar tindakan tingkat lagu tidak memenuhi sidebar. Daftar resource, pengaturan channel, dan editor clip tetap memiliki konteks masing-masing.
4. Mixing mendapatkan tampilan sendiri, termasuk hubungan track, bus, send, return, dan Master. Efek gitar mempunyai alur dan kontrol khusus, bukan hanya kartu nama efek.
5. Ideas menggunakan langkah kerja yang nyata. Capture mempertahankan original, Interpret menyediakan perbandingan A/B dan kontrol MIDI, lalu Apply membuat salinan MIDI yang dapat dibatalkan tanpa menghapus rekaman.
6. Layout dipadatkan: gap dan padding antarseksi lebih rapat, tanpa hero atau deskripsi pemasaran. Nama stack, label tindakan, parameter, serta informasi preservasi source tetap terlihat. Dekorasi awan dibatasi pada identitas.

## Interaksi yang dapat dicoba

Gunakan navigasi di header untuk berpindah workspace dan transport header untuk mengatur playback. Cari resource di Library, pilih All/Instruments/Effects, lalu coba drag-and-drop ke target yang sesuai. Di Arrange, coba Add track setelah lane terakhir dan Song Structure di header. Pilih track/channel untuk mengubah konteks editor. Di Ideas, pilih take lalu tekan **Analyze selected take** untuk membuka Interpret. Coba A/B, pilih not, ubah timing atau strength, lanjutkan ke **Review destination**, lalu **Apply MIDI copy**. Salinan muncul sebagai track demo baru atau sebagai metadata clip pada track MIDI yang dipilih. **Undo** membatalkan Apply terakhir dari Ideas. Original take dan clip sebelumnya tetap dipertahankan.

Tombol sebelum **Arrange** menyembunyikan Library kiri; tombol sesudah **Song Structure** menyembunyikan inspector kanan. Keduanya bekerja secara terpisah, mengikuti perpindahan workspace, dan mempertahankan nilai kontrol. Di Sound, tombol kanan menyembunyikan kolom parameter dan memperluas grafik. Pemeriksaan mencakup semua kombinasi pada lebar 1024, 1280, dan 1600 piksel.

Tombol Record pada Ideas memperagakan status capture dan penambahan take demo. Import hanya mengambil nama file yang dipilih untuk daftar take. Preview, waveform, not, meter, dan hasil analisis bersifat ilustrasi; prototype ini tidak menangkap mikrofon, memutar audio, melakukan inference, atau memuat DSP/VST3. Tidak ada file audio yang diunggah.

## Hubungan dengan aplikasi native 0.30.0

Layout Sky diintegrasikan ke aplikasi native Rust/egui 0.30.0. Arrange, Mixing, dan Sound mengikuti komposisi HTML/CSS yang disetujui: navigasi/transport header, toggle Library dan inspector yang terpisah, Library datar dengan pencarian, drag instrumen native/VST3 dan efek, Mixing dengan Master tetap terlihat, serta Sound dengan rack dan parameter yang terhubung ke DSP/host sebenarnya. Rincian penggunaan dan status validasi rilis ada di [Sky UI native](../../SKY_UI.md).

**Folder ini tetap prototype browser.** Menjalankan `index.html` tidak menjalankan engine Rust. Interaksi di halaman menggunakan data demo, sedangkan aplikasi native memakai proyek, Undo, instrumen, audio input, routing, dan efek yang nyata. Native Ideas mempertahankan alur rekaman, analisis Raw Ideas, preview, dan Apply yang sudah terhubung; alur tiga langkah di prototype tetap merupakan studi interaksi.

Inspector native di Arrange/Ideas berupa kartu Input/Output dan insert FX yang ringkas; tab Channel/Effects/Routing digunakan hanya di Mixing. Pada Sound, tombol kanan mengatur pane parameter; menutupnya memperluas grafik dan mempertahankan state efek. Piano roll native memakai satu canvas lebar dengan Properties/Tools di menu **…**. Pilihan Inspector dan clip terbuka independen saat idle; interaksi not/key memfokuskan pemilik clip sebelum audisi. Kontrol aplikasi tambahan berada di **More**, dan overview/tempo automation dapat ditampilkan sesuai kebutuhan. Library native menyediakan tab Media untuk clip proyek; impor/scan dan tindakan Library lainnya berada di menu ikon header.

Playback meter per track/bus yang diilustrasikan HTML belum tersedia sebagai telemetry native baru. Meter native memakai output Master dan input live yang tersedia; channel tanpa telemetry playback menunjukkan tanda `—`. Grafik Sound menggambarkan konfigurasi efek dan bukan analyzer live. Pengujian browser tidak menjadi bukti kualitas DSP, ketelitian transkripsi, atau kestabilan perangkat/plugin.

Pemeriksaan native lulus: 1.263 tes suite lengkap (39 tes khusus tetap ignored), 349 regresi UI terakhir, dan Clippy bersih. Ekspor fixture Draft 48 kHz dari executable release selesai dengan exit code 0 dan identik dengan 0.29.0. Preview Rust tersedia di [native-previews](native-previews/arrange.png); build release dan paket lokal `dist/DAW-0.30.0.exe` sudah diverifikasi. AUDIO-001, AUDIO-002, dan MIDI-001 tetap terbuka serta ditunda. Status dan batas lengkap tetap mengacu pada [Status implementasi](../../IMPLEMENTATION_STATUS.md). File Figma sebelumnya belum diperbarui ke revisi ini karena konektor mencapai batas paket Starter.

## Pemeriksaan prototype

Pemeriksaan browser pada 1600×1000 dan 1280×800 tidak menemukan error JavaScript atau overflow horizontal halaman. Master tetap terlihat ketika channel digeser; transport tetap berada di header dan di dalam viewport. Pada area kerja yang padat, panel isi dapat digeser tanpa memindahkan transport.

Alur yang diperiksa langsung meliputi pemisahan rack track/bus, penyimpanan parameter dan bypass ketika berpindah track, penambahan efek ke target yang benar, mute channel, review/Apply Mix Assistant, Ideas Analyze → Interpret → Apply → Undo, serta perpindahan stack yang mempertahankan takes. Ini memeriksa interaksi prototype, bukan kualitas atau performa audio native.

Preview statis revisi tersedia di `previews/arrange.png`, `previews/mixing.png` dan `previews/guitar-effects.png`. Untuk mencoba alur, gunakan `index.html`.

## Kelanjutan integrasi

- Selesaikan pemeriksaan native dan review layout desktop/laptop, lalu catat hasil rilis di `docs/SKY_UI.md`.
- Tinjau perilaku perangkat/plugin pada sesi pengguna tanpa menganggap pengujian UI menutup issue audio atau MIDI yang ditunda.
- Selaraskan file Figma ke layar native yang telah diverifikasi ketika akses konektor tersedia.
- Lanjutkan fitur yang belum dipindahkan/ditambahkan secara terpisah, termasuk telemetry playback per channel; jangan mengganti data engine yang belum tersedia dengan meter ilustratif.
