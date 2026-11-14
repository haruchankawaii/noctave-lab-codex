# BBC Orchestra dan beberapa instance VST3

Versi 0.23.1 memperbaiki pemuatan BBC kedua setelah editor BBC pertama dibuka.
Versi lama membuat thread UI native baru untuk setiap instance. BBC kedua dapat
tertahan saat inisialisasi, sementara worker audio menunggu dan buffer output
habis, termasuk ketika transport sudah Stop.

Semua controller, editor, pemuatan dan pelepasan VST kini dimiliki satu thread
UI native yang tetap hidup selama aplikasi berjalan. Message pump tetap berjalan
ketika editor ditutup. Processor setiap track tetap merupakan instance terpisah;
memilih preset di BBC kedua tidak mengganti preset BBC pertama. Ini mengikuti
[kontrak thread VST3](https://steinbergmedia.github.io/vst3_dev_portal/pages/Technical%2BDocumentation/API%2BDocumentation/Index.html#vst-3-threading-model).

Pada playback live, pembuatan sampler dan pemulihan preset berlangsung di
background. Worker terus memasok audio track lain selama instrument dimuat.
Editor otomatis dibuka setelah instance siap. Hasil loading yang sudah diganti,
dihapus atau berasal dari proyek sebelumnya dibuang. Kegagalan ditampilkan
sekali; drag ulang instrument yang sama dapat mencoba lagi. Mengubah fader
tidak mengulang pemuatan yang gagal.

Simpan proyek dan buka `dist/Open DAW 0.23.1.cmd`. Drag BBC ke track MIDI pertama,
pilih suaranya dalam editor, lalu drag BBC lagi ke track MIDI kedua dan pilih
suara track tersebut. Counter output underrun adalah jumlah sejak stream audio
dibuka; angka lama tidak berkurang setelah gangguannya berhenti.

Verifikasi memakai loader yang sengaja ditahan saat Stop, pengujian pembatalan
dan retry, serta dua instance BBC asli dengan editor tersembunyi. Kedua instance
menghasilkan audio finite; menutup BBC kedua mempertahankan suara BBC pertama.
Fixture native tidak menampilkan jendela dan tidak mengubah preset pengguna.

Uji callback fisik dengan dua BBC juga lulus pada ASIO4ALL 44,1 kHz/128 frame
dan WASAPI 48 kHz/480 frame aktual. Output hardware disenyapkan dan sumber DSP
diukur sebelum mute. Underrun tambahan adalah 0 ketika instance kedua dimuat,
serta pada kondisi Stop dan Play masing-masing lima detik. Ini hasil fixture
dua BBC pada komputer ini, bukan jaminan untuk setiap jumlah track atau DSP.

Pemuatan background tidak dapat menjamin setiap plugin eksternal memenuhi
deadline audio. Sample streaming, jumlah suara, DSP dan period perangkat tetap
memengaruhi kapasitas sistem. Buffer perangkat dan format MIDI tidak diubah
oleh perbaikan ini.
