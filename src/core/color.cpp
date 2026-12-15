#include "color.hpp"

#include <algorithm>
#include <cmath>

namespace gogo::core {

namespace {

float linearize_channel(uint8_t channel) {
    const float c = static_cast<float>(channel) / 255.0f;
    if (c <= 0.03928f) {
        return c / 12.92f;
    }
    return std::pow((c + 0.055f) / 1.055f, 2.4f);
}

} // namespace

float relative_luminance(Rgb rgb) {
    return 0.2126f * linearize_channel(rgb.r)
         + 0.7152f * linearize_channel(rgb.g)
         + 0.0722f * linearize_channel(rgb.b);
}

float contrast_ratio(Rgb a, Rgb b) {
    const float la = relative_luminance(a);
    const float lb = relative_luminance(b);
    const float l1 = std::max(la, lb);
    const float l2 = std::min(la, lb);
    return (l1 + 0.05f) / (l2 + 0.05f);
}

Rgb extract_adaptive_accent(std::span<const uint8_t> rgba_bytes) {
    if (rgba_bytes.size() < 4) {
        return FALLBACK_ACCENT;
    }

    double wr = 0.0;
    double wg = 0.0;
    double wb = 0.0;
    double total_w = 0.0;

    for (size_t i = 0; i + 3 < rgba_bytes.size(); i += 4) {
        if (rgba_bytes[i + 3] < 64) {
            continue;
        }
        const double r = rgba_bytes[i + 0];
        const double g = rgba_bytes[i + 1];
        const double b = rgba_bytes[i + 2];
        const double max_c = std::max({r, g, b});
        const double min_c = std::min({r, g, b});
        const double chroma = max_c - min_c;
        const double lum = (0.2126 * r + 0.7152 * g + 0.0722 * b) / 255.0;

        if (chroma < 18.0 || lum < 0.08) {
            continue;
        }
        const double weight = std::pow(chroma / 255.0, 2.0) * (0.4 + std::min(lum, 0.85));
        wr += r * weight;
        wg += g * weight;
        wb += b * weight;
        total_w += weight;
    }

    if (total_w <= 1e-6) {
        return FALLBACK_ACCENT;
    }

    Rgb candidate{
        static_cast<uint8_t>(std::clamp(std::lround(wr / total_w), 0L, 255L)),
        static_cast<uint8_t>(std::clamp(std::lround(wg / total_w), 0L, 255L)),
        static_cast<uint8_t>(std::clamp(std::lround(wb / total_w), 0L, 255L)),
    };

    for (int step = 0; step < 8; ++step) {
        if (contrast_ratio(candidate, SURFACE_BLACK) >= 4.5f &&
            contrast_ratio(candidate, DARK_GLYPH) >= 3.0f) {
            return candidate;
        }
        candidate.r = static_cast<uint8_t>(std::min(255, static_cast<int>(candidate.r) + 16));
        candidate.g = static_cast<uint8_t>(std::min(255, static_cast<int>(candidate.g) + 16));
        candidate.b = static_cast<uint8_t>(std::min(255, static_cast<int>(candidate.b) + 16));
    }

    if (contrast_ratio(candidate, SURFACE_BLACK) >= 4.5f &&
        contrast_ratio(candidate, DARK_GLYPH) >= 3.0f) {
        return candidate;
    }
    return FALLBACK_ACCENT;
}

} // namespace gogo::core
