# Kebijakan Keamanan · Gogo

## Koneksi dan privasi

- Pemeriksaan pembaruan otomatis aktif secara bawaan. Gogo memeriksa rilis melalui GitHub. Anda dapat menonaktifkannya di Pengaturan > Tentang.
- Tombol **Lirik** mati secara bawaan. Saat diaktifkan, pencarian daring dapat berjalan jika berkas `.lrc` lokal tidak ditemukan, dan hanya judul, artis, serta durasi lagu yang dikirim ke `lrclib.net` melalui HTTPS. Mematikan tombol tersebut membatalkan pencarian lirik.
- Tidak meminta akses mikrofon, tidak menginstal keyboard/mouse hook global, dan tidak mengumpulkan telemetri.
- Tidak memuat plugin atau skrip eksternal.

## Pelaporan Kerentanan

Jika Anda menemukan celah keamanan (misalnya potensi pembajakan DLL, kesalahan region input yang menahan klik lintas proses, bug parsing atau verifikasi pembaruan):

1. Jangan membuka issue publik yang memaparkan langkah eksploitasi aktif sebelum perbaikan tersedia.
2. Gunakan fitur **GitHub Security Advisories** (*Report a vulnerability*) pada repositori, atau hubungi pengelola repositori secara langsung melalui kontak di profil GitHub pemilik.
3. Sertakan versi Gogo, build Windows, langkah reproduksi minimal, dan dampak yang teramati (samarkan data pribadi).
