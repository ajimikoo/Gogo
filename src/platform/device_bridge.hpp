#pragma once

#include "core/model.hpp"

#include <windows.h>
#include <memory>
#include <mutex>

namespace gogo::platform {

class DeviceBridge {
public:
    DeviceBridge(HWND hwnd, UINT notify_msg);
    ~DeviceBridge();

    DeviceBridge(const DeviceBridge&) = delete;
    DeviceBridge& operator=(const DeviceBridge&) = delete;

    void set_target_monitor(HMONITOR mon);
    void refresh_power_and_brightness();
    void refresh_audio_endpoint();

    void toggle_mute();
    void set_volume_pct(int pct);

    core::DeviceStatus snapshot() const;

private:
    struct Impl;
    std::unique_ptr<Impl> impl_;
};

} // namespace gogo::platform
