# Rencana desain DAW — v0.1

Revisi aktif: [workspace native v0.2](REVISION_02.md) mengubah toolbar, browser,
ukuran editor, warna, dan interaksi mengikuti feedback pengguna pada 8 Oktober 2026.
Ukuran/token di bawah merupakan acuan awal, bukan spesifikasi final revisi.

Tanggal: 7 Oktober 2026
Status: dipakai sebagai acuan implementasi atas instruksi pengguna; aplikasi diselaraskan ke layout dan token v0.1 ini.
Nama produk: sementara. Gunakan label “DAW” pada wireframe; hindari logo atau nama permanen.
Dasar produk: NOCTAVE_LAB_PLAN (2).md.
Deliverable desain: brief, rencana layar, dua wireframe vektor, dan kriteria review. Implementasi native kini mengikuti acuan ini; cakupan fungsinya dicatat dalam `../IMPLEMENTATION_STATUS.md`.

Pembaruan implementasi: layout native memakai ukuran panel, typography dan warna
di bawah. Data ilustrasi pada wireframe tidak dimasukkan sebagai hasil analisis
nyata. Chord lane memakai anotasi pengguna; MIDI hasil pitch analysis tetap
terhubung ke sumber. Fitur komposisi yang belum tersedia mengikuti status implementasi.

## 1. Arah desain

DAW desktop yang terasa akrab untuk pengguna Ableton, dengan identitas visual sendiri dan alur yang mudah dipelajari.
Karakter visual: tenang, presisi, modern, hangat, dan nyaman untuk sesi panjang.
Timeline, waveform, not, dan meter menjadi pusat perhatian. Dekorasi tidak mengambil ruang kerja.

Familiaritas diambil dari Arrangement: timeline horizontal, track vertikal, transport konsisten, loop region, browser instrumen, dan editor detail.
Referensi pola: https://www.ableton.com/en/live-manual/12/arrangement-view/
Session View / clip launching adalah pola kerja terpisah pada Ableton:
https://www.ableton.com/en/live-manual/12/session-view/
MVP produk ini memusatkan kerja pada Arrangement; clip launcher belum masuk rencana awal.

Identitas sendiri berasal dari:
- Song sections dan chord lane yang selalu sejajar dengan timeline.
- Raw Idea sebagai proses kreatif inti: rekam beberapa ide, dengarkan bersama, lalu interpretasikan.
- Hasil generasi punya preview, hubungan dengan sumber, dan kunci yang terlihat.
- UI dengan panel kontekstual, label jelas, ruang yang terukur, dan warna yang dibatasi.

## 2. Skenario utama

A. Rekam gitar:
Pilih input → arm track → pilih monitoring → lihat meter → record → edit take.
Input yang belum siap menampilkan tombol “Pilih input” di konteks track.
Input gain perangkat dan gain clip harus dibedakan. Monitoring ganda perlu pesan kontekstual bila terdeteksi.

B. Tangkap ide lagu:
Buat stack → tentukan peran layer → record sambil mendengar layer sebelumnya → audition stack → Analyze.
Analisis tidak diperlukan untuk playback scratch.
Sesudah analisis: dengarkan preview Raw / MIDI → lihat kandidat harmoni → koreksi → Apply to arrangement.
Analisis dimulai pengguna, dapat dibatalkan, dan tidak mengubah audio asli.
Re-analysis tidak otomatis menimpa hasil MIDI yang sudah diedit; buat preview turunan baru.

C. Susun lagu:
Buat section Intro / Verse / Chorus → atur panjang → pindahkan clip → generate harmoni → lock bagian bagus → regenerate pilihan.

## 3. Struktur ruang kerja

Transport, project title, tempo, meter, play/stop/record, loop, dan save state berada di bar atas.
Navigasi utama hanya tiga workspace: Arrange, Ideas, Mix.
Song structure berada di Arrange. Generator dibuka melalui konteks section/clip, bukan workspace keempat.

Arrange:
- Browser kiri, bisa ditutup; tab Sounds / Files, pencarian dan kategori pendek.
- Track header di kiri timeline: nama, jenis, mute, solo, arm, dan meter. Nama bisa diedit.
- Timeline di tengah: overview, ruler, section strip, chord lane, clip dan playhead.
- Editor bawah: Clip / Instrument; piano roll adalah isi tab Clip untuk MIDI.
- Inspector kanan tidak ditampilkan secara default.
- Master meter dan status perangkat ringkas; detail audio melalui tombol Audio settings.

Ideas:
- Ruang utama berubah menjadi lane scratch yang tetap memakai jam/tempo/timeline proyek.
- Role per layer, arm, waveform, durasi, input, dan status terlihat.
- Library memakai area kiri yang sama; pada workspace Ideas area ini menjadi daftar stack.
- Bottom pane menjadi “Interpretation”: Raw/MIDI audition, strength, kandidat, confidence, dan Apply.
- “Add layer” dan “Record” mudah ditemukan; Analyze aktif setelah ada audio yang bisa dianalisis.
- Switching workspace tidak mengubah transport atau menghentikan playback.

Mix:
- Fader, meter, pan, mute/solo per track; detail efek untuk track terpilih di bawah.
- Tidak membuat mixer permanen sekaligus dengan piano roll.
- Assistant lanjutan adalah tahap berikutnya; jangan tampilkan tombol yang belum bekerja di aplikasi awal.

## 4. Grid dan ukuran layout

Semua angka adalah logical pixel, bukan piksel fisik.

Artboard utama: 1440 × 900.
Titlebar: 32 px; transport + navigation: 64 px; status bawah: 24 px.
Browser: 200 px; track header: 190 px; timeline memakai ruang tersisa.
Default editor bawah: 264 px, bisa diresize dan ditutup.
Track lane: 64 px, pilihan compact 48 px; tombol biasa: tinggi 32 px.
Target klik ikon padat: minimal 28 × 28 px; tombol record/play utama: 36 × 36 px.
Kontrol padat memakai tooltip + focus ring dan jarak yang cukup.

Artboard laptop: 1366 × 768.
Browser tertutup default; track header: 176 px; editor bawah: 220 px.
Timeline mendapat sekitar 1188 px lebar sebelum inset dan scrollbar.
Pada tinggi jendela di bawah 720 px, editor dapat ditutup untuk fokus recording/timeline.
Uji juga UI scaling 125% / 150%; dukung scroll bila logical viewport mengecil.
Browser, inspector, dan mixer tidak boleh memaksa timeline menyempit bersamaan.
Splitters memiliki hit area lebih lebar dari garis visual.

## 5. Fondasi visual yang diusulkan

Background: #171A1D
Panel: #20252A
Raised control: #2B3238
Border: #414B55
Text primary: #F2F5F7
Text secondary: #B4BEC7
Primary accent / focus: #9FE2C5 (mint)
Composition context: #C8BAEF (lavender)
Record / error: #F2A2A0
Processing / warning: #F0CF8B

Gunakan teks gelap #171A1D di atas tombol mint/lavender yang terang.
Warna track merupakan identitas opsional, terpisah dari status record/error.
Selected clip: border mint + label selection; locked: ikon dan teks “Locked”.
Frozen/cache: ikon + “Rendered”; sumber tetap bisa diedit.
Grid minor rendah kontras untuk latar, bukan untuk status penting.

Tipografi usulan: keluarga Segoe UI pada Windows, sans-serif fallback.
Teks biasa 13–14 px; label padat 12 px; judul panel 16 px; label proyek 18 px.
Tidak ada font produk yang sudah ditetapkan; pilihan font ini masih proposal.
Timecode/bar position menggunakan angka tabular atau monospace.
Spacing: 4 / 8 / 12 / 16 / 24 px.
Radius: 4 px untuk clip, 6 px untuk kontrol, 8 px untuk dialog.
Permukaan flat; waveform dan MIDI notes lebih menonjol daripada panel.

Target review: kontras 4.5:1 untuk teks kecil, 3:1 untuk komponen/focus penting.
Angka target bukan klaim sudah lulus audit; verifikasi di desain final.

## 6. Komponen yang direncanakan

Foundations terlebih dahulu:
Colors, semantic aliases, typography styles, spacing, radii, dan ukuran kontrol.

Komponen v1:
TransportButton; TextButton; IconButton; Toggle; Tabs; SearchField;
TrackHeader; AudioClip; MidiClip; Waveform; SectionBlock; ChordChip;
RoleSelector; InterpretationStrength; CandidateRow; SourceLink;
Knob; Fader; PeakMeter; DeviceStatus; ProgressRow; Tooltip; Dialog; Toast.

State minimum:
Default, hover, focus, pressed/selected, disabled.
Track: armed, monitoring, muted, solo.
Clip: selected, locked, source/derived, rendered/dirty.
Analysis: queued, running, cancelled, failed, needs review, ready.

Label contoh:
“Add layer”, “Analyze stack”, “Preview”, “Apply to arrangement”, “View source”.
UI contoh memakai bahasa Inggris ringkas; dokumentasi Indonesia.
Bahasa aplikasi dan terjemahan tetap terbuka untuk keputusan berikutnya.

## 7. Interaksi penting

- Single click memilih clip; double click membuka editor yang sesuai.
- Drag memindahkan; tepi clip untuk trim; snap dapat dinonaktifkan sementara.
- Setiap drag punya alternatif melalui field posisi/panjang.
- Keyboard: Space play/stop, Home return to start, Ctrl+S save,
  Ctrl+Z undo, Ctrl+Shift+Z redo, Ctrl+D duplicate, Ctrl+E split,
  Delete selection, Escape cancel/close, Ctrl+K command search.
- R untuk record hanya saat tidak sedang mengetik; tampilkan shortcut di tooltip.
- Fokus teks tidak boleh memicu record/play atau menghapus clip.
- Tab/Shift+Tab navigasi kontrol; Enter/Space aktivasi; fokus terlihat.
- Parameter knob/fader bisa diketik, disesuaikan dengan keyboard, dan direset.
- Apply generasi merupakan satu transaksi undo; lock dihormati.
- Confidence dijelaskan sebagai tingkat keyakinan analisis, bukan kualitas musikal.
- Kandidat harmony dipreview sebelum Apply; audio sumber selalu dapat diakses.
- Recording membutuhkan arm + input yang valid; statusnya memakai teks dan ikon.
- Save/export feedback nyata dan nonmodal; progres pekerjaan lama punya Cancel.

## 8. Rencana frame desain

01 — Foundations dan tokens.
02 — Arrange: proyek berisi 6 track, section strip, chord lane, audio + MIDI.
03 — Laptop Arrange: browser tertutup, editor diresize.
04 — Ideas: empat layer scratch sebelum analisis.
05 — Ideas review: preview Raw/MIDI dan kandidat harmoni.
06 — MIDI editing: piano roll hasil interpretasi beserta Source link.
07 — Recording readiness: input belum dipilih / armed / sedang merekam.
08 — Mixer dasar.
09 — Audio settings dan error device disconnected.
10 — Empty project dengan CTA Record audio / Add MIDI / Capture idea.

Wireframe lokal tahap ini mencakup 02 dan 05.
Isi lagu, waveform, not, timecode, dan kandidat di wireframe adalah data ilustrasi.
State/perangkat pada wireframe bukan pembacaan perangkat komputer pengguna.

## 9. Tahapan pengerjaan desain

Tahap A — Rencana ini:
Tetapkan workflow, panel, visual direction, ruang lingkup dan acceptance checks.

Tahap B — Superdesign foundations + wireframe:
CLI Superdesign sudah dapat berjalan dan terautentikasi pada tim Personal.
Saat brief ini dibuat, workspace belum memiliki UI dan memakai jalur brand-new project tanpa analisis frontend. Kini UI native sudah mengikuti acuan layout ini.
Siapkan design-system dari brief ini, lalu buat satu draft Arrange sebagai anchor.
Lanjutkan Ideas dan Piano Roll setelah arah utama dipilih.
Hasil Superdesign menjadi referensi visual untuk implementasi native Rust.
Figma dapat digunakan kemudian untuk komponen dan handoff editable bila dibutuhkan.

Tahap C — Visual design:
Polish Arrange dan Ideas lebih dahulu; lanjutkan Piano Roll dan Mixer setelah hierarki jelas.
Konfirmasi font dan keterbacaan pada ukuran nyata. Pertahankan token dan komponen konsisten.
Jangan mengimpor screenshot lengkap menjadi desain final.

Tahap D — Prototype dan review:
Simulasikan Record → Analyze → Preview → Apply → Edit serta select/move/split clip.
Review desktop dan laptop, keyboard, kontras, recording state, dan error state.
Ganti konsep yang terlalu padat sebelum implementasi Rust.

Tahap E — Implementasi native:
Terjemahkan token ke noctave-ui dan widget egui.
Custom Painter untuk timeline, piano roll, waveform; viewport culling dan peak LOD.
UI tidak melakukan DSP, analisis, disk I/O, atau render di audio callback.
Tidak ada perubahan runtime stack menjadi web; SVG hanyalah artefak perencanaan.

## 10. Kriteria review

- Dalam 30 detik pengguna baru dapat menemukan Record, input, dan arm.
- Dari Arrange, track/clip terpilih dan editor terkait mudah dikenali.
- Raw scratch dapat didengarkan tanpa menekan Analyze.
- Hasil MIDI tidak mengaburkan keberadaan rekaman sumber.
- Apply dan regenerate menunjukkan target serta lock yang dihormati.
- Di 1366 × 768, recording dan timeline tetap berguna dengan sidebar tertutup.
- Semua kontrol penting punya label, tooltip, atau accessible name.
- Warna bukan satu-satunya penanda state.
- Preview final diperiksa pada zoom 100%; tidak ada label terpotong.
- Wireframe tidak diperlakukan sebagai bukti engine audio/generasi telah bekerja.

## 11. Status alat dan keluaran

Superdesign: CLI v0.14.0 berhasil berjalan; auth terverifikasi pada tim Personal.
Akses melalui CLI resmi on-demand, bukan MCP Superdesign yang terpasang.
Pencarian prompt library berhasil dijalankan. Hasilnya mayoritas landing page/audio player;
tidak dijadikan style source DAW karena hierarki dan kebutuhan ruangnya berbeda.
Arah visual dalam brief ini adalah proposal khusus DAW.
Belum ada project/draft DAW di Superdesign dan belum menjalankan generasi desain.
Project lama yang terlihat saat preflight tidak diubah atau digunakan ulang.

Figma juga tersedia dan akun dapat dibaca; belum membuat file karena ada beberapa team.
Percobaan awal board Higgsfield gagal runtime; tidak ada board tercipta.
Keluaran lokal: DESIGN_PLAN.md, arrange-wireframe.svg, ideas-wireframe.svg.
Wireframe menjadi acuan layout vektor. Preview implementasi native tersedia pada `native-arrange.png`, `native-ideas.png`, dan `native-mix.png`; `native-laptop.png` memperlihatkan layout 1366 × 768.

