cmake_minimum_required(VERSION 3.20)

file(READ "${CMAKE_CURRENT_SOURCE_DIR}/VERSION" GOGO_VERSION_RAW)
string(STRIP "${GOGO_VERSION_RAW}" GOGO_VERSION_STR)
if(NOT GOGO_VERSION_STR MATCHES "^([0-9]+)\\.([0-9]+)\\.([0-9]+)$")
    message(FATAL_ERROR "VERSION file must contain strict MAJOR.MINOR.PATCH, got: '${GOGO_VERSION_STR}'")
endif()
set(GOGO_VER_MAJOR "${CMAKE_MATCH_1}")
set(GOGO_VER_MINOR "${CMAKE_MATCH_2}")
set(GOGO_VER_PATCH "${CMAKE_MATCH_3}")

project(GogoIsland VERSION ${GOGO_VERSION_STR} LANGUAGES CXX RC)

configure_file(
    "${CMAKE_CURRENT_SOURCE_DIR}/cmake/version_generated.h.in"
    "${CMAKE_CURRENT_BINARY_DIR}/generated/version_generated.h"
    @ONLY
)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_CXX_EXTENSIONS OFF)

enable_testing()

add_library(gogoisland_core STATIC
    src/core/color.hpp
    src/core/color.cpp
    src/core/i18n.hpp
    src/core/layout.hpp
    src/core/layout.cpp
    src/core/model.hpp
    src/core/motion.hpp
    src/core/state_machine.hpp
    src/core/state_machine.cpp
)
target_include_directories(gogoisland_core PUBLIC
    "${CMAKE_CURRENT_SOURCE_DIR}/src"
    "${CMAKE_CURRENT_BINARY_DIR}/generated"
)
target_compile_definitions(gogoisland_core PUBLIC
    UNICODE
    _UNICODE
    NOMINMAX
    WIN32_LEAN_AND_MEAN
)
if(MSVC)
    target_compile_options(gogoisland_core PRIVATE /W4 /WX /utf-8 /EHsc $<$<CONFIG:Release>:/O2 /GL>)
endif()

add_executable(GogoIsland WIN32
    src/platform/win_util.hpp
    src/platform/win_util.cpp
    src/platform/perf_metrics.hpp
    src/platform/perf_metrics.cpp
    src/platform/settings_store.hpp
    src/platform/settings_store.cpp
    src/platform/gsmtc_bridge.hpp
    src/platform/gsmtc_bridge.cpp
    src/platform/lyrics_bridge.hpp
    src/platform/lyrics_bridge.cpp
    src/platform/device_bridge.hpp
    src/platform/device_bridge.cpp
    src/ui/d2d_surfaces.hpp
    src/ui/d2d_surfaces.cpp
    src/ui/island_compositor.hpp
    src/ui/island_compositor.cpp
    src/ui/tray_icon.hpp
    src/ui/tray_icon.cpp
    src/ui/settings_window.hpp
    src/ui/settings_window.cpp
    src/ui/benchmark_runner.hpp
    src/ui/benchmark_runner.cpp
    src/ui/win_host.hpp
    src/ui/win_host.cpp
    src/main.cpp
    resources/app.rc
)
target_link_libraries(GogoIsland PRIVATE
    gogoisland_core
    windowsapp
    coremessaging
    d2d1
    d3d11
    dxgi
    dxva2
    dwrite
    dwmapi
    pdh
    winhttp
    wtsapi32
    shell32
    user32
    gdi32
    ole32
    psapi
    windowscodecs
)
if(MSVC)
    target_compile_options(GogoIsland PRIVATE /W4 /WX /utf-8 /EHsc $<$<CONFIG:Release>:/O2 /GL>)
    target_link_options(GogoIsland PRIVATE $<$<CONFIG:Release>:/LTCG /OPT:REF /OPT:ICF /SUBSYSTEM:WINDOWS>)
    target_include_directories(GogoIsland PRIVATE "${CMAKE_CURRENT_BINARY_DIR}/generated")
endif()

add_library(release_lib STATIC
    tools/release_lib.hpp
    tools/release_lib.cpp
)
target_include_directories(release_lib PUBLIC "${CMAKE_CURRENT_SOURCE_DIR}/tools")
target_compile_definitions(release_lib PUBLIC UNICODE _UNICODE NOMINMAX WIN32_LEAN_AND_MEAN)
if(MSVC)
    target_compile_options(release_lib PRIVATE /W4 /WX /utf-8 /EHsc $<$<CONFIG:Release>:/O2 /GL>)
endif()

add_executable(release_tool
    tools/release_tool.cpp
)
target_link_libraries(release_tool PRIVATE release_lib version bcrypt)
if(MSVC)
    target_compile_options(release_tool PRIVATE /W4 /WX /utf-8 /EHsc $<$<CONFIG:Release>:/O2 /GL>)
    target_link_options(release_tool PRIVATE $<$<CONFIG:Release>:/LTCG /OPT:REF /OPT:ICF>)
endif()

add_executable(gogoisland_core_tests
    tests/core_tests.cpp
    src/platform/lyrics_bridge.hpp
    src/platform/lyrics_bridge.cpp
    src/platform/settings_store.hpp
    src/platform/settings_store.cpp
)
target_link_libraries(gogoisland_core_tests PRIVATE gogoisland_core shell32 ole32 winhttp)
if(MSVC)
    target_compile_options(gogoisland_core_tests PRIVATE /W4 /WX /utf-8 /EHsc)
endif()
add_test(NAME core_tests COMMAND gogoisland_core_tests)

add_executable(release_tool_tests tests/release_tests.cpp)
target_link_libraries(release_tool_tests PRIVATE release_lib version bcrypt)
if(MSVC)
    target_compile_options(release_tool_tests PRIVATE /W4 /WX /utf-8 /EHsc)
endif()
add_test(NAME release_tool_tests COMMAND release_tool_tests)
