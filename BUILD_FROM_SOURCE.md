# Build dari Sumber · GogoIsland (C++20 Native Windows)

## Prasyarat

- Windows 10 atau Windows 11 x64
- Visual Studio 2022 Build Tools (atau Visual Studio) dengan workload **Desktop development with C++** (`MSVC v143 x64`), **Windows 10/11 SDK** (termasuk header `C++/WinRT`), serta **CMake** & **Ninja** bawaan installer VS.
- **Tidak ada dependensi pustaka eksternal/NuGet/vcpkg**: seluruhnya memakai API sistem Windows (`Win32`, `C++/WinRT`, `Windows.UI.Composition`, `Direct3D 11`, `Direct2D`, `DirectWrite`, `WIC`, `BCrypt`).

## Perintah Build, Tes Otomatis (`CTest`), dan Paket Portable

```powershell
powershell -ExecutionPolicy Bypass -File .\build.ps1 -Config Release -Package
```

Skrip di atas menjalankan secara otomatis:
1. Konfigurasi CMake x64 (`/std:c++20 /W4 /WX /O2 /GL /LTCG`)
2. Kompilasi `gogoisland_core`, `GogoIsland.exe`, `release_tool.exe`, dan target tes
3. `ctest --test-dir build --output-on-failure` (`core_tests` & `release_tool_tests`)
4. Pembuatan dan verifikasi paket portable (`dist/GogoIsland-v<VERSI>-windows-x64-portable.zip` + `dist/SHA256SUMS.txt`)

## Menjalankan Uji Interaktif & Tolok Ukur Lokal

```powershell
.\build\GogoIsland.exe
.\build\GogoIsland.exe --click-test --benchmark --static-secs 30 --report-file build\frames.txt
```

GogoIsland tidak mengunduh dependensi jaringan saat dikompilasi, tidak menyertakan WebView2, Tauri, atau komponen audio/mikrofon, dan saat dijalankan tidak membuka koneksi jaringan kecuali pencarian lirik opt-in ke `lrclib.net` yang hanya aktif ketika tombol **Lirik** dinyalakan.
