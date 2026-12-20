# Lyrics and monitor scaling

Keep the current laptop reading size and improve external monitor legibility. Keep Compact lyrics at 13 DIP. Offer Auto (default), 90%, 100%, 120% in native Settings. Enable Auto for this user's installation. Preserve existing explicit choices on other installations.

## Approaches

The user chose monitor compensation over increasing the font on every screen. Use Windows effective DPI once and adjust the panel factor separately. Proposed calibration: 90% on this laptop at 125% Windows scale and 120% on its 100% desktop monitor. Use the internal display flag when available, default to 100% for unknown displays. Recompute on monitor and display changes.

The user chose selective YouTube matching over disabling lyrics entirely. Preserve Spotify, local LRC and online consent. Browser sessions may lack site identity. Normalize music titles, filter nonmusic and check artist, title, version and duration before accepting a result. Use the existing bounded cache. Show the Compact clock on uncertainty. Reconcile lyrics on playback discontinuities.

Replace the short fade with a 300 ms Compact slide and crossfade and 380 ms Expanded line progression. Preserve centered one-line Compact text across width changes. Seek directly across skipped lines. Respect reduced motion, native Windows Composition, no extra dependencies or idle polling.
