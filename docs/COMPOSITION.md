# Song Structure, Bass dan Auto-Freeze

Versi 0.9.0 menyambungkan tiga fondasi rencana komposisi ke DAW native. Buka
**Song**, **Bass** atau **Cache** dari toolbar atau tab editor bawah.

## Song Structure

Section menyimpan energy, tension, complexity, harmonic familiarity, bass/drum
activity, ending, seed dan hubungan parent/variation. Grafik menampilkan arc
energy/tension section yang sebenarnya. Metadata tetap dapat di-Undo.

Duplicate menghasilkan section baru pada lokasi yang dipilih. Exact menyalin
musik; Small/Moderate memberi variasi ritme/velocity yang konservatif dan seeded.
Reharmonize/New Function menghasilkan chord beserta MIDI harmoni nyata. Audio
memakai fragmen WAV asli, dengan offset dan durasi detik yang dipertahankan
melalui perubahan tempo. Sumber section dan clip lama tetap ada.

Lock section menghalangi move/trim/rename/delete dan perubahan design. Unlock
harus eksplisit; section terkunci tetap dapat disalin sebagai alternatif baru.
Lock clip/chord serta lock Raw Idea tetap dihormati saat membuat variasi.
Drum activity digunakan untuk penambahan hit pada Rhythm Assist/Style Transform
dan untuk Starter drums pada iringan section.

## Iringan per section

![Preview iringan per section pada panel Song](assets/song-accompaniment.png)

Mulai 0.26.0, panel **Song** menyediakan **Generate selected section** dan
**Generate all unlocked** pada bagian Accompaniment. Buat section terlebih dahulu,
atur key/mode/genre pada Harmony dan batas register/leap pada Bass, lalu tentukan
energy, tension, complexity, familiarity, bass/drum activity, ending dan seed.

Generator menghubungkan Harmony, Bass dan **Starter drums** dengan seed induk
Harmony serta seed section. Masing-masing peran memiliki turunan seed tersendiri.
Bass mengikuti chord yang sama; pola kick/snare/hat dapat menempatkan kick pada
serangan bass yang kuat. Meter asli, termasuk 7/8 dan 7/16, menjaga grid dan
downbeat setiap bar. Bass/drum activity nol menghasilkan bagian kosong untuk
peran itu pada section tersebut.

Harmony yang sudah menutupi section secara lengkap diikuti tanpa diganti.
Section tanpa chord memakai key manual serta rancangan section. Chord yang baru
diperlukan ditambahkan ke lane saat Apply; lane parsial atau chord bertumpuk
meminta koreksi terlebih dahulu. Sumber audio dan melodi MIDI tidak dianalisis
oleh alur ini. Energy mengubah ekspresi/density, complexity serta familiarity
menjadi bias pilihan chord, dan tension tinggi memakai heuristik scoring yang
lebih gelap. Kontrol tersebut bukan pengukuran emosi atau identitas genre.
Ending hanya membentuk cadence yang baru; chord existing tetap diikuti.
Japanese math rock memakai jalur graph dan tidak memakai bias Mood/tension.
Mode Dorian/Mixolydian/Lydian manual menentukan kualitas tonic dan fifth-degree
ending; lihat [Harmony](HARMONY.md) untuk contoh dan batas profil.

Periksa jumlah not dan Generation details, lalu **Listen** dengan Noctave Synth
dan Noctave Drums. Preview hanya membawa ketiga track native hasil generasi.
Renderer audition terpisah menjaga instance instrumen proyek tetap dimiliki
renderer asli. Transport checkpoint dikembalikan ketika Stop atau audition selesai.
**Add accompaniment to project** menambah track MIDI yang bisa diedit dan chord
baru dalam satu Undo. Track lama tetap bermain sesuai mute/solo mereka; hasil
adalah tambahan sehingga keseimbangan dengan part lama perlu didengar.
Perubahan konteks musikal membuat preview kedaluwarsa dan perlu Generate kembali.
Edit mixing atau state instrumen lain dipertahankan saat Apply.
Cancel mempertahankan aransemen serta kandidat lama.

All unlocked melewati section terkunci; section yang dipilih harus unlocked.
Section bertumpuk ditolak. Batas satu generasi ialah 32 section, masing-masing
hingga 1024 beat, 64 chord per section dan 65.536 not per peran. Batas grid drum
8192 langkah juga dapat membatasi section bermeter rapat. Batas Bass yang tidak
bisa dipenuhi menghasilkan pesan koreksi, tanpa melonggarkan register/leap
secara otomatis. Recording, export atau pekerjaan aktif menghalangi Generate,
Listen dan Apply; Cancel tetap tersedia saat generasi.
Satu audition native dibatasi hingga 30 menit; pilih section lebih pendek bila
section yang berjauhan menghasilkan rentang preview yang terlalu panjang.

Starter drums adalah pola dasar buatan, bukan hasil capture drummer atau model
performansi Japanese Math Rock. Generasi melodi, orkestrasi instrumen lengkap,
section intent yang lebih rinci dan koordinasi drum/bass tingkat lanjut masih
memerlukan pengembangan berikutnya.

## Bass

Bass membutuhkan chord aktual sepanjang range atau section pilihan. Gap, label
tidak dikenali dan chord yang bertumpuk harus dikoreksi; engine tidak mengarang
chord pengganti. Pilih genre, activity, color, groove, syncopation, fill dan seed.
Range pitch, max leap serta layout string instrumen membatasi not yang dibuat.
Energy dan bass activity section turut mengubah kepadatan, sustain dan velocity.

Generate menghasilkan tiga alternatif transient dengan preview not aktual dan
penjelasan. Color 0 menjaga root-only; color lebih tinggi membuka chord tones,
passing tones dan chromatic approach dengan resolusi. Seed u64 yang sama dan
input yang sama menghasilkan alternatif yang sama.

Pilih MIDI track dengan VST3 untuk audition. Preview mempertahankan identitas
track, state instrumen, efek dan checkpoint transport asli. Apply membuat track
MIDI baru sebagai satu Undo; harmoni, WAV dan MIDI lama tetap tersedia. Locked
clip/region/Raw Idea, termasuk ruang kosong yang dikunci, disalin konservatif.
Lock individual not MIDI belum tersedia. Playability adalah indikator heuristik
transisi pitch; dengarkan hasil melalui instrumen pilihan.

## Cache

Track MT-PowerDrumKit 0.20 memakai satu instance induk untuk seluruh sublane
MIDI. Create/migrasi menonaktifkan Auto-Freeze induk serta lane agar kit yang
sudah diaktifkan tetap live. Lane tidak mempunyai instrumen untuk di-Freeze
sendiri. Cache kit bersama, bila ada, memakai signature MIDI seluruh lane,
mapping dan mute/solo. Output sublane yang dirutekan turut memasukkan FX,
gain/pan dan routing pada signature; campuran itu dibake sebelum FX/fader root.
Edit salah satunya membuat cache kedaluwarsa. Cache lama pada
pad 0.18 tetap tersimpan sebagai metadata pemulihan dan tidak dimainkan oleh
lane bersama. Render offline memuat instance baru: MT free dapat kembali
memerlukan SKIP. MT yang dipicu not namun tidak menghasilkan audio ditolak
dengan error; cache diam tidak dipublikasikan sebagai Freeze sukses. SKIP pada
instance live tidak membuktikan inisialisasi instance offline. Lihat
[external drum pads](EXTERNAL_DRUM_PADS.md) untuk batas dan pengujian.

Auto-Freeze bersifat opt-in. Setelah idle, satu instrument MIDI dirender di
worker ke WAV sebelum efek/fader track dan master. Armed/monitor, live MIDI,
recording, playback, preview, generation dan jendela VST terbuka mencegah
background render. Edit/input membatalkan pekerjaan yang belum selesai. Native
state diambil sebelum render; perubahan source membuat cache lama kedaluwarsa.
Kesalahan tidak memicu retry tanpa batas. Retry tersedia setelah 30 detik atau
source berubah.

Pilih **This session** untuk cache sementara atau **Persistent** untuk cache
yang tetap ada setelah close. Freeze now menggunakan Persistent. Keep live /
Unfreeze juga mematikan izin auto freeze track tersebut sampai diaktifkan lagi.
Save mempromosikan cache session valid ke persistent sebelum menulis project.
Undo tetap bisa memakai cache session lama sampai aplikasi ditutup.

Budget 16 MiB–16 GiB membatasi penerimaan render baru. Jika penuh, Clean unused
cache atau naikkan budget. Cleanup berjalan eksplisit saat transport/render
berhenti; UI menunggu worker sehingga daftar referensi tetap stabil. Hanya file
yang dibuat lewat manifest milik DAW dan masih cocok fingerprint-nya yang boleh
dihapus. Semua source audio serta cache current/Undo/Redo/clipboard dilindungi.
Normal close menghapus cache session yang selesai dan tidak dipakai sebagai
source audio. Shutdown mempunyai batas waktu; file yang belum aman dibersihkan
ditinggalkan untuk pemeriksaan recovery berikutnya.

Folder `.noctave-cache` adalah penyimpanan derived yang dikelola DAW. File asing,
record yang rusak, symlink/junction atau artefak partial yang tidak bisa dibuktikan
kepemilikannya dikarantina, bukan dihapus. Project lama tetap kompatibel:
Auto-Freeze default off dan cache legacy dianggap persistent. Cache per clip/
section, dedup dan automatic eviction selama live edit belum tersedia.

## Verifikasi 0.9.0

`cargo test --all-targets --all-features`: 480 tes rutin lulus. Clippy seluruh
target/feature dengan `-D warnings` lulus. Dua tes native tambahan memakai
Dexed VST3 terpasang: generated Bass audition/cache/WAV export dan idle Auto-Freeze
ke owned session cache. Keduanya menghasilkan audio nyata dan mempertahankan
MIDI/state source. Screenshot native Bass/Song/Cache diperiksa pada 1280×720
dan Bass pada 1440×900, dalam mode fixture offline tanpa membuka audio stream.
Tes ini tidak menggantikan verifikasi perangkat mic/gitar AUDIO-001.

Executable paket `dist/DAW.exe` juga lolos probe Dexed dan `--export` atas fixture
Song/Bass nyata: WAV stereo 48 kHz PCM 24-bit berisi audio finite dan terdengar,
dengan source fixture terpisah dari session pengguna. Hash binary paket cocok
dengan hasil release build.
