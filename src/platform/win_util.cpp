#include "win_util.hpp"
#include "perf_metrics.hpp"

#include <psapi.h>
#include <shellscalingapi.h>
#include <wincodec.h>
#include <winrt/base.h>

#include <algorithm>
#include <cmath>
#include <cstdio>
#include <vector>

namespace gogo::platform {

namespace {

float query_dpi_scale_for_monitor(HMONITOR mon, HWND fallback_hwnd) {
    using GetDpiForMonitorFn = HRESULT(WINAPI*)(HMONITOR, MONITOR_DPI_TYPE, UINT*, UINT*);
    static auto fn = []() -> GetDpiForMonitorFn {
        HMODULE mod = GetModuleHandleW(L"shcore.dll");
        if (!mod) mod = LoadLibraryW(L"shcore.dll");
        return mod ? reinterpret_cast<GetDpiForMonitorFn>(GetProcAddress(mod, "GetDpiForMonitor")) : nullptr;
    }();
    UINT dx = 96, dy = 96;
    if (mon && fn && SUCCEEDED(fn(mon, MDT_EFFECTIVE_DPI, &dx, &dy)) && dx > 0) {
        return static_cast<float>(dx) / 96.0f;
    }
    UINT dpi = fallback_hwnd ? GetDpiForWindow(fallback_hwnd) : GetDpiForSystem();
    if (dpi == 0) dpi = 96;
    return static_cast<float>(dpi) / 96.0f;
}

MonitorInfoDip make_monitor_info(HMONITOR mon, const MONITORINFOEXW& mi, HWND fallback_hwnd) {
    MonitorInfoDip out{};
    out.hmon = mon;
    out.mon_rect = mi.rcMonitor;
    out.device_name = mi.szDevice;
    out.dpi_scale = query_dpi_scale_for_monitor(mon, fallback_hwnd);
    out.work_area = core::WorkAreaDip{
        static_cast<float>(mi.rcWork.left) / out.dpi_scale,
        static_cast<float>(mi.rcWork.top) / out.dpi_scale,
        static_cast<float>(mi.rcWork.right - mi.rcWork.left) / out.dpi_scale,
        static_cast<float>(mi.rcWork.bottom - mi.rcWork.top) / out.dpi_scale,
        static_cast<float>(mi.rcMonitor.left) / out.dpi_scale,
        static_cast<float>(mi.rcMonitor.right - mi.rcMonitor.left) / out.dpi_scale,
    };
    return out;
}

BOOL CALLBACK enum_mon_proc(HMONITOR mon, HDC, LPRECT, LPARAM lp) {
    auto* list = reinterpret_cast<std::vector<DisplayMonitorEntry>*>(lp);
    MONITORINFOEXW mi{};
    mi.cbSize = sizeof(mi);
    if (!GetMonitorInfoW(mon, &mi)) {
        return TRUE;
    }
    DisplayMonitorEntry e{};
    e.device_name = mi.szDevice;
    e.is_primary = (mi.dwFlags & MONITORINFOF_PRIMARY) != 0;
    e.info = make_monitor_info(mon, mi, nullptr);

    const int w = mi.rcMonitor.right - mi.rcMonitor.left;
    const int h = mi.rcMonitor.bottom - mi.rcMonitor.top;
    const int pct = static_cast<int>(std::lround(e.info.dpi_scale * 100.0f));
    wchar_t label[160]{};
    swprintf_s(
        label,
        L"%ls (%dx%d @ %d%%)%ls",
        mi.szDevice,
        w,
        h,
        pct,
        e.is_primary ? L" [Primary]" : L"");
    e.friendly_label = label;
    list->push_back(std::move(e));
    return TRUE;
}

} // namespace

std::vector<DisplayMonitorEntry> enumerate_monitors() {
    std::vector<DisplayMonitorEntry> list;
    EnumDisplayMonitors(nullptr, nullptr, enum_mon_proc, reinterpret_cast<LPARAM>(&list));
    return list;
}

MonitorInfoDip query_monitor_info(HWND hwnd) {
    HMONITOR mon = hwnd
        ? MonitorFromWindow(hwnd, MONITOR_DEFAULTTOPRIMARY)
        : MonitorFromPoint(POINT{0, 0}, MONITOR_DEFAULTTOPRIMARY);
    MONITORINFOEXW mi{};
    mi.cbSize = sizeof(mi);
    if (GetMonitorInfoW(mon, &mi)) {
        return make_monitor_info(mon, mi, hwnd);
    }
    MonitorInfoDip fallback{};
    fallback.dpi_scale = 1.0f;
    fallback.mon_rect = {0, 0, 1920, 1080};
    fallback.work_area = {0.0f, 0.0f, 1920.0f, 1032.0f, 0.0f, 1920.0f};
    return fallback;
}

MonitorInfoDip query_monitor_info_by_device(HWND hwnd, const std::wstring& monitor_device) {
    const auto mons = enumerate_monitors();
    if (!monitor_device.empty()) {
        for (const auto& m : mons) {
            if (m.device_name == monitor_device) {
                return m.info;
            }
        }
    }
    for (const auto& m : mons) {
        if (m.is_primary) {
            return m.info;
        }
    }
    if (!mons.empty()) {
        return mons[0].info;
    }
    return query_monitor_info(hwnd);
}

bool is_high_contrast_active() {
    HIGHCONTRASTW hc{};
    hc.cbSize = sizeof(hc);
    if (SystemParametersInfoW(SPI_GETHIGHCONTRAST, sizeof(hc), &hc, 0)) {
        return (hc.dwFlags & HCF_HIGHCONTRASTON) != 0;
    }
    return false;
}

bool is_system_reduced_motion_active() {
    BOOL client_anim = TRUE;
    if (SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, &client_anim, 0)) {
        return client_anim == FALSE;
    }
    return false;
}

core::Language detect_system_language() {
    const LANGID lang = GetUserDefaultUILanguage();
    return (PRIMARYLANGID(lang) == LANG_INDONESIAN) ? core::Language::Id : core::Language::En;
}

std::pair<uint8_t, uint8_t> current_local_hh_mm() {
    SYSTEMTIME st{};
    GetLocalTime(&st);
    return {static_cast<uint8_t>(st.wHour), static_cast<uint8_t>(st.wMinute)};
}

std::wstring current_local_clock_text() {
    wchar_t buf[32]{};
    if (GetTimeFormatEx(LOCALE_NAME_USER_DEFAULT, TIME_NOSECONDS, nullptr, nullptr, buf, static_cast<int>(std::size(buf))) > 0) {
        return std::wstring(buf);
    }
    const auto [hh, mm] = current_local_hh_mm();
    swprintf_s(buf, L"%02u:%02u", hh, mm);
    return std::wstring(buf);
}

bool is_foreground_fullscreen_on_monitor(HWND self_hwnd, RECT mon_rect) {
    HWND fg = GetForegroundWindow();
    if (!fg || fg == self_hwnd) return false;
    if (!IsWindowVisible(fg) || IsIconic(fg)) return false;

    wchar_t cls[64]{};
    if (GetClassNameW(fg, cls, static_cast<int>(std::size(cls))) > 0) {
        if (wcscmp(cls, L"Progman") == 0 || wcscmp(cls, L"WorkerW") == 0 ||
            wcscmp(cls, L"Shell_TrayWnd") == 0 || wcscmp(cls, L"Shell_SecondaryTrayWnd") == 0) {
            return false;
        }
    }

    HMONITOR fg_mon = MonitorFromWindow(fg, MONITOR_DEFAULTTONULL);
    HMONITOR target_mon = MonitorFromRect(&mon_rect, MONITOR_DEFAULTTONULL);
    if (fg_mon != target_mon) return false;

    RECT wr{};
    if (!GetWindowRect(fg, &wr)) return false;

    // Exclude maximized desktop windows with standard window captions/frames
    const LONG style = GetWindowLongW(fg, GWL_STYLE);
    if ((style & WS_CAPTION) == WS_CAPTION && IsZoomed(fg)) {
        return false;
    }

    const int tol = 2;
    return wr.left <= mon_rect.left + tol
        && wr.top <= mon_rect.top + tol
        && wr.right >= mon_rect.right - tol
        && wr.bottom >= mon_rect.bottom - tol;
}

HRGN build_contour_rgn(const core::OverlayGeometry& g) {
    if (!g.visible) {
        return CreateRectRgn(0, 0, 0, 0);
    }

    std::vector<POINT> pts;
    const auto to_px = [&](float dip_x, float dip_y) -> POINT {
        return POINT{
            static_cast<LONG>(std::lround(dip_x * g.dpi_scale)),
            static_cast<LONG>(std::lround(dip_y * g.dpi_scale)),
        };
    };

    // Expand 1-bit click HRGN by 1.5 DIP so GPU-antialiased silhouette edges are never clipped.
    constexpr float kAaPad = 1.5f;
    const float bx = g.local_body.x - kAaPad;
    const float bw = g.local_body.width + kAaPad * 2.0f;
    const float by = (g.shape == core::OverlayShape::Notch) ? g.local_body.y : (g.local_body.y - kAaPad);
    const float bh = (g.shape == core::OverlayShape::Notch)
        ? (g.local_body.height + kAaPad)
        : (g.local_body.height + kAaPad * 2.0f);
    const float r = std::clamp(g.metrics.corner_radius + kAaPad, 0.0f, std::min(bw, bh) * 0.5f);
    const float sh = (g.shape == core::OverlayShape::Notch) ? g.metrics.shoulder : 0.0f;
    constexpr int kArcSteps = 24;
    constexpr float kPi = 3.14159265f;

    if (g.shape == core::OverlayShape::Notch) {
        pts.push_back(to_px(bx - sh, by));
        pts.push_back(to_px(bx + bw + sh, by));
        // Top-right concave shoulder
        for (int i = 1; i <= kArcSteps; ++i) {
            const float t = static_cast<float>(i) / kArcSteps;
            const float x = (bx + bw + sh) - sh * std::sin(t * kPi * 0.5f);
            const float y = by + sh - sh * std::cos(t * kPi * 0.5f);
            pts.push_back(to_px(x, y));
        }
        // Bottom-right rounded corner
        for (int i = 0; i <= kArcSteps; ++i) {
            const float a = (kPi * 0.5f) * (static_cast<float>(i) / kArcSteps);
            pts.push_back(to_px(bx + bw - r + r * std::cos(a), by + bh - r + r * std::sin(a)));
        }
        // Bottom-left rounded corner
        for (int i = 0; i <= kArcSteps; ++i) {
            const float a = kPi * 0.5f + (kPi * 0.5f) * (static_cast<float>(i) / kArcSteps);
            pts.push_back(to_px(bx + r + r * std::cos(a), by + bh - r + r * std::sin(a)));
        }
        // Top-left concave shoulder
        for (int i = 0; i <= kArcSteps; ++i) {
            const float t = static_cast<float>(i) / kArcSteps;
            const float x = (bx - sh) + sh * std::cos(t * kPi * 0.5f);
            const float y = by + sh - sh * std::sin(t * kPi * 0.5f);
            pts.push_back(to_px(x, y));
        }
    } else {
        for (int i = 0; i <= kArcSteps; ++i) {
            const float a = -kPi * 0.5f + (kPi * 0.5f) * (static_cast<float>(i) / kArcSteps);
            pts.push_back(to_px(bx + bw - r + r * std::cos(a), by + r + r * std::sin(a)));
        }
        for (int i = 0; i <= kArcSteps; ++i) {
            const float a = (kPi * 0.5f) * (static_cast<float>(i) / kArcSteps);
            pts.push_back(to_px(bx + bw - r + r * std::cos(a), by + bh - r + r * std::sin(a)));
        }
        for (int i = 0; i <= kArcSteps; ++i) {
            const float a = kPi * 0.5f + (kPi * 0.5f) * (static_cast<float>(i) / kArcSteps);
            pts.push_back(to_px(bx + r + r * std::cos(a), by + bh - r + r * std::sin(a)));
        }
        for (int i = 0; i <= kArcSteps; ++i) {
            const float a = kPi + (kPi * 0.5f) * (static_cast<float>(i) / kArcSteps);
            pts.push_back(to_px(bx + r + r * std::cos(a), by + r + r * std::sin(a)));
        }
    }

    return CreatePolygonRgn(pts.data(), static_cast<int>(pts.size()), ALTERNATE);
}

double process_private_ws_mb() {
    return query_process_memory_stats().private_ws_mb;
}

uint64_t process_cpu_100ns() {
    FILETIME create{}, exit{}, kernel{}, user{};
    if (GetProcessTimes(GetCurrentProcess(), &create, &exit, &kernel, &user)) {
        ULARGE_INTEGER k{}, u{};
        k.LowPart = kernel.dwLowDateTime;
        k.HighPart = kernel.dwHighDateTime;
        u.LowPart = user.dwLowDateTime;
        u.HighPart = user.dwHighDateTime;
        return k.QuadPart + u.QuadPart;
    }
    return 0;
}

uint32_t display_refresh_hz(HWND hwnd) {
    HDC dc = GetDC(hwnd);
    const int hz = GetDeviceCaps(dc, VREFRESH);
    ReleaseDC(hwnd, dc);
    return (hz > 1) ? static_cast<uint32_t>(hz) : 60u;
}

bool save_screen_rect_png(const RECT& rc, const std::filesystem::path& out_path) {
    const int w = rc.right - rc.left;
    const int h = rc.bottom - rc.top;
    if (w <= 0 || h <= 0) return false;

    HDC scr = GetDC(nullptr);
    HDC mem = CreateCompatibleDC(scr);
    HBITMAP bmp = CreateCompatibleBitmap(scr, w, h);
    HGDIOBJ old = SelectObject(mem, bmp);
    BitBlt(mem, 0, 0, w, h, scr, rc.left, rc.top, SRCCOPY);
    SelectObject(mem, old);

    bool ok = false;
    winrt::com_ptr<IWICImagingFactory> wic;
    if (SUCCEEDED(CoCreateInstance(CLSID_WICImagingFactory, nullptr, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(wic.put())))) {
        winrt::com_ptr<IWICBitmap> wic_bmp;
        if (SUCCEEDED(wic->CreateBitmapFromHBITMAP(bmp, nullptr, WICBitmapIgnoreAlpha, wic_bmp.put()))) {
            winrt::com_ptr<IWICStream> stream;
            if (SUCCEEDED(wic->CreateStream(stream.put())) &&
                SUCCEEDED(stream->InitializeFromFilename(out_path.c_str(), GENERIC_WRITE))) {
                winrt::com_ptr<IWICBitmapEncoder> enc;
                winrt::com_ptr<IWICBitmapFrameEncode> frame;
                if (SUCCEEDED(wic->CreateEncoder(GUID_ContainerFormatPng, nullptr, enc.put())) &&
                    SUCCEEDED(enc->Initialize(stream.get(), WICBitmapEncoderNoCache)) &&
                    SUCCEEDED(enc->CreateNewFrame(frame.put(), nullptr)) &&
                    SUCCEEDED(frame->Initialize(nullptr)) &&
                    SUCCEEDED(frame->SetSize(static_cast<UINT>(w), static_cast<UINT>(h)))) {
                    WICPixelFormatGUID fmt = GUID_WICPixelFormat32bppBGRA;
                    frame->SetPixelFormat(&fmt);
                    if (SUCCEEDED(frame->WriteSource(wic_bmp.get(), nullptr)) &&
                        SUCCEEDED(frame->Commit()) &&
                        SUCCEEDED(enc->Commit())) {
                        ok = true;
                    }
                }
            }
        }
    }

    DeleteObject(bmp);
    DeleteDC(mem);
    ReleaseDC(nullptr, scr);
    return ok;
}

} // namespace gogo::platform
