# Pemberitahuan Pihak Ketiga · GogoIsland

Kode sumber GogoIsland dilisensikan di bawah **GPL-3.0-only** (lihat [`LICENSE`](LICENSE)).

Aplikasi native Windows C++20 ini **tidak membundel pustaka runtime atau paket pihak ketiga eksternal** — seluruh antarmuka dan perenderan memanggil API sistem operasi Windows secara langsung.

| Komponen | Peran | Status / Lisensi |
|---|---|---|
| Windows SDK & `C++/WinRT` (`Win32`, `Windows.UI.Composition`, `D3D11`, `DXGI`, `Direct2D`, `DirectWrite`, `WIC`, `BCrypt`) | API sistem Windows bawaan untuk jendela overlay, compositor GPU, teks, ikon, dan hash SHA-256 | Header SDK & DLL sistem Windows bawaan OS (tidak diredistribusikan ulang) |
| Font sistem Windows (`Segoe UI`) | Tipografi sistem operasi Windows bawaan | Hak cipta Microsoft Windows (bawaan OS) |
| Ikon dan aset merek GogoIsland | Lihat [`TRADEMARKS.md`](TRADEMARKS.md) | Hak cipta terpisah dari GPL-3.0-only |
