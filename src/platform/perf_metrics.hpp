#pragma once

#include <windows.h>
#include <cstdint>
#include <memory>
#include <string>

namespace gogo::platform {

struct ProcessMemoryStats {
    double private_ws_mb = 0.0;      // True resident private pages (QueryWorkingSet Shared==0)
    double shared_ws_mb = 0.0;       // Resident shared pages (Total WS - Private WS)
    double total_ws_mb = 0.0;        // WorkingSetSize
    double private_commit_mb = 0.0;  // PrivateUsage (commit charge)
    bool private_ws_exact = false;
};

struct ProcessResourceStats {
    ProcessMemoryStats mem{};
    uint32_t handle_count = 0;
    uint32_t thread_count = 0;
    uint32_t logical_cpus = 1;
    uint64_t cpu_100ns = 0;
    uint64_t cycle_time = 0;
};

struct DwmTimingStats {
    bool available = false;
    double qpc_refresh_ms = 0.0;
    uint64_t c_refresh = 0;
    uint64_t c_refresh_confirmed = 0;
    uint64_t c_frames_displayed = 0;
    uint64_t c_frames_dropped = 0;
    uint64_t c_frames_missed = 0;
};

struct GpuSampleResult {
    bool available = false;
    double util_pct = 0.0;
    std::string reason;
};

class GpuUtilMonitor {
public:
    GpuUtilMonitor();
    ~GpuUtilMonitor();

    GpuUtilMonitor(const GpuUtilMonitor&) = delete;
    GpuUtilMonitor& operator=(const GpuUtilMonitor&) = delete;

    GpuSampleResult sample();

private:
    struct Impl;
    std::unique_ptr<Impl> impl_;
};

ProcessMemoryStats query_process_memory_stats();
ProcessResourceStats query_process_resource_stats();
DwmTimingStats query_dwm_timing(HWND hwnd);
uint64_t monotonic_steady_ms();

} // namespace gogo::platform
