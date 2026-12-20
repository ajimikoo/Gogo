# Handoff GogoIsland — Laguna v0.3.0

## Mulai di sini

Target pengguna adalah menyamakan UI dan interaksi aplikasi Windows native dengan mockup Laguna. **Pekerjaan belum mencapai kesamaan visual 1:1.** Ukuran 20 state sudah cocok pada skala 100%. Prioritas berikutnya adalah mengurangi perbedaan visual tanpa mengubah ukuran, posisi tengah, atau perilaku idle yang sudah diuji.

Workspace saat handoff berada di `D:\GogoIsland`, branch `release/v0.3.0`, HEAD `ddd8b62`. Perubahan implementasi masih di working tree dan belum di-commit. Checkout HEAD saja tidak memuat hasil ini. Jalankan `git status --short` dan `git diff --stat` sebelum mengedit. Periksa juga file baru yang belum dilacak Git, termasuk laporan, handoff ini, `tests/laguna.rs` dan `tools/laguna-compare.cjs`.

**Lindungi pekerjaan pengguna.** Empat file yang dimodifikasi di `docs/design/` serta `README.md` dan `NOTIFICATIONS.md` yang belum dilacak sudah ada sebelum implementasi. Jangan menimpa, membersihkan, atau mengubah referensi untuk meloloskan perbandingan. Jangan menaikkan versi atau membuat tag tanpa instruksi pemilik.

## Acuan dan batas teknis

1. Baca [AGENTS.md](../../AGENTS.md), [ADR-001](ADR-001-renderer.md), [arsitektur](ARCHITECTURE.md), dan [motion](MOTION.md).
2. Jalankan [mockup HTML](../design/gogoisland_apple_mockup.html). Baca [indeks desain](../design/README.md), [sistem desain](../design/DESIGN_SYSTEM.md), [spesifikasi UI](../design/UI_UX_SPEC.md), [motion](../design/MOTION_GUIDELINES.md), dan [notifikasi](../design/NOTIFICATIONS.md). Jika dokumen dan HTML berbeda, ikuti perilaku HTML yang terukur selama sesuai ADR. Catat alasannya.
3. Baca [laporan Laguna dan tabel 20 state](LAGUNA.md). Brief asli di mesin ini tersimpan di `C:\Users\ajimiko\.codex\attachments\356afdea-2c98-43b0-aa59-215bfd91139a\Pasted text.txt`.

Pertahankan Rust 2021, Win32 nonactivating, Windows.UI.Composition, D3D11, D2D, DirectWrite dan Settings Win32. Chrome hanya dipakai untuk mengukur referensi. Hindari runtime web, renderer kedua, rasterisasi CPU shell per frame, polling idle, telemetri dan izin mikrofon.

## Peta implementasi

| Area | Lokasi dan keputusan |
|---|---|
| Layout dan input | `src/core/layout.rs`, `src/shell/{geometry,interaction}.rs`, `src/app/input.rs`. Body di tengah, shoulder notch 14 DIP per sisi. Lebar mic aktif 172 dan mute 206 menjadi 200 dan 234 termasuk shoulder. DirectWrite mengukur label dengan cache berdasarkan teks, ukuran dan bobot. |
| Halaman dan status | `src/runtime/registry.rs`, `src/widgets/`, `src/core/{model,state_machine}.rs`. Hanya Music dan Pomodoro tampil di picker. Device memasok HUD dan indikator. Countdown terlihat berubah setiap detik dan mendahului charging. |
| Konten | `src/app/widgets.rs`, `src/ui/`, `src/render/compositor/{widgets,components,content}.rs`. Compact tiga region, tanggal dan jam terpisah di header Expanded, lyrics bertumpuk di bawah 650 DIP. Empat pilihan material di Settings. |
| Gerak | `src/core/motion.rs`, `src/render/compositor/{shell,region,mod}.rs`. Saat target berubah, model mengambil posisi dan kecepatan gerak yang sedang berlangsung. Compositor menjalankan keyframe. Jaga keselarasan dengan kontur hit-test. |
| Bukti | `src/app/audit.rs`, `tests/laguna.rs`, `tests/core_tests.rs`, `tools/laguna-compare.cjs`. Data contoh capture tidak membuktikan integrasi perangkat nyata. |

## Urutan kerja berikutnya

1. Mulai dari `04_expanded_music`. Bandingkan PNG native dengan berkas `-ref.png`, `-overlay.png`, dan `-diff.png` di folder perbandingan. Pisahkan perubahan waktu, artwork, posisi playback dan latar desktop dari selisih ikon, warna aksen, tipografi dan hover. Pertahankan 440 × 208 DIP dan pusat kontrol transport. Ulangi untuk Lyrics dan Pomodoro.
2. Periksa Frost Dark dan Frost Light yang masih memakai transparansi. Evaluasi blur native dan bayangan luar bersama clipping `SetWindowRgn`. Uji ulang click-through, termasuk sudut transparan dan saat shell bergerak.
3. Rekam pembalikan cepat frame demi frame untuk memeriksa ghosting. Pindahkan overlay antar monitor fisik dengan DPI berbeda. Ukur pemakaian GPU dan idle berdurasi panjang. Tes logika DPI belum membuktikan skenario desktop tersebut.
4. Verifikasi sumber event nyata sebelum memperluas integrasi. Panggilan masuk, durasi tersambung dan konfirmasi hemat daya masih berupa data uji. Aksi hemat daya membuka Settings Windows. Jangan menampilkan konfirmasi sukses tanpa sinyal OS.

## Verifikasi dan reproduksi

Hasil sesi implementasi mencakup 177 tes reguler dan 3 tes GPU lulus. Uji geometri mencakup 14 lebar dan skala 100–200%. Uji interupsi mencakup 120 perubahan target setiap 40 ms. Release melewati 1.000 siklus, 500 pembalikan, 0 rebuild dan 10 detik idle dengan 0 render serta 0 present. Benchmark 32/32 valid bersifat sintetis.

Jalankan dari root pada desktop Windows interaktif setelah perubahan kode.

```powershell
cargo fmt --all -- --check
cargo check --locked
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
cargo test --locked --lib -- --ignored --test-threads=1
.\build.ps1 -Config Release -Package
```

Bukti lokal berada di `artifacts/laguna/` dan tidak masuk Git. Simpan salinan hasil lama sebelum membuat ulang karena nama file dipakai kembali. Contoh ini mengasumsikan DPI 100%, Node.js dan Chrome tersedia.

```powershell
$root = Join-Path $PWD 'artifacts\laguna'
$native = Join-Path $root 'native'
New-Item -ItemType Directory -Force -Path $native | Out-Null
$previous = $env:GOGO_VISIBLE_SNAPSHOTS
try {
    $env:GOGO_VISIBLE_SNAPSHOTS = '1'
    $process = Start-Process -FilePath .\build\GogoIsland.exe -ArgumentList '--snapshot-dir', $native -RedirectStandardError (Join-Path $root 'capture.log') -WindowStyle Hidden -Wait -PassThru
    if ($process.ExitCode -ne 0) { throw 'Capture gagal' }
} finally {
    $env:GOGO_VISIBLE_SNAPSHOTS = $previous
}
Select-String -Path "$root\capture.log" -Pattern 'dpi=|source='
node tools/laguna-compare.cjs 1
```

Sesuaikan argumen skala dengan `dpi=` di log. Pastikan sumber gambar `WgcLiveWindow`. Gunakan `--reuse` hanya bila skala dan HTML sama dengan referensi tersimpan. Hasil terakhir berisi 29 capture native dan 20 pasangan di `comparison/results.json`. Ukuran native berasal dari log layout. Selisih pusat 0 px diukur pada satu garis horizontal interior, sehingga belum membuktikan simetri semua piksel atau semua frame.

## Build terakhir yang diperiksa

| File lokal | SHA-256 |
|---|---|
| `build/GogoIsland.exe` | `C27DC474B7AA1EEC7627D44A72CD777335F582BED1149D769C23764E1094A8B4` |
| `build/GogoIsland.zip` | `03592245364210284E390004C03278D5DE6107162585F1FB39DAD3571BA16BEF` |
