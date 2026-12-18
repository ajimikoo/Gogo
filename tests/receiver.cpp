// Manual desktop integration probe. Build with cl /EHsc receiver.cpp user32.lib.
// Run with an absolute path to the compositor comparison executable.
#include <windows.h>
#include <cstdio>
#include <sstream>
#include <string>

static int clicks;
static LRESULT CALLBACK receive(HWND hwnd, UINT msg, WPARAM w, LPARAM l) {
    if (msg == WM_LBUTTONUP) ++clicks;
    return DefWindowProcW(hwnd, msg, w, l);
}

static void pump(DWORD duration) {
    auto start = GetTickCount64();
    do {
        MSG msg{};
        while (PeekMessageW(&msg, nullptr, 0, 0, PM_REMOVE)) DispatchMessageW(&msg);
        Sleep(2);
    } while (GetTickCount64() - start < duration);
}

static bool click(POINT pt, HWND expected) {
    if (WindowFromPoint(pt) != expected) {
        std::printf("Target mismatch actual=%p expected=%p\n", WindowFromPoint(pt), expected);
        return false;
    }
    if (!SetCursorPos(pt.x, pt.y)) return false;
    pump(20);
    POINT actual{};
    if (!GetCursorPos(&actual) || actual.x != pt.x || actual.y != pt.y ||
        WindowFromPoint(pt) != expected || GetAsyncKeyState(VK_LBUTTON) < 0) return false;
    INPUT input[2]{};
    input[0].type = input[1].type = INPUT_MOUSE;
    input[0].mi.dwFlags = MOUSEEVENTF_LEFTDOWN;
    input[1].mi.dwFlags = MOUSEEVENTF_LEFTUP;
    return SendInput(2, input, sizeof(INPUT)) == 2;
}

int wmain(int argc, wchar_t** argv) {
    if (argc < 2 || argc > 3) return 1;
    SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    WNDCLASSW wc{};
    wc.hInstance = GetModuleHandleW(nullptr);
    wc.lpszClassName = L"GogoIslandTestReceiver";
    wc.lpfnWndProc = receive;
    wc.hbrBackground = GetSysColorBrush(COLOR_WINDOW);
    if (!RegisterClassW(&wc)) return 2;
    HWND receiver = CreateWindowExW(WS_EX_NOACTIVATE | WS_EX_TOPMOST, wc.lpszClassName,
        L"Receiver", WS_POPUP, 0, 0, 1, 1, nullptr, nullptr, wc.hInstance, nullptr);
    POINT saved{};
    if (!receiver || !GetCursorPos(&saved)) return 3;
    HANDLE rd{}, wr{};
    SECURITY_ATTRIBUTES sa{sizeof(sa), nullptr, TRUE};
    if (!CreatePipe(&rd, &wr, &sa, 0)) return 4;
    SetHandleInformation(rd, HANDLE_FLAG_INHERIT, 0);
    STARTUPINFOW si{sizeof(si)};
    si.dwFlags = STARTF_USESTDHANDLES;
    si.hStdOutput = si.hStdError = wr;
    PROCESS_INFORMATION pi{};
    bool motionMode = (argc >= 3 && std::wstring(argv[2]) == L"--motion");
    SetEnvironmentVariableW(L"GOGO_RECEIVER_PROBE", L"1");
    if (motionMode) SetEnvironmentVariableW(L"GOGO_RECEIVER_MOTION", L"1");
    wchar_t args[] = L"GogoIsland.exe --renderer compositor --click-test";
    if (!CreateProcessW(argv[1], args, nullptr, nullptr, TRUE, 0, nullptr, nullptr, &si, &pi)) return 5;
    CloseHandle(wr);
    CloseHandle(pi.hThread);
    std::string log;
    char buf[512];
    DWORD count{};
    const std::string tag = motionMode ? "motion " : "probe ";
    while (log.find(tag) == std::string::npos ||
           log.find('\n', log.find(tag)) == std::string::npos) {
        if (!ReadFile(rd, buf, sizeof(buf), &count, nullptr) || !count) {
            std::printf("%s", log.c_str());
            return 6;
        }
        log.append(buf, count);
    }
    uintptr_t handle{};
    std::istringstream fields(log.substr(log.find(tag) + tag.size()));
    if (motionMode) {
        POINT corner{}, shoulderOut{}, control{}, vacated{};
        if (!(fields >> handle >> corner.x >> corner.y >> shoulderOut.x >> shoulderOut.y
                     >> control.x >> control.y >> vacated.x >> vacated.y)) return 7;
        HWND island = reinterpret_cast<HWND>(handle);
        DWORD owner{};
        if (!GetWindowThreadProcessId(island, &owner) || owner != pi.dwProcessId) return 8;
        RECT rect{};
        if (!GetWindowRect(island, &rect) || !SetWindowPos(receiver, island, rect.left, rect.top,
            rect.right - rect.left, rect.bottom - rect.top, SWP_NOACTIVATE | SWP_SHOWWINDOW)) return 9;
        // Mid-expansion (~60ms into 240ms expand)
        pump(60);
        bool expCorner = click(corner, receiver);
        bool expShoulder = click(shoulderOut, receiver);
        bool expInside = click(control, island);
        bool noFocusExp = (GetForegroundWindow() != island);
        // Wait into active collapse (~380ms total -> ~60ms into collapse)
        pump(320);
        HWND vacatedDuringCollapse = WindowFromPoint(vacated);
        bool colCorner = click(corner, receiver);
        // Wait for deferred settle (~300ms after collapse start)
        pump(320);
        bool colVacatedSettled = click(vacated, receiver);
        bool noFocusFinal = (GetForegroundWindow() != island);
        SetCursorPos(saved.x, saved.y);
        pump(80);
        DestroyWindow(receiver);
        DWORD exitCode = STILL_ACTIVE;
        WaitForSingleObject(pi.hProcess, 7000);
        GetExitCodeProcess(pi.hProcess, &exitCode);
        CloseHandle(pi.hProcess);
        CloseHandle(rd);
        std::printf(
            "motion_probe exp_corner=%d exp_shoulder=%d exp_inside=%d col_corner=%d vacated_during_collapse_is_island=%d col_vacated_settled=%d no_focus_steal=%d clicks=%d overlay_exit=%lu\n",
            expCorner, expShoulder, expInside, colCorner,
            vacatedDuringCollapse == island ? 1 : 0,
            colVacatedSettled, (noFocusExp && noFocusFinal) ? 1 : 0, clicks, exitCode);
        return (expCorner && expShoulder && expInside && colCorner && colVacatedSettled &&
                noFocusExp && noFocusFinal && exitCode == 0) ? 0 : 10;
    }
    POINT corner{}, control{};
    if (!(fields >> handle >> corner.x >> corner.y >> control.x >> control.y)) return 7;
    HWND island = reinterpret_cast<HWND>(handle);
    DWORD owner{};
    if (!GetWindowThreadProcessId(island, &owner) || owner != pi.dwProcessId) return 8;
    RECT rect{};
    if (!GetWindowRect(island, &rect) || !SetWindowPos(receiver, island, rect.left, rect.top,
        rect.right - rect.left, rect.bottom - rect.top, SWP_NOACTIVATE | SWP_SHOWWINDOW)) return 9;
    pump(300);
    std::printf("initial island=%p receiver=%p control=%p corner=%p\n", island, receiver, WindowFromPoint(control), WindowFromPoint(corner));
    bool outside = click(corner, receiver);
    pump(15);
    SetWindowPos(receiver, island, 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE);
    bool inside = outside && clicks == 1 && click(control, island);
    bool noFocus = (GetForegroundWindow() != island);
    SetCursorPos(saved.x, saved.y);
    pump(120);
    DestroyWindow(receiver);
    DWORD exitCode = STILL_ACTIVE;
    WaitForSingleObject(pi.hProcess, 7000);
    GetExitCodeProcess(pi.hProcess, &exitCode);
    CloseHandle(pi.hProcess);
    CloseHandle(rd);
    std::printf("corner=(%ld,%ld) control=(%ld,%ld) outside=%d received=%d inside=%d no_focus_steal=%d overlay_exit=%lu\n",
        corner.x, corner.y, control.x, control.y, outside, clicks, inside, noFocus ? 1 : 0, exitCode);
    return outside && inside && noFocus && clicks == 1 && exitCode == 0 ? 0 : 10;
}

