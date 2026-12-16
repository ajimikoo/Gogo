# Selat 05 · Gerak dan pengukuran

Kontrak S01 mencakup bentuk, input dan penghentian kerja. Angka adalah target penyetelan awal, bukan hasil benchmark. Gunakan Windows.UI.Composition dan spring yang sudah ada di [compositor](../../src/ui/island_compositor.cpp#L476). Jangan menerjemahkan durasi CSS langsung menjadi Period spring.

| Pemicu | Respons | Sasaran |
|---|---|---|
| Pointer memasuki bentuk solid | Dispatch segera dari Win32, batalkan penutupan | Tanpa debounce masuk. Gerak pertama dalam dua refresh pada kondisi stabil |
| Buka | Lebar dan tinggi menuju target bersama, pusat X dan tepi atas tetap | Stabil 320–440 ms, overshoot ≤2% dari delta |
| Keluar | Pertahankan HOVER_CLOSE_MS 80 ms, kecuali pin, fokus panel atau drag | Stabil 240–360 ms sesudah tenggat. Masuk ulang membatalkan tenggat |
| Balik arah | Retarget nilai presentasi sekarang, jaga kontinuitas kecepatan bila tersedia | Tidak melompat ke endpoint lama. Setelah stabil galat ≤1 px |
| Mode atau sesi | Hanya konten bergeser 18 atau 38 DIP sesuai arah dengan fade. Header tetap | 260–390 ms, aksi terakhir menang |
| Lirik, agenda, pesan, berkas | Fade dan naik 7 DIP, urutan antarbaris 35 ms, maksimal 65 ms | 180–320 ms, jangan ulangi saat tick tanpa perubahan |
| Fokus, cuaca, baterai, grafik | Jarum mengikuti waktu monotonik, awan subtil, bar dan grafik muncul sekali | 0,55–0,58 detik untuk pengungkapan data. Hindari loop dekoratif pada desktop statis |

## Invarian

Satu state machine menentukan target. Cocokkan hit test dengan kontur yang sedang terlihat, bukan batas akhir. Tolak klik pada kontrol tersembunyi. Jangan pindahkan fokus foreground saat hover. Hormati animasi Windows nonaktif dan reduced motion melalui perubahan langsung tanpa overshoot atau slide. Hentikan timer dekoratif saat tersembunyi, dikunci, tertutup fullscreen atau minim gerak. Kedipan demo dan waveform tidak boleh memaksa redraw idle.

## Protokol pengujian

1. Rekam SHA, OS, GPU, DPI, refresh aktual, skala, mode daya dan build Release. Bandingkan sebelum/sesudah pada mesin sama. Uji minimal 30 siklus per bentuk pada 60 Hz. Ulangi 120/144 Hz bila perangkat tersedia. Tandai kombinasi belum diuji.
2. Uji masuk, keluar 40 ms lalu kembali, keluar >80 ms, pembalikan saat 25/50/75% transisi, pergantian DPI, pin dan fullscreen. Uji deterministik dengan jam simulasi. Periksa visual slow motion terpisah dari benchmark.
3. Rekam input ke perubahan pertama dan interval presentasi p50/p95/p99 selama gerak dengan trace compositor/DWM bila tersedia. Periode layar 16,67/8,33/6,94 ms. Sasaran p95 ≤1,25 periode dan laporkan jumlah interval >1,5 periode. Pisahkan waktu dispatch CPU dari presentasi nyata. Jika alat hanya mengukur dispatch, tulis presentasi belum diukur.
4. Setelah stabil ukur 60 detik tanpa aktivitas, pisahkan update jam yang sah. Target nol redraw aplikasi ekstra, CPU rata-rata ≤0,1% kapasitas mesin dan private working set ≤20 MB menurut PRD utama. Catat regresi dan penyebab. Jangan klaim 60 FPS dari CTest atau video demo.
