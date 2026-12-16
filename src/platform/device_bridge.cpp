#include "device_bridge.hpp"

#include <initguid.h>
#include <mmdeviceapi.h>
#include <endpointvolume.h>
#include <propidl.h>
#include <functiondiscoverykeys_devpkey.h>
#include <highlevelmonitorconfigurationapi.h>
#include <ntddvdeo.h>
#include <physicalmonitorenumerationapi.h>
#include <winioctl.h>
#include <winrt/base.h>

#include <algorithm>
#include <atomic>
#include <cmath>
#include <condition_variable>
#include <thread>
#include <vector>

namespace gogo::platform {
namespace {

bool query_battery_status(bool& has_battery, int& pct, bool& charging) {
    SYSTEM_POWER_STATUS sps{};
    if (!GetSystemPowerStatus(&sps)) {
        has_battery = false;
        pct = 0;
        charging = false;
        return false;
    }
    if (sps.BatteryFlag == 255 || (sps.BatteryFlag & BATTERY_FLAG_NO_BATTERY) != 0) {
        has_battery = false;
        pct = 0;
        charging = false;
        return true;
    }
    has_battery = true;
    pct = (sps.BatteryLifePercent <= 100) ? static_cast<int>(sps.BatteryLifePercent) : 100;
    charging = (sps.ACLineStatus == 1) || ((sps.BatteryFlag & BATTERY_FLAG_CHARGING) != 0);
    return true;
}

bool query_lcd_brightness(int& out_pct) {
    HANDLE h = CreateFileW(L"\\\\.\\LCD", GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, nullptr, OPEN_EXISTING, 0, nullptr);
    if (h == INVALID_HANDLE_VALUE) {
        return false;
    }
    DISPLAY_BRIGHTNESS db{};
    DWORD bytes = 0;
    const BOOL ok = DeviceIoControl(
        h, IOCTL_VIDEO_QUERY_DISPLAY_BRIGHTNESS, nullptr, 0, &db, sizeof(db), &bytes, nullptr);
    CloseHandle(h);
    if (!ok) {
        return false;
    }
    const UCHAR raw = (db.ucDisplayPolicy == DISPLAYPOLICY_DC) ? db.ucDCBrightness : db.ucACBrightness;
    out_pct = std::clamp(static_cast<int>(raw), 0, 100);
    return true;
}

bool query_monitor_brightness_pct(HMONITOR mon, bool& supported, int& out_pct) {
    supported = false;
    out_pct = 0;
    if (mon) {
        DWORD count = 0;
        if (GetNumberOfPhysicalMonitorsFromHMONITOR(mon, &count) && count > 0) {
            std::vector<PHYSICAL_MONITOR> pms(count);
            if (GetPhysicalMonitorsFromHMONITOR(mon, count, pms.data())) {
                DWORD min_b = 0, cur_b = 0, max_b = 0;
                if (GetMonitorBrightness(pms[0].hPhysicalMonitor, &min_b, &cur_b, &max_b) && max_b > min_b) {
                    supported = true;
                    out_pct = std::clamp(
                        static_cast<int>(std::lround(
                            static_cast<double>(cur_b - min_b) * 100.0 / static_cast<double>(max_b - min_b))),
                        0, 100);
                }
                DestroyPhysicalMonitors(count, pms.data());
            }
        }
    }
    if (!supported) {
        int lcd_pct = 0;
        if (query_lcd_brightness(lcd_pct)) {
            supported = true;
            out_pct = lcd_pct;
        }
    }
    return supported;
}

} // namespace

struct DeviceBridge::Impl {
    HWND hwnd = nullptr;
    UINT notify_msg = 0;

    mutable std::mutex mu;
    core::DeviceStatus status{};

    std::mutex cmd_mu;
    std::condition_variable cmd_cv;
    bool stopping = false;
    bool req_rebind = true;
    bool req_power = true;
    HMONITOR req_mon = nullptr;
    int req_volume_pct = -1; // Coalesces rapid drags/wheels to latest value
    int req_mute_toggles = 0;

    std::atomic<bool> alive{true};
    std::atomic<bool> post_queued{false};

    winrt::com_ptr<IMMDeviceEnumerator> enumerator;
    winrt::com_ptr<IMMDevice> endpoint;
    winrt::com_ptr<IAudioEndpointVolume> vol;

    class VolCallback final : public IAudioEndpointVolumeCallback {
    public:
        explicit VolCallback(Impl* owner) : owner_(owner) {}
        ULONG STDMETHODCALLTYPE AddRef() override { return ++refs_; }
        ULONG STDMETHODCALLTYPE Release() override {
            const ULONG r = --refs_;
            if (r == 0) delete this;
            return r;
        }
        HRESULT STDMETHODCALLTYPE QueryInterface(REFIID riid, void** ppv) override {
            if (!ppv) return E_POINTER;
            if (riid == __uuidof(IUnknown) || riid == __uuidof(IAudioEndpointVolumeCallback)) {
                *ppv = static_cast<IAudioEndpointVolumeCallback*>(this);
                AddRef();
                return S_OK;
            }
            *ppv = nullptr;
            return E_NOINTERFACE;
        }
        HRESULT STDMETHODCALLTYPE OnNotify(PAUDIO_VOLUME_NOTIFICATION_DATA data) override {
            if (owner_ && owner_->alive.load(std::memory_order_acquire) && data) {
                owner_->on_volume_notify(data);
            }
            return S_OK;
        }
    private:
        std::atomic<ULONG> refs_{1};
        Impl* owner_ = nullptr;
    };

    class NotifClient final : public IMMNotificationClient {
    public:
        explicit NotifClient(Impl* owner) : owner_(owner) {}
        ULONG STDMETHODCALLTYPE AddRef() override { return ++refs_; }
        ULONG STDMETHODCALLTYPE Release() override {
            const ULONG r = --refs_;
            if (r == 0) delete this;
            return r;
        }
        HRESULT STDMETHODCALLTYPE QueryInterface(REFIID riid, void** ppv) override {
            if (!ppv) return E_POINTER;
            if (riid == __uuidof(IUnknown) || riid == __uuidof(IMMNotificationClient)) {
                *ppv = static_cast<IMMNotificationClient*>(this);
                AddRef();
                return S_OK;
            }
            *ppv = nullptr;
            return E_NOINTERFACE;
        }
        HRESULT STDMETHODCALLTYPE OnDeviceStateChanged(LPCWSTR, DWORD) override { return S_OK; }
        HRESULT STDMETHODCALLTYPE OnDeviceAdded(LPCWSTR) override { return S_OK; }
        HRESULT STDMETHODCALLTYPE OnDeviceRemoved(LPCWSTR) override { return S_OK; }
        HRESULT STDMETHODCALLTYPE OnDefaultDeviceChanged(EDataFlow flow, ERole role, LPCWSTR) override {
            if (owner_ && owner_->alive.load(std::memory_order_acquire) && flow == eRender && role == eMultimedia) {
                owner_->request_rebind_from_cb();
            }
            return S_OK;
        }
        HRESULT STDMETHODCALLTYPE OnPropertyValueChanged(LPCWSTR, const PROPERTYKEY) override { return S_OK; }
    private:
        std::atomic<ULONG> refs_{1};
        Impl* owner_ = nullptr;
    };

    VolCallback* vol_cb = nullptr;
    NotifClient* notif_client = nullptr;
    std::thread worker;

    void post_coalesced_update() {
        if (!alive.load(std::memory_order_acquire) || !hwnd || !IsWindow(hwnd)) {
            return;
        }
        if (!post_queued.exchange(true, std::memory_order_acq_rel)) {
            if (!PostMessageW(hwnd, notify_msg, 0, 0)) {
                post_queued.store(false, std::memory_order_release);
            }
        }
    }

    void request_rebind_from_cb() {
        {
            std::lock_guard<std::mutex> lk(cmd_mu);
            if (stopping) return;
            req_rebind = true;
        }
        cmd_cv.notify_one();
    }

    void on_volume_notify(PAUDIO_VOLUME_NOTIFICATION_DATA data) {
        {
            std::lock_guard<std::mutex> lk(mu);
            status.audio_available = true;
            status.muted = (data->bMuted != FALSE);
            status.volume_pct = std::clamp(static_cast<int>(std::lround(data->fMasterVolume * 100.0f)), 0, 100);
        }
        post_coalesced_update();
    }

    void rebind_audio_endpoint_worker() {
        if (vol && vol_cb) {
            vol->UnregisterControlChangeNotify(vol_cb);
        }
        vol = nullptr;
        endpoint = nullptr;

        if (!enumerator) {
            if (FAILED(CoCreateInstance(
                    __uuidof(MMDeviceEnumerator), nullptr, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(enumerator.put())))) {
                return;
            }
            if (!notif_client) {
                notif_client = new NotifClient(this);
                enumerator->RegisterEndpointNotificationCallback(notif_client);
            }
        }

        // Strict GI-05 / GI-14: eRender only; never access eCapture / microphone.
        if (FAILED(enumerator->GetDefaultAudioEndpoint(eRender, eMultimedia, endpoint.put())) || !endpoint) {
            std::lock_guard<std::mutex> lk(mu);
            status.audio_available = false;
            status.volume_pct = 0;
            status.muted = false;
            status.output_name.clear();
            return;
        }

        std::wstring dev_name;
        winrt::com_ptr<IPropertyStore> props;
        if (SUCCEEDED(endpoint->OpenPropertyStore(STGM_READ, props.put())) && props) {
            PROPVARIANT var{};
            PropVariantInit(&var);
            if (SUCCEEDED(props->GetValue(PKEY_Device_FriendlyName, &var)) && var.vt == VT_LPWSTR && var.pwszVal) {
                dev_name = var.pwszVal;
            }
            PropVariantClear(&var);
        }

        float level = 0.0f;
        BOOL muted = FALSE;
        bool ok = false;
        if (SUCCEEDED(endpoint->Activate(__uuidof(IAudioEndpointVolume), CLSCTX_INPROC_SERVER, nullptr, vol.put_void())) && vol) {
            if (SUCCEEDED(vol->GetMasterVolumeLevelScalar(&level)) && SUCCEEDED(vol->GetMute(&muted))) {
                ok = true;
            }
            if (!vol_cb) {
                vol_cb = new VolCallback(this);
            }
            vol->RegisterControlChangeNotify(vol_cb);
        }

        std::lock_guard<std::mutex> lk(mu);
        status.audio_available = ok;
        status.output_name = std::move(dev_name);
        if (ok) {
            status.volume_pct = std::clamp(static_cast<int>(std::lround(level * 100.0f)), 0, 100);
            status.muted = (muted != FALSE);
        }
    }

    void refresh_power_worker(HMONITOR mon) {
        bool has_bat = false, chg = false;
        int bat_pct = 0;
        query_battery_status(has_bat, bat_pct, chg);

        bool br_ok = false;
        int br_pct = 0;
        query_monitor_brightness_pct(mon, br_ok, br_pct);

        std::lock_guard<std::mutex> lk(mu);
        status.has_battery = has_bat;
        status.battery_pct = bat_pct;
        status.charging = chg;
        status.brightness_supported = br_ok;
        status.brightness_pct = br_pct;
    }

    void cleanup_com_worker() {
        if (vol && vol_cb) {
            vol->UnregisterControlChangeNotify(vol_cb);
        }
        vol = nullptr;
        endpoint = nullptr;
        if (enumerator && notif_client) {
            enumerator->UnregisterEndpointNotificationCallback(notif_client);
        }
        enumerator = nullptr;
        if (vol_cb) {
            vol_cb->Release();
            vol_cb = nullptr;
        }
        if (notif_client) {
            notif_client->Release();
            notif_client = nullptr;
        }
    }

    void worker_loop() {
        (void)CoInitializeEx(nullptr, COINIT_MULTITHREADED);

        while (true) {
            bool do_rebind = false;
            bool do_power = false;
            HMONITOR mon = nullptr;
            int vol_pct = -1;
            int mute_toggles = 0;
            {
                std::unique_lock<std::mutex> lk(cmd_mu);
                cmd_cv.wait(lk, [&]() {
                    return stopping || req_rebind || req_power || req_volume_pct >= 0 || req_mute_toggles > 0;
                });
                if (stopping) {
                    break;
                }
                do_rebind = req_rebind;
                req_rebind = false;
                do_power = req_power;
                req_power = false;
                mon = req_mon;
                vol_pct = req_volume_pct;
                req_volume_pct = -1;
                mute_toggles = req_mute_toggles;
                req_mute_toggles = 0;
            }

            if (do_rebind) {
                rebind_audio_endpoint_worker();
            }
            if (do_power) {
                refresh_power_worker(mon);
            }
            for (int i = 0; i < mute_toggles; ++i) {
                if (vol) {
                    BOOL muted = FALSE;
                    if (SUCCEEDED(vol->GetMute(&muted))) {
                        vol->SetMute(!muted, nullptr);
                    }
                }
            }
            if (vol_pct >= 0 && vol) {
                const float scalar = std::clamp(static_cast<float>(vol_pct) / 100.0f, 0.0f, 1.0f);
                vol->SetMasterVolumeLevelScalar(scalar, nullptr);
            }
            if (do_rebind || do_power) {
                post_coalesced_update();
            }
        }

        cleanup_com_worker();
        CoUninitialize();
    }
};

DeviceBridge::DeviceBridge(HWND hwnd, UINT notify_msg)
    : impl_(std::make_unique<Impl>()) {
    impl_->hwnd = hwnd;
    impl_->notify_msg = notify_msg;
    impl_->worker = std::thread([p = impl_.get()]() { p->worker_loop(); });
}

DeviceBridge::~DeviceBridge() {
    if (impl_) {
        impl_->alive.store(false, std::memory_order_release);
        {
            std::lock_guard<std::mutex> lk(impl_->cmd_mu);
            impl_->stopping = true;
        }
        impl_->cmd_cv.notify_all();
        if (impl_->worker.joinable()) {
            impl_->worker.join();
        }
    }
}

void DeviceBridge::set_target_monitor(HMONITOR mon) {
    {
        std::lock_guard<std::mutex> lk(impl_->cmd_mu);
        if (impl_->stopping) return;
        impl_->req_mon = mon;
        impl_->req_power = true;
    }
    impl_->cmd_cv.notify_one();
}

void DeviceBridge::refresh_audio_endpoint() {
    impl_->request_rebind_from_cb();
}

void DeviceBridge::refresh_power_and_brightness() {
    {
        std::lock_guard<std::mutex> lk(impl_->cmd_mu);
        if (impl_->stopping) return;
        impl_->req_power = true;
    }
    impl_->cmd_cv.notify_one();
}

void DeviceBridge::toggle_mute() {
    {
        std::lock_guard<std::mutex> lk(impl_->cmd_mu);
        if (impl_->stopping) return;
        ++impl_->req_mute_toggles;
    }
    impl_->cmd_cv.notify_one();
}

void DeviceBridge::set_volume_pct(int pct) {
    {
        std::lock_guard<std::mutex> lk(impl_->cmd_mu);
        if (impl_->stopping) return;
        impl_->req_volume_pct = std::clamp(pct, 0, 100);
    }
    impl_->cmd_cv.notify_one();
}

core::DeviceStatus DeviceBridge::snapshot() const {
    impl_->post_queued.store(false, std::memory_order_release);
    std::lock_guard<std::mutex> lk(impl_->mu);
    return impl_->status;
}

} // namespace gogo::platform
