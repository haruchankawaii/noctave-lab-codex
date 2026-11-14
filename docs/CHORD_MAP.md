# Chord Map — eksplorasi harmoni dengan suara

![Graph Japanese Math Rock dengan tab gitar](assets/chord-map-math.png)

![Konteks C Dorian pada Japanese Math Rock dengan tab Cm9](assets/chord-map-modal.png)

Tampilan native DAW pada fixture offline; pilih perangkat Audio untuk mendengar
chord. Graph ini mendukung drag/pan/zoom dan hubungan yang dihitung, sementara
gambar di panduan hanya memperlihatkan tampilannya.

**Chord Map** berada di sebelah **Tuner** dan dapat dibuka lewat menu View atau
command search. Popup ini untuk mencari inspirasi; tidak membutuhkan humming,
rekaman, track instrumen, atau VST3. Klik lingkaran chord untuk memilih dan
mendengarnya melalui synth bawaan.

Tampilan **Graph** memakai node dan hubungan yang hidup di dalam DAW. Seret
lingkaran untuk mengatur posisi chord; drag area kosong untuk menggeser kanvas;
scroll di atas graph untuk zoom dengan titik di bawah cursor tetap sama.
**Fit** menampilkan kembali seluruh jaringan. Tata letak bergerak secara
terbatas untuk mengurangi tumpang tindih, lalu berhenti ketika sudah tenang.
Posisi hasil drag dipertahankan dalam sesi eksplorasi. Klik tanpa drag tetap
memilih dan mendengar chord. **Fifths** membuka susunan lingkaran yang merujuk
pada diagram awal.

Panah menggunakan jalur yang mengikuti posisi node, menghindari lingkaran
lain bila tersedia ruang. Panah koneksi terpilih dan jalur yang telah dibentuk
ditonjolkan. **Focus connections** mengurangi garis latar agar percabangan lebih
mudah dibaca; nonaktifkan untuk melihat jaringan lebih luas.

Pada profil General, **All keys** menampilkan major, minor, dominant 7 dan augmented pada
12 nada dasar. Ring mengikuti urutan circle of fifths. **In key** menampilkan
pilihan diatonik serta opsi borrowed chord, secondary dominant dan seventh.
Key dan mode menjadi konteks pembacaan fungsi serta Roman numeral. Mode manual
meliputi Major, Minor, Dorian, Mixolydian dan Lydian. Dalam tiga mode baru,
hubungan diatonik memakai warna modal dan nada bersama, tanpa menganggap semua
fifth-degree chord sebagai dominant major/minor. Borrowed/applied chord tetap
diberi alasan tersendiri. Guitar tab memakai pitch chord yang dipilih, termasuk
minor tonic Dorian, C7 Mixolydian dan #iv diminished Lydian.

Pilihan **Style** menyediakan **General**, **Japanese Pop / Rock**,
**Japanese Math Rock** dengan acuan Ichika Nito, dan **Shoegaze**. Setiap profil
memakai kosakata chord dan hubungan yang berbeda. **Surprise** memilih cabang
yang benar-benar tersedia pada diagram dan mempertimbangkan jalur yang baru
dimainkan. Tombol ini dapat menawarkan tujuan yang berbeda saat diklik lagi.
**Sources** membuka rujukan yang dipakai untuk menyusun profil.
Dalam All keys, Japanese Pop / Rock memakai maj7, m7, dominant7 dan augmented;
Japanese Math Rock memakai maj9, m9, dominant7 dan sus2; Shoegaze memakai add9,
m7, sus2 dan sus4. In key membatasi extension diatonik ke nada scale yang
sesuai, dengan pengecualian borrowed/applied yang dijelaskan secara terpisah.
Kontrol Seventh chords berlaku pada profil General.

Japanese Pop / Rock menyediakan jalur Royal Road **IV–V–iii–vi** dan warna
chromatic mediant. Gerak chord chromatic tidak otomatis mengubah key proyek.
Penelitian Royal Road serta lagu pembuka anime mendukung contoh hubungan ini;
keduanya tidak menyatakan semua musik Jepang mengikuti satu formula.

Japanese Math Rock mengacu pada pendekatan Ichika yang menggabungkan bass,
harmoni dan melodi dengan pengaruh piano. Wawancara resminya serta contoh
tuning Ethereal yang membentuk Dmaj7 menjadi acuan untuk warna extended chord
dan penempatan suara. Cabang kejutan memakai hubungan nada bersama dan gerak
suara; pilihan algoritma ini adalah interpretasi untuk eksplorasi, bukan
transkripsi lagu Ichika atau aturan universal math rock.

Shoegaze mengutamakan kemungkinan mempertahankan nada bersama. Wawancara
Slowdive dan Kevin Shields mendukung eksplorasi alternate tuning, drone dan
chord yang ditemukan melalui pendengaran. Kosakata sus/add9/seventh pada
diagram merupakan pilihan desain dari pendekatan tersebut. Audition memainkan
harmoni dengan suara bersih; tapping, meter tak beraturan, tuning gitar,
distorsi dan lapisan produksi tetap menjadi keputusan pemain.

Setiap chord yang dipilih juga menampilkan **guitar tab**. Pilih tuning
**Standard** (E–A–D–G–B–e) atau **Ichika Ethereal** (D–A–C#–F#–C#–D), lalu
telusuri posisi voicing yang tersedia. Angka adalah fret, `0` berarti senar
terbuka dan `x` berarti senar dimute. Baris tab paling atas adalah senar nomor 1;
diagram fret menaruh senar nomor 6 di kiri. Pencarian mempertahankan nada chord dan
membatasi rentang fret untuk menemukan posisi yang ringkas. Tab merupakan
voicing chord untuk dipelajari, bukan tab riff atau gerakan tapping Ichika.

Panah menunjukkan hubungan yang terarah. Jalur aktif dibuat lebih terang,
sementara hubungan lain dapat dilihat untuk menemukan percabangan dan siklus.
Panel penjelasan menyebut alasan perpindahan: fungsi harmoni, resolusi dominant,
gerak akar turun fifth, nada bersama, voice leading yang dekat, atau modal
mixture. Hubungan ini merupakan kemungkinan kontekstual, bukan persentase
ketepatan, kewajiban mengikuti teori, atau daftar seluruh chord yang mungkin.

Contoh jalur: Dm → G7 → C adalah ii–V–I dalam C major. E7 → Am memakai dominant
dari A minor; dalam konteks C major, E7 dapat dibaca sebagai V/vi. C → C+ → F
merupakan perubahan chromatic yang dekat: C tetap, E bergerak ke F dan G# ke A.
Tanda `+` berarti augmented triad (root, major third, augmented fifth),
bukan augmented-sixth chord. G7 adalah dominant seventh, berbeda dari Gmaj7.

Pilihan chord membentuk jalur sementara yang dapat dimainkan dengan **Play path**.
Jalur boleh kembali ke chord yang pernah dipilih. **Stop** atau menutup popup
menghentikan hanya suara Chord Map. Selama popup terbuka, keyboard tidak mengedit
clip yang ada di belakangnya. Pilihan dan suara tidak menambahkan track,
mengubah MIDI sumber, memindahkan transport atau menambah Undo proyek.

Suara dijadwalkan oleh sample clock pada bus synth sementara. Volume mengikuti
master proyek. Rekaman/count-in dan export membatasi audition agar suara
eksplorasi tidak masuk ke take. Jika audio engine belum aktif, diagram tetap
dapat dijelajahi; pilih perangkat output di Audio untuk mendengar chord.

Diagram referensi pengguna tidak disertai legenda atau identitas pembuat.
Circle of fifths, ii–V–I dan keluarga augmented dapat diidentifikasi dari label,
tetapi arti semua jenis garis pada diagram asli tidak diklaim diketahui.
Chord Map menggunakan hubungan yang dihitung dan dijelaskan sendiri.

Referensi teori:

- [Harmonic progression and function](https://musictheory.pugetsound.edu/mt21c/HarmonicProgression.html).
- [Secondary dominants](https://musictheory.pugetsound.edu/mt21c/AnalyzingSecondaryDominants.html).
- [Triad qualities](https://musictheory.pugetsound.edu/mt21c/TriadsIntroduction.html).
- [Diatonic modes](https://viva.pressbooks.pub/openmusictheory/chapter/diatonic-modes/).
- [Modal schemas](https://viva.pressbooks.pub/openmusictheory/chapter/modal-schemas/).
- [Substitutions and shared harmony](https://viva.pressbooks.pub/openmusictheorycopy/chapter/substitutions/).

Riset profil:

- [Maxwell Ramage, The Royal Road Progression in Japanese Popular Music (2023)](https://academic.oup.com/mts/article-abstract/45/2/238/7224663).
- [Joy Li, Modulation and Chromatic Mediants (2026)](https://www.mtosmt.org/issues/mto.26.32.1/mto.26.32.1.li.html).
- [Ichika Nito, wawancara di situs resmi](https://ichikanito.com/pages/history-of-ichika-nito).
- [Ichika Nito dan Hayato Sumino, pembahasan bunyi dan frasa](https://niewmedia.com/en/specials/2603ichikanito_edokd_wra2t/5/).
- [Tuning Ethereal Ichika dan Dmaj7](https://www.guitarworld.com/news/ethereal-tuning-is-officially-a-thing-and-it-sounds-amazing).
- [Neil Halstead dan Christian Savill, wawancara Slowdive](https://reverb.com/news/slowdive-interview).
- [Christian Savill, ringing drone tunings](https://www.guitarworld.com/features/slowdive-christian-savill-everything-is-alive).
- [Kevin Shields, wawancara KEXP](https://kexp.org/read/2021/11/4/interview-with-kevin-shields-of-my-bloody-valentine/).
