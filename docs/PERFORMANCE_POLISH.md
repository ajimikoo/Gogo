# GogoIsland · Laporan Sprint Performance & Motion Polish

**Tanggal:** 16 Desember 2026
**Stack:** 100% Native Windows C++20 (`MSVC`, `CMake/Ninja`, `Win32`, `Windows.UI.Composition`, `Direct3D 11`, `Direct2D`, `DirectWrite`, `C++/WinRT`, `GSMTC`, `WASAPI`)
**Mesin & Lingkungan Uji:** Windows `10.0.26300.0` x64 · `AMD Ryzen 5 7430U` (`12` logical CPUs) · `AMD Radeon (TM) Graphics` (Driver `31.0.21925.1001`) · `1920×1080 @ 60 Hz` · Scale `125%`
**Binary Release:** [`build/GogoIsland.exe`](../build/GogoIsland.exe) (`695.808` byte / `679,5 KiB`) · SHA-256 `E9B81BE44BEE4D8D04AFE1EE453135BA294DD25AAA37ABA72A11D522805956AB`

---

## 1. Perbandingan Before vs After (Baseline Audit Project Lead vs Hasil Sprint)

| Metrik | Baseline (`review-082218.txt` & `review-normal-60s.csv`) | Sesudah Sprint (Terukur 60 Hz) | Catatan & Metode Ukur |
|---|---:|---:|---|
| Ukuran Executable Release | `640,5 KiB` | **`679,5 KiB`** (`695.808 B`) | Tambahan modul `perf_metrics`, `benchmark_runner`, WTS/Power & async workers |
| **True Private Working Set** *(resident private pages)* | Tidak terpisah (`review-normal-60s.csv` ≈ `17,74–17,91 MiB`) | **`9,88–13,43 MiB`** (animasi/idle); **`14,59 MiB`** rata-rata idle 10 mnt *(maks `15,22 MiB`)* | `QueryWorkingSet()` (`Shared == 0`) — lolos target `≤ 20 MiB` dan stretch `≤ 15 MiB` (rata-rata) |
| **Private Committed Memory** *(`PrivateUsage`)* | `18,59 MiB` init / `15,96 MiB` post *(salah dilabeli WS)* | **`15,88–20,01 MiB`** (run) / **`19,93 MiB`** (akhir 10 mnt) | `PROCESS_MEMORY_COUNTERS_EX::PrivateUsage` |
| **Total Working Set** *(`WorkingSetSize`)* | Belum dilaporkan oleh exe | **`34,33–38,34 MiB`** (run) / **`40,1–45,2 MiB`** (live idle) | Termasuk shared DLL sistem D3D11/D2D/DWrite/WinRT (`~24–27 MiB` shared) |
| **Idle CPU %** *(normalized by 12 logical CPUs)* | `0,0065%` (eksternal) / `0,0000%` (static 30s) | **`0,0000%`** (eksternal 30,03s); **`0,0174%`** (`static_idle_paused` 30s); **`0,0347%`** (`static_compact_music` 15s) | `0,4668%` pada `idle_10min.csv` adalah overhead self-polling 1 Hz (`Toolhelp32Snapshot` + `PDH`) di dalam harness uji, bukan idle aplikasi |
| **Animation App CPU %** *(50 siklus / run)* | `0,1953%` | **`0,1628%` / `0,1628%` / `0,2344%`** *(3 run terpisah)* | Jauh di bawah target `≤ 0,5%` |
| **App GPU Engine Utilization %** *(50 siklus)* | Tidak diukur | **`0,000%` / `0,048%` / `0,042%`** | PDH `\GPU Engine(pid_<pid>_*)\Utilization Percentage` |
| **Handles & Threads** | `445–461` handles (eksternal 60s) | **`296–308` handles**, **`17–22` threads** (`303–305` handles stabil sepanjang 10 mnt) | Nol kebocoran handle & thread pasca warm-up |
| **Static Extra Commits (30s)** | `0` (saat paused saja) | **`0`** (`CompactMusic` aktif 15s) & **`0`** (`Idle` paused 30s, hanya +1 tick saat rollover `:00` menit jam) | Gelombang diam saat idle; timer `1s` seekbar dimatikan saat Compact |
| **Input → First Visible Change** | Belum diukur | **Notch:** `44,62 ms` (`2` refresh) · **Capsule:** `14,48 ms` (`1` refresh) | Probe piksel `BitBlt` langsung terhadap latar `#FFFFFF` pada `DwmFlush()` |
| **Visual Expand Settle Time** | Tidak dipisah (~`180 ms` via filmstrip lama) | **Notch:** `344,1 ms` · **Capsule:** `313,4 ms` | Masuk rentang target **`280–360 ms`** |
| **Visual Collapse Settle Time** | Tidak dipisah | **Notch:** `247,6 ms` · **Capsule:** `247,3 ms` | Masuk rentang target **`220–290 ms`** |
| **Overshoot Puncak Expand** | Tidak diukur (`ζ = 0,70` ≈ `4,6%` teoritis) | **Notch:** `2,36%` · **Capsule:** `2,61%` | Lolos target ketat **maksimal `3%`** |
| **Batch Completion (`WM_SETTLE_ANIM`)** | Expand `1028,6 ms` / Collapse `666,3 ms` | Expand Notch `877,0 ms`, Capsule `547,2 ms` / Collapse `746–747 ms` | Konvergensi ekor sub-0,001 DIP internal DWM `Spring` (dipisahkan dari visual settle) |
| **DWM `DwmFlush()` Interval (60 Hz)** | Med `16,568` / p95 `17,728` / p99 `18,488` / max `21,468 ms` | **Run 1–3:** Med `16,525–16,574` / p95 `17,747–17,794` / p99 `18,178–18,613` / max **`19,296–19,863 ms`** | Lebih konsisten di `~16,67 ms`; maks jauh membaik (`≤ 19,86 ms`) |

> [!NOTE]
> `DwmGetCompositionTimingInfo` pada Windows 11 Build `26300` dengan MPO/DirectComposition mengembalikan delta `c_refresh` / `c_frames_displayed` statis (`0`) tanpa trace ETW kernel istimewa, dan `Microsoft-Windows-Dwm-Core` ETW / PresentMon membutuhkan elevasi Administrator. Metrik frame cadence yang tidak bisa diverifikasi pada tingkat DWM MPO/ETW tersebut dilaporkan jujur sebagai `unavailable` oleh probe, dan tidak diklaim sebagai *actual displayed FPS*.

---

## 2. Bottleneck yang Ditemukan & Diperbaiki

1. **Kesalahan Metrik Memori (`PrivateUsage` vs Private Working Set):**
   `process_private_ws_mb()` sebelumnya membaca `PROCESS_MEMORY_COUNTERS_EX::PrivateUsage` (memori commit privat `~18 MiB`), bukan resident private working set (`~10–14,6 MiB`). Diperbaiki di [`src/platform/perf_metrics.cpp`](../src/platform/perf_metrics.cpp) dengan `QueryWorkingSet()` yang menghitung halaman `Shared == 0` dikali `dwPageSize`, dipisah tegas dari `PrivateUsage` dan `WorkingSetSize`.
2. **Loop Gelombang `AnimationIterationBehavior::Forever`:**
   [`src/ui/island_compositor.cpp`](../src/ui/island_compositor.cpp) sebelumnya menjalankan animasi 5 bar tanpa henti selama musik diputar walau tidak ada interaksi. Diganti sesuai [`DESIGN_SYSTEM.md`](../DESIGN_SYSTEM.md) dengan pose statis saat diam dan pulse terbatas `IterationCount(2)` hanya saat transisi/interaksi, serta dihentikan seketika pada status `Hidden`, `SessionLock`, `ScreenOff`, `Fullscreen`, atau `ReducedMotion`.
3. **Ekor `ScopedBatch` (`1028,6 ms`) & Overshoot `> 3%`:**
   Spring lama memakai `DampingRatio 0,70–0,72` (~4,6% overshoot teoritis), memanggil `StartAnimation` ulang bahkan untuk properti konstan (`TopGap`, `Shoulder`, `EarOpacity`, `IdleY`), dan menumpuk `SpringVector3Animation` pada layer konten bertunda (`controls_layer_` `DelayTime 80 ms`). Diperbaiki dengan:
   - Cache target properti skalar (`prop_targets_`) untuk melewati animasi properti yang tidak berubah.
   - Kalibrasi pegas shell (`Expand` `Width` `44 ms / ζ 0,78`, `Height` `50 ms / ζ 0,83`; `Collapse` `Width` `43 ms / ζ 0,87`, `Height` `40 ms / ζ 0,88`) sehingga *visual settle* tepat di `313–347 ms` (expand) dan `246–248 ms` (collapse) dengan overshoot `2,36–2,61%`.
   - Layer isi (`tabs_layer_`, `meta_layer_`, `controls_layer_`) menggunakan `CubicBezierEasingFunction` (`140–195 ms`) dan `use_from = false` agar pembalikan di tengah animasi tetap mulus tanpa melompat kembali ke ujung.
4. **Blocking I/O & DDC/CI pada UI Thread:**
   - `save_config_to_path()` di UI thread diganti [`AsyncSettingsWriter`](../src/platform/settings_store.hpp) (worker thread tunggal, debounce `250 ms`, coalescing event beruntun, penulisan atomik `.tmp` + `MoveFileExW`, dan `flush_and_stop()` wajib pada `WM_DESTROY`/`WM_ENDSESSION`).
   - `DeviceBridge` ([`src/platform/device_bridge.cpp`](../src/platform/device_bridge.cpp)) dipindah ke satu worker thread COM khusus sehingga `GetMonitorBrightness` / `\\.\LCD`, rebind endpoint audio `eRender`, dan perintah volume/mute (dengan coalescing drag/wheel dan pelestarian klik mute) tidak pernah memblokir thread UI.
5. **Efisiensi Musik, Proyeksi Timeline & Aturan Idle:**
   - Progress musik sekarang dihitung dengan proyeksi jam monotonik (`project_position_sec()` di [`src/core/model.hpp`](../src/core/model.hpp) & `LastUpdatedTime` di [`src/platform/gsmtc_bridge.cpp`](../src/platform/gsmtc_bridge.cpp)).
   - `TIMER_PLAYBACK` (`1000 ms`) di [`src/ui/win_host.cpp`](../src/ui/win_host.cpp) hanya aktif saat tab `Musik` pada panel `Expanded` terlihat (`can_seek` dan sedang diputar); `CompactMusic` berjalan dengan **0 timer progress**.
   - Media yang dijeda kini mematuhi [`PRD.md`](../PRD.md): tetap terbuka jika panel sedang aktif, lalu kembali ke `Idle` (atau `Hidden` bila `hide_when_idle` aktif) setelah panel/HUD ditutup.
   - `GsmtcBridge` menambah LRU cache RAM terikat maksimal `3` sampul (`<= 96×96` BGRA).
6. **Manajemen Daya & Sesi Windows:**
   [`src/ui/win_host.cpp`](../src/ui/win_host.cpp) kini mendaftarkan `WTSRegisterSessionNotification` (`WM_WTSSESSION_CHANGE` lock/unlock), `RegisterPowerSettingNotification` (`GUID_CONSOLE_DISPLAY_STATE` layar mati/nyala), `PBT_APMSUSPEND` / `PBT_APMRESUMESUSPEND`, dan `SPI_GETCLIENTAREAANIMATION` (termasuk penghentian animasi langsung di tengah transisi lewat `stop_all_animations()`).

---

## 3. Perubahan Arsitektur (P2)

- **`gogoisland_core` murni C++20:** `settings_store.{hpp,cpp}` dikeluarkan dari target `gogoisland_core` pada [`CMakeLists.txt`](../CMakeLists.txt), sehingga `gogoisland_core` kini nol dependensi Win32 (`shell32`/`ole32` dihapus dari `gogoisland_core`).
- **Pemisahan modul terukur:**
  - [`src/platform/perf_metrics.{hpp,cpp}`](../src/platform/perf_metrics.hpp): pengukuran memori, resource proses, timing DWM, dan monitor PDH GPU.
  - [`src/ui/app_controller.hpp`](../src/ui/app_controller.hpp) & [`src/ui/benchmark_runner.{hpp,cpp}`](../src/ui/benchmark_runner.cpp): memisahkan runner benchmark/probe klik/snapshot dari host pesan [`src/ui/win_host.cpp`](../src/ui/win_host.cpp).

---

## 4. Verifikasi & Artifact Pengujian

Seluruh pengujian berikut dijalankan setelah build Release final (`build.ps1 -Config Release -Package`):

1. **Automated Tests (`CTest` & `core_tests.exe`):**
   - `ctest --test-dir build --output-on-failure`: `2/2 Passed` (`core_tests` `0.05s`, `release_tool_tests` `0.03s`).
   - `gogoisland_core_tests.exe`: `All gogoisland_core_tests passed (8/8)` (termasuk proyeksi monotonik, paused idle rule, lock/screen-off, mid-flight reduced motion, debounced `AsyncSettingsWriter`, two-phase `cover_hash`).
2. **Click-through & Multi-Run Benchmark (terisolasi tanpa recording):**
   - Artifact laporan: [`build/performance-polish/bench_3runs.txt`](../build/performance-polish/bench_3runs.txt) & [`build/performance-polish/build_info.txt`](../build/performance-polish/build_info.txt).
   - `click_through_notch`: `pass=true` (`solid_is_overlay=true`, `transparent_edge_is_backdrop=true`, `margin_is_backdrop=true`).
   - `click_through_capsule`: `pass=true` (`solid_is_overlay=true`, `transparent_edge_is_backdrop=true`, `margin_is_backdrop=true`).
   - `half_cycle_reversal_ok=true`, `rapid_hover_dwell_ok=true`, `reduced_motion_midflight_snap=true`.
3. **Evaluasi Visual Normal & `0.25x` Slow-Motion (sesi terpisah):**
   - Normal (`15` PNG): [`build/performance-polish/snapshots_normal/`](../build/performance-polish/snapshots_normal/report.txt) (`film_expand_{050,120,200,300}ms`, `film_reverse_midcollapse`, `film_reverse_reopen_90ms`, Notch/Capsule atas latar `#FFFFFF`).
   - Slow-motion `0.25x` (`15` PNG): [`build/performance-polish/snapshots_025x/`](../build/performance-polish/snapshots_025x/report.txt).
4. **Uji Idle 10 Menit Pasca Warm-up 2 Menit + Uji Idle Eksternal:**
   - Ringkasan & log 1 Hz `600` baris: [`build/performance-polish/idle_10min_summary.txt`](../build/performance-polish/idle_10min_summary.txt) & [`build/performance-polish/idle_10min.csv`](../build/performance-polish/idle_10min.csv).
   - Rata-rata Private Working Set selama 10 menit: **`14,59 MiB`** (maks `15,22 MiB`), handles **`303–305`**, threads akhir `17`, **10** commit reguler setiap batas `~60 s` pembaruan jam menit (`2` brief hover desktop oleh kursor teramati di detik `194–222`, selain itu `0` commit tambahan di luar rollover menit).
   - Pengukuran eksternal tanpa self-polling: [`build/performance-polish/external_idle_30s.txt`](../build/performance-polish/external_idle_30s.txt) -> `wall=30.03s`, **`cpu_delta=0s` (`0%`)**, `commit_mb=16.91`.
5. **Startup Non-Automated & Deteksi Sesi Aktif:**
   - Binary dijalankan langsung dengan `Spotify` dan `chrome` aktif di desktop (`ws_mb=46.66`, `commit_mb=20.16`, `handles=417`).

---

## 5. Keterbatasan yang Masih Tersisa (Belum Diuji)

- **Monitor 100 Hz / 144 Hz:** Panel perangkat uji hanya mendukung `60 Hz`; belum diubah/diuji pada `100 Hz` maupun `144 Hz`.
- **ETW Kernel / PresentMon per-aplikasi:** `Microsoft-Windows-Dwm-Core` ETW & PresentMon memerlukan hak Administrator sehingga *actual displayed FPS* per-swapchain Composition belum terukur secara independen di luar `DwmFlush()` + probe `BitBlt`.
- **Skenario Perangkat Fisik Tambahan:** Uji pemutaran GSMTC interaktif panjang lintas 30 lagu, perpindahan monitor fisik `100% ↔ 150%`, Windows 10, uji cabut-pasang daya laptop (perangkat uji memakai mode daya AC dan GPU terintegrasi), sleep/resume fisik, serta ketahanan 2 jam terus-menerus masih berstatus **belum diuji**.
