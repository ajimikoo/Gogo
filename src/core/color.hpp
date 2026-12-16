#pragma once

#include "model.hpp"
#include <cstdint>
#include <span>

namespace gogo::core {

inline constexpr Rgb SURFACE_BLACK{0x00, 0x00, 0x00};
inline constexpr Rgb CONTROL_SECONDARY{0x1A, 0x22, 0x31};
inline constexpr Rgb TEXT_PRIMARY{0xF5, 0xF5, 0xF7};
inline constexpr Rgb TEXT_SECONDARY{0xB3, 0xC1, 0xD6};
inline constexpr Rgb TIME_WHITE{0xFF, 0xFF, 0xFF};
inline constexpr Rgb LAGUNA_CYAN{0x05, 0xCE, 0xEC};
inline constexpr Rgb LAGUNA_BLUE{0x14, 0x6E, 0xFF};
inline constexpr Rgb FALLBACK_ACCENT = LAGUNA_CYAN;
inline constexpr Rgb WARNING_AMBER{0xFF, 0xB4, 0x5C};
inline constexpr Rgb DARK_GLYPH{0x0B, 0x0D, 0x12};

float relative_luminance(Rgb rgb);
float contrast_ratio(Rgb a, Rgb b);
Rgb extract_adaptive_accent(std::span<const uint8_t> rgba_bytes);

} // namespace gogo::core
