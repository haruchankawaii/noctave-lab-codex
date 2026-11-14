# Revisi workspace native — 8 Oktober 2026

Revisi ini menggantikan proposal visual v0.1 setelah feedback pengguna. Prioritas
utamanya adalah ruang edit, affordance drag/resize, dan tindakan yang konsisten.

Tema memakai graphite yang lebih gelap (#111418), panel #191D22, kontrol
#232930, teks sekunder #95A3B3, mint #7BE4BE, MIDI lavender #B6A7EC, dan record
#F7818E. Aksen dipakai untuk selection dan status aktif. Toolbar memakai ikon
vektor yang digambar native, tooltip, focus state, serta label aksesibilitas.
Ikon tidak bergantung pada emoji atau glyph yang hilang di font Windows.

Browser instrumen memakai baris ringkas dengan nama, vendor, dan ikon keyboard.
Baris dapat diseret ke header/lane MIDI atau area kosong. Target yang sedang
dituju ditandai; drop ke audio, area tersembunyi, atau di balik popup ditolak.
Double-click juga memuat instrumen. Pemasangan, arm, selection, dan editor native
menjadi satu alur dan satu transaksi undo untuk track baru.

Editor not mendapat ruang awal 330 px di desktop dan 280 px di laptop, dapat
diresize. Panah untuk seleksi, pensil untuk draw, Fit dan trash terlihat pada
toolbar. Drag kosong membuat selection box; modifier menambah selection. Drag
not memindahkan kelompok; kedua tepi dapat diresize. Cursor dan handles
menunjukkan operasi. Delete dalam editor not tidak menghapus clip induknya.
Klik/draw/key mengirim audition ke VST3; track tanpa instrumen memberi petunjuk
yang jelas. Fit dan zoom membantu melihat rentang pitch serta waktu.

Close menyimpan recovery dan menyelesaikan take melalui worker tanpa modal
tersembunyi. Batas waktu mencegah plugin lambat menahan penutupan. Kesalahan
penulisan recovery menampilkan pilihan eksplisit; Save terakhir tetap utuh.

Preview `native-*.png` berasal dari aplikasi, dengan proyek uji MIDI/WAV render
VST3. Aplikasi dimulai kosong. Chord/section di preview adalah anotasi manual.
Pengujian controller memakai event MIDI untuk memeriksa routing, sustain,
timing, dan take; validasi perangkat controller fisik pengguna tetap diperlukan.

Canvas Superdesign baru dibuat untuk pekerjaan revisi. Upload screenshot lokal
ditolak persetujuan otomatis dan tidak diteruskan; kode serta screenshot proyek
tetap lokal. Revisi native bisa diperiksa langsung lewat preview dan executable.
