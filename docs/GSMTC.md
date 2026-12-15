# Rancangan integrasi musik untuk Sprint 02

GI-02, GI-03 dan GI-04 masih memakai simulasi lokal. Selesaikan pengujian M1 yang relevan sebelum menyatakan integrasi M2 lulus.

## Batas modul

- Pisahkan provider simulasi dan provider Windows di crate aplikasi. Gunakan simulasi hanya untuk opsi eksplisit dan QA. Saat akses media gagal, tampilkan keadaan tanpa sesi dan pertahankan tray.
- Binding yang dibutuhkan ada di sumber lokal windows 0.58.0. Evaluasi fitur Cargo `Media_Control`, `Foundation_Collections` dan `Storage_Streams` serta decoder lokal. Uji GNU dan MSVC sebelum mengubah versi dependensi.
- Jalankan RequestAsync pada worker WinRT. Dengarkan SessionsChanged dan CurrentSessionChanged. Mulai dengan GetCurrentSession, dukung pilihan pengguna melalui GetSessions dan kembali ke sesi sistem saat pilihan hilang. Jangan mengandalkan nama aplikasi sebagai ID sesi unik.
- Dengarkan MediaPropertiesChanged, TimelinePropertiesChanged dan PlaybackInfoChanged hanya untuk sesi terpilih. Simpan token dan cabut saat pindah sesi atau keluar. Callback hanya mengantrekan event. Thread UI memegang state dan gambar.

## Perintah dan data

- Pisahkan perintah pengguna dari konfirmasi pemutar. Kirim TryPlayAsync, TryPauseAsync, TrySkipNextAsync, TrySkipPreviousAsync dan TryChangePlaybackPositionAsync sesuai kemampuan sesi. Periksa hasil dan baca ulang status bila gagal. Jangan mengubah pemutar lain setelah perpindahan sesi.
- Ambil waktu melalui GetTimelineProperties dan status melalui GetPlaybackInfo. Proyeksikan posisi dengan jam monoton ketika bermain. Perbarui angka hanya saat panel terlihat. Hilangkan slider tanpa rentang seek yang valid.
- Beri nomor generasi baru saat sesi, lagu atau status tanpa sesi berubah. Buang metadata dan sampul yang terlambat. Baca Thumbnail dari stream lokal dengan batas byte dan dimensi, decode ke ukuran sasaran, simpan maksimal tiga sampul kecil di RAM. Ambil aksen dari thumbnail dengan fallback kontras. Jangan menyimpan riwayat ke disk.

## Verifikasi yang masih diperlukan

Uji dua pemutar, lagu berubah cepat, sesi ditutup, sumber tanpa seek, kegagalan akses, sampul rusak dan resume. Ukur private working set sebelum dan sesudah 30 pergantian lagu. Pastikan tidak ada mikrofon, koneksi otomatis atau callback tertinggal.
