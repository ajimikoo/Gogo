#include "perf_metrics.hpp"

#include <dwmapi.h>
#include <pdh.h>
#include <pdhmsg.h>
#include <psapi.h>
#include <tlhelp32.h>

#include <algorithm>
#include <chrono>
#include <vector>

namespace gogo::platform {
namespace {

uint32_t count_process_threads(DWORD pid) {
    HANDLE snap = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
    if (snap == INVALID_HANDLE_VALUE) {
        return 0;
    }
    THREADENTRY32 te{};
    te.dwSize = sizeof(te);
    uint32_t count = 0;
    if (Thread32First(snap, &te)) {
        do {
            if (te.th32OwnerProcessID == pid) {
                ++count;
            }
        } while (Thread32Next(snap, &te));
    }
    CloseHandle(snap);
    return count;
}

bool query_exact_private_ws_bytes(size_t& out_private_bytes) {
    out_private_bytes = 0;
    SYSTEM_INFO si{};
    GetSystemInfo(&si);
    const size_t page_size = (si.dwPageSize > 0) ? static_cast<size_t>(si.dwPageSize) : 4096ULL;

    size_t entries = 8192;
    std::vector<ULONG_PTR> buf;
    for (int attempt = 0; attempt < 4; ++attempt) {
        buf.resize(1 + entries);
        const DWORD bytes = static_cast<DWORD>(buf.size() * sizeof(ULONG_PTR));
        if (QueryWorkingSet(GetCurrentProcess(), buf.data(), bytes)) {
            const auto* ws = reinterpret_cast<const PSAPI_WORKING_SET_INFORMATION*>(buf.data());
            size_t priv_pages = 0;
            const ULONG_PTR count = ws->NumberOfEntries;
            for (ULONG_PTR i = 0; i < count; ++i) {
                if (ws->WorkingSetInfo[i].Shared == 0) {
                    ++priv_pages;
                }
            }
            out_private_bytes = priv_pages * page_size;
            return true;
        }
        if (GetLastError() == ERROR_BAD_LENGTH) {
            const auto* ws = reinterpret_cast<const PSAPI_WORKING_SET_INFORMATION*>(buf.data());
            entries = std::max<size_t>(entries * 2, static_cast<size_t>(ws->NumberOfEntries) + 1024);
            continue;
        }
        break;
    }
    return false;
}

} // namespace

uint64_t monotonic_steady_ms() {
    return static_cast<uint64_t>(
        std::chrono::duration_cast<std::chrono::milliseconds>(
            std::chrono::steady_clock::now().time_since_epoch())
            .count());
}

ProcessMemoryStats query_process_memory_stats() {
    ProcessMemoryStats st{};
    PROCESS_MEMORY_COUNTERS_EX pmc{};
    if (GetProcessMemoryInfo(GetCurrentProcess(), reinterpret_cast<PROCESS_MEMORY_COUNTERS*>(&pmc), sizeof(pmc))) {
        constexpr double kMiB = 1024.0 * 1024.0;
        st.total_ws_mb = static_cast<double>(pmc.WorkingSetSize) / kMiB;
        st.private_commit_mb = static_cast<double>(pmc.PrivateUsage) / kMiB;
        size_t priv_bytes = 0;
        if (query_exact_private_ws_bytes(priv_bytes)) {
            st.private_ws_mb = static_cast<double>(priv_bytes) / kMiB;
            st.shared_ws_mb = std::max(0.0, st.total_ws_mb - st.private_ws_mb);
            st.private_ws_exact = true;
        } else {
            st.private_ws_mb = st.total_ws_mb;
            st.private_ws_exact = false;
        }
    }
    return st;
}

ProcessResourceStats query_process_resource_stats() {
    ProcessResourceStats st{};
    st.mem = query_process_memory_stats();

    DWORD handles = 0;
    if (GetProcessHandleCount(GetCurrentProcess(), &handles)) {
        st.handle_count = static_cast<uint32_t>(handles);
    }
    st.thread_count = count_process_threads(GetCurrentProcessId());

    SYSTEM_INFO si{};
    GetSystemInfo(&si);
    st.logical_cpus = std::max<uint32_t>(1u, static_cast<uint32_t>(si.dwNumberOfProcessors));

    FILETIME create{}, exit{}, kernel{}, user{};
    if (GetProcessTimes(GetCurrentProcess(), &create, &exit, &kernel, &user)) {
        ULARGE_INTEGER k{}, u{};
        k.LowPart = kernel.dwLowDateTime;
        k.HighPart = kernel.dwHighDateTime;
        u.LowPart = user.dwLowDateTime;
        u.HighPart = user.dwHighDateTime;
        st.cpu_100ns = k.QuadPart + u.QuadPart;
    }

    ULONG64 cycles = 0;
    if (QueryProcessCycleTime(GetCurrentProcess(), &cycles)) {
        st.cycle_time = static_cast<uint64_t>(cycles);
    }
    return st;
}

DwmTimingStats query_dwm_timing(HWND hwnd) {
    DwmTimingStats out{};
    DWM_TIMING_INFO dti{};
    dti.cbSize = sizeof(dti);
    HRESULT hr = DwmGetCompositionTimingInfo(nullptr, &dti);
    if (FAILED(hr) && hwnd) {
        dti.cbSize = sizeof(dti);
        hr = DwmGetCompositionTimingInfo(hwnd, &dti);
    }
    if (SUCCEEDED(hr)) {
        LARGE_INTEGER freq{};
        QueryPerformanceFrequency(&freq);
        out.available = true;
        if (freq.QuadPart > 0 && dti.qpcRefreshPeriod > 0) {
            out.qpc_refresh_ms = static_cast<double>(dti.qpcRefreshPeriod) * 1000.0 / static_cast<double>(freq.QuadPart);
        } else if (dti.rateRefresh.uiNumerator > 0) {
            out.qpc_refresh_ms = static_cast<double>(dti.rateRefresh.uiDenominator) * 1000.0 /
                static_cast<double>(dti.rateRefresh.uiNumerator);
        }
        out.c_refresh = dti.cRefresh;
        out.c_refresh_confirmed = dti.cRefreshConfirmed;
        out.c_frames_displayed = dti.cFramesDisplayed;
        out.c_frames_dropped = dti.cFramesDropped;
        out.c_frames_missed = dti.cFramesMissed;
    }
    return out;
}

struct GpuUtilMonitor::Impl {
    PDH_HQUERY query = nullptr;
    std::vector<PDH_HCOUNTER> counters;
    bool initialized = false;
    bool primed = false;
    std::string init_error;

    void init() {
        if (initialized) return;
        initialized = true;
        if (PdhOpenQueryW(nullptr, 0, &query) != ERROR_SUCCESS) {
            init_error = "PdhOpenQueryW_failed";
            query = nullptr;
            return;
        }
        wchar_t pattern[128]{};
        swprintf_s(pattern, L"\\GPU Engine(pid_%lu_*)\\Utilization Percentage", GetCurrentProcessId());
        DWORD buf_len = 0;
        PDH_STATUS st = PdhExpandWildCardPathW(nullptr, pattern, nullptr, &buf_len, 0);
        if (st != static_cast<PDH_STATUS>(PDH_MORE_DATA) || buf_len == 0) {
            init_error = "no_process_gpu_engine_counters";
            PdhCloseQuery(query);
            query = nullptr;
            return;
        }
        std::vector<wchar_t> paths(buf_len + 2, L'\0');
        st = PdhExpandWildCardPathW(nullptr, pattern, paths.data(), &buf_len, 0);
        if (st != ERROR_SUCCESS) {
            init_error = "pdh_wildcard_expand_failed";
            PdhCloseQuery(query);
            query = nullptr;
            return;
        }
        for (const wchar_t* p = paths.data(); p && *p; p += wcslen(p) + 1) {
            PDH_HCOUNTER c = nullptr;
            if (PdhAddCounterW(query, p, 0, &c) == ERROR_SUCCESS && c) {
                counters.push_back(c);
            }
        }
        if (counters.empty()) {
            init_error = "no_gpu_counters_added";
            PdhCloseQuery(query);
            query = nullptr;
            return;
        }
        if (PdhCollectQueryData(query) == ERROR_SUCCESS) {
            primed = true;
        }
    }

    ~Impl() {
        if (query) {
            PdhCloseQuery(query);
            query = nullptr;
        }
    }
};

GpuUtilMonitor::GpuUtilMonitor() : impl_(std::make_unique<Impl>()) {}
GpuUtilMonitor::~GpuUtilMonitor() = default;

GpuSampleResult GpuUtilMonitor::sample() {
    GpuSampleResult res{};
    impl_->init();
    if (!impl_->query || impl_->counters.empty()) {
        res.available = false;
        res.reason = impl_->init_error.empty() ? "unavailable" : impl_->init_error;
        return res;
    }
    if (PdhCollectQueryData(impl_->query) != ERROR_SUCCESS) {
        res.available = false;
        res.reason = "collect_failed";
        return res;
    }
    if (!impl_->primed) {
        impl_->primed = true;
        res.available = false;
        res.reason = "priming_sample";
        return res;
    }
    double sum = 0.0;
    int valid_cnt = 0;
    for (auto c : impl_->counters) {
        PDH_FMT_COUNTERVALUE val{};
        if (PdhGetFormattedCounterValue(c, PDH_FMT_DOUBLE, nullptr, &val) == ERROR_SUCCESS &&
            (val.CStatus == PDH_CSTATUS_VALID_DATA || val.CStatus == PDH_CSTATUS_NEW_DATA)) {
            sum += val.doubleValue;
            ++valid_cnt;
        }
    }
    if (valid_cnt == 0) {
        res.available = false;
        res.reason = "counter_invalid_or_idle_zero_instances";
        return res;
    }
    res.available = true;
    res.util_pct = std::clamp(sum, 0.0, 100.0);
    return res;
}

} // namespace gogo::platform
