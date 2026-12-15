# Kebijakan Keamanan · GogoIsland

## Komitmen Arsitektur v0.0.1

- Tidak membuka koneksi jaringan saat dijalankan maupun pembaruan latar belakang otomatis pada konfigurasi awal.
- Tidak meminta akses mikrofon, tidak menginstal keyboard/mouse hook global, dan tidak mengumpulkan telemetri.
- Tidak memuat plugin atau skrip eksternal.

## Pelaporan Kerentanan

Jika Anda menemukan celah keamanan (misalnya potensi pembajakan DLL, kesalahan region input yang menahan klik lintas proses, bug parsing atau verifikasi pembaruan pada M4+):

1. Jangan membuka issue publik yang memaparkan langkah eksploitasi aktif sebelum perbaikan tersedia.
2. Gunakan fitur **GitHub Security Advisories** (*Report a vulnerability*) pada repositori jika sudah diaktifkan oleh pemilik, atau hubungi pengelola repositori secara langsung melalui kontak di profil GitHub pemilik.
3. Sertakan versi GogoIsland, build Windows, langkah reproduksi minimal, dan dampak yang teramati (samarkan data pribadi).
