# Laguna Design System

GogoIsland uses the **Laguna** visual identity, inspired by Apple macOS and iOS Dynamic Island craft (`docs/selat-05/Selat-05.html`).

## Visual Principles

- **Pure Obsidian Surface**: Deep `#000000` island body with zero harsh outer borders and zero neon glow effects.
- **Dynamic Contrast-Checked Accents**: Fallback Laguna cyan (`#05CEEC`) or album-art-extracted accent brightened automatically to maintain `>= 4.5:1` contrast against `#000000` and `>= 3.0:1` against dark glyphs.
- **Crisp Native Typography**: DirectWrite rendering with `Segoe UI Variable` / `Segoe UI` hierarchy, tabular numerals for clocks/timers, and clean truncation.
- **Iconography**: Vector Direct2D paths rendered onto cached high-DPI surfaces with pixel-aligned geometry.
- **Shapes**:
  - **Notch**: Seamless top-edge anchor with symmetric concave outer shoulders.
  - **Capsule**: Floating pill with `CAPSULE_TOP_GAP_DIP` offset and uniform corner radius.
- **Native Settings Dialog**: Dark-mode Win32 window (`DWMWA_USE_IMMERSIVE_DARK_MODE`) with owner-drawn Notch/Capsule Laguna preview cards matching the island aesthetic.
