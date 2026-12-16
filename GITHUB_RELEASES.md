# GogoIsland · GitHub, CI dan rilis

## Label PR

Pilih satu label pada PR dari branch repositori ini ke main. Untuk versi 0.2.0, `release:patch` menghasilkan 0.2.1 dan `release:minor` menghasilkan 0.3.0. Bot menambahkan commit VERSION dan CHANGELOG.md ke branch PR dan menjalankan CI. Tunggu commit bot dan CI sebelum merge. Sinkronkan main terlebih dahulu bila PR rilis lain sudah masuk.

Tanpa label atau dengan `release:skip`, bot tidak menaikkan versi. Menghapus atau mengganti label membatalkan atau mengganti bagian otomatis. Beberapa label sekaligus menghasilkan kesalahan. Perubahan VERSION manual tetap mengikuti workflow rilis. PR dari fork tidak diubah. Untuk major, gunakan persiapan manual dengan bukti M5.

## Versi dan kanal

- Versi awal berada di berkas `VERSION` (`0.0.1` -> `0.1.0`). Tag dan judul GitHub memakai `v<VERSI>`. Jangan buat versi baru pada setiap commit, push, PR atau percobaan ulang.
- Ambil versi dari berkas `VERSION` melalui `CMakeLists.txt` (`cmake/version_generated.h.in`) dan sinkronkan ke `VS_VERSION_INFO` (`resources/app.rc`), About, `CHANGELOG.md`, dan `release_tool.exe`. Jangan pakai nomor run Actions sebagai versi produk.
- Selama M0–M5, kenaikan patch untuk perbaikan dan minor untuk fitur yang siap diuji. Contoh v0.0.1 → v0.0.2 → v0.1.0. Semua v0.x.y berstatus GitHub Pre-release, tanpa label Latest dan di luar kanal pembaruan stabil. GitHub Pre-release ditetapkan eksplisit meskipun nomor versi tidak memiliki akhiran beta.
- v1.0.0 menjadi rilis stabil pertama. Jangan pernah menaikkannya otomatis. Fitur roadmap v1.x dan v2.0 tidak menghambat v1.0.0.

## Workflow

| Berkas di .github/workflows | Pemicu | Pekerjaan |
|---|---|---|
| ci.yml | pull_request dan push ke main | Build dan pengujian di Windows x64, tanpa membuat tag atau release |
| prepare-version.yml | workflow_dispatch dari main | Pilihan initial, patch, minor atau stable. Hitung versi berikut, perbarui versi, lockfile dan changelog melalui PR. initial memakai 0.0.1 jika belum ada tag |
| pr-version.yml | pull_request ke main dari repo yang sama atau workflow_dispatch dari main | Siapkan versi 0.x pada branch PR menggunakan skrip dari main |
| release.yml | Perubahan VERSION 0.x di main atau workflow_dispatch manual | Validasi versi, uji ulang, build dan kemas dari SHA pemicu, verifikasi artefak, buat tag, unggah aset dan terbitkan GitHub Release |
| maintenance.yml | Seminggu sekali dan manual | Cek kebijakan lisensi, workflow, dan integritas repositori |

### CI

Gunakan toolchain MSVC v143 x64 (Visual Studio 2022 + Windows 10/11 SDK + CMake/Ninja) dengan `/std:c++20 /W4 /WX`. Pisahkan tes murni (`ctest`) dari tes UI yang membutuhkan desktop interaktif. Terapkan batas waktu dan batalkan run lama hanya untuk cabang PR yang sama.

```powershell
powershell -ExecutionPolicy Bypass -File .\build.ps1 -Config Release -Package
ctest --test-dir build --output-on-failure
```

Tambahkan validasi YAML dengan actionlint, tes skrip versi dan validasi isi paket. Unggah hasil CI sementara untuk diagnosis. Jalankan kembali tes di PR persiapan versi. Jangan mengandalkan PR yang dibuat dengan GITHUB_TOKEN untuk otomatis memicu seluruh workflow. Bila izin pembuatan PR atau pemicu terbatas, hasilkan patch dan instruksi untuk membuka PR secara manual. Jangan menonaktifkan perlindungan main.

### Publikasi

1. Gunakan simulasi sebagai nilai awal. Simulasi membangun dan menampilkan rencana tanpa menulis tag atau rilis. Jalur publikasi memerlukan pemilihan eksplisit oleh maintainer. Batasi satu publikasi aktif tanpa membatalkan run yang sedang mengunggah.
2. Validasi input sebagai tiga bilangan tanpa nol pembuka, cocok dengan manifest, lebih tinggi secara numerik dari versi terbit terakhir, SHA berasal dari main, dan belum ada tag yang berbeda. Tolak lompatan ke versi stabil sebelum gerbang M5. Semua build, checksum, catatan dan tag harus menunjuk commit yang sama.
3. Build bersih pada Windows x64. Untuk v0.0.1, buat GogoIsland-v0.0.1-windows-x64-portable.zip berisi EXE, lisensi, pemberitahuan, petunjuk dan batasan prototipe. Sertakan sumber sesuai commit dan petunjuk build. Mulai M4 sertakan installer per pengguna dan manifest pembaruan bertanda tangan. Buat SHA256SUMS.txt setelah penandatanganan dan pengemasan. Hash saja tidak memenuhi GI-15.
4. Uji ekstraksi, nama, ukuran, arsitektur dan checksum. Untuk publikasi, buat tag pada SHA yang diuji, kemudian draft GitHub Release dari tag terverifikasi. Lampirkan semua aset dan cek kembali daftar serta checksum unduhan. Gunakan satu workflow untuk menghindari ketergantungan pada event push dari token Actions.
5. Terbitkan draft hanya setelah validasi lengkap. Catatan rilis memuat fitur yang berfungsi, simulasi, masalah diketahui, cara memasang dan tautan sumber. Jika unggahan gagal, biarkan draft. Lanjutkan hanya bila tag, SHA dan aset yang sudah ada cocok. Jangan menimpa rilis publik. Perbaikan setelah publikasi mendapat versi baru.

### Gerbang stabil

Wajibkan laporan M5 dengan hasil GI-01 hingga GI-15 pada kandidat yang sama, bukti Windows 10/11, uji instalasi dan pembaruan, hasil performa, keputusan atas penyimpangan dan persetujuan eksplisit maintainer. Kaitkan bukti ke SHA dan hash artefak kandidat melalui laporan terpisah. Promosikan artefak yang sudah diuji. Bila SHA atau hash berubah, ulangi pengujian. Tolak stabil jika bukti hilang, berstatus tertunda atau gagal. Tandai v1.0.0 sebagai Latest hanya setelah semua syarat lulus.

## Kelengkapan GitHub

- README dengan status prototipe, screenshot Concept 02 berlabel konsep, unduhan pra-rilis, build dari sumber, roadmap, privasi dan lisensi. Tambahkan CHANGELOG, CONTRIBUTING, SECURITY, CODE_OF_CONDUCT, LICENSE GPL-3.0-only dan pemberitahuan aset pihak ketiga.
- Form issue bug meminta versi, Windows, skala DPI, monitor, langkah reproduksi dan hasil yang diharapkan. Minta penyamaran data pribadi. Tambahkan form usulan fitur dan template PR dengan GI terkait, bukti tes dan dampak performa.
- Dependabot mingguan untuk GitHub Actions. Gunakan label bug, enhancement, performance, accessibility, release dan milestone M0–M5. Jangan mengarang nama tim untuk CODEOWNERS.
- Dokumentasikan pengaturan pemilik repo untuk pemeriksaan wajib, pembatasan penghapusan tag rilis, environment publikasi, aturan main dan izin pembuatan PR. Hindari kewajiban persetujuan kedua yang mengunci pengelola tunggal.
- Beri izin baca sebagai standar. Batasi izin tulis ke job persiapan PR dan publikasi sesuai kebutuhan. Jangan berikan kunci penandatanganan ke PR. Pin action ke SHA commit yang telah diverifikasi.
- Uji kegagalan untuk versi duplikat, urutan 0.0.9 ke 0.0.10, tag salah SHA, hash rusak, pembatalan unggah, rilis stabil prematur, pengulangan run dan jalur simulasi tanpa perubahan remote.

Rujukan implementasi: [GitHub Actions token](https://docs.github.com/en/actions/concepts/security/github_token), [gh release create](https://cli.github.com/manual/gh_release_create), [pengelolaan release](https://docs.github.com/en/repositories/releasing-projects-on-github/managing-releases-in-a-repository).
