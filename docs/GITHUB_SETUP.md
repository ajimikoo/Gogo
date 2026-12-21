# Pengaturan Manual Pemilik Repositori GitHub

Daftar pengaturan ini tidak dapat diubah oleh coding agent secara otomatis dan perlu diterapkan oleh pemilik repositori di halaman **Settings** GitHub setelah mendorong repositori:

1. **Branch Ruleset untuk `main` (tanpa mengunci pengelola tunggal):**
   - Aktifkan *Require a pull request before merging*.
   - **Jangan** mewajibkan persetujuan peninjau kedua (*Required approvals = 0* atau izinkan *Bypass list* untuk admin/pemilik) agar pengelola tunggal tidak terkunci.
   - Aktifkan *Require status checks to pass before merging* dan pilih:
     - `Validate Workflows (actionlint)`
     - `Build, Test & Verify Package (Windows x64)`
   - Aktifkan *Block force pushes* dan *Restrict deletions*.
   - Biarkan perlindungan `main` aktif; jangan pernah menonaktifkannya untuk rilis otomatis.

2. **Tag Protection Ruleset:**
   - Lindungi pola tag `v*` terhadap penghapusan (*Restrict deletions*) dan force-update agar tag rilis yang sudah terbit tidak pernah dipindahkan ke SHA lain.

3. **Environment `release-publish`:**
   - Buat Environment bernama `release-publish` di **Settings → Environments**.
   - Disarankan mengaktifkan *Required reviewers* (pemilik repositori) dan membatasi *Deployment branches* hanya ke `main` agar job publikasi tidak dapat dijalankan dari cabang lain dan selalu menunggu konfirmasi eksplisit.

4. **Izin `GITHUB_TOKEN` untuk `release-please.yml`:**
   - Di **Settings → Actions → General → Workflow permissions**, pilih *Read repository contents and packages permissions* sebagai bawaan (workflow meminta izin `write` hanya pada job yang membutuhkan).
   - **Wajib centang** *Allow GitHub Actions to create and approve pull requests* agar `release-please.yml` dapat membuka dan memperbarui *living Release PR* secara otomatis di `main`.
   - **Catatan pemicu workflow:** PR atau push yang dibuat dengan `GITHUB_TOKEN` bawaan tidak otomatis memicu event `pull_request` baru (pencegahan loop GitHub). Sebelum me-merge Release PR, jalankan ulang (*Re-run*) cek CI bila diperlukan — atau gunakan GitHub App / PAT sebagai secret jika ingin CI otomatis terpicu penuh.

5. **Label Repositori:**
   - Sinkronkan label standar dari [`.github/labels.yml`](../.github/labels.yml): `bug`, `enhancement`, `performance`, `accessibility`, `release`, serta `M0`–`M5`.
