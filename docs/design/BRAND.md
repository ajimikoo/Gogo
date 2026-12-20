# Gogo visual identity

Write **Gogo** in prose and window titles. Use the lowercase [C1.5 wordmark](../../assets/gogo-wordmark.svg) for the logo. Keep the mascot off the island so it never competes with live content.

## Logo

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../../assets/gogo-horizontal-dark.svg">
  <img src="../../assets/gogo-horizontal-light.svg" width="320" alt="Gogo">
</picture>

Use the [light-background logo](../../assets/gogo-horizontal-light.svg) or [dark-background logo](../../assets/gogo-horizontal-dark.svg) at least 160 logical pixels wide. Leave half the width of the letter **o** clear on each side. Scale the entire artwork uniformly. Keep the original spacing, colours and silhouette.

| Surface | Artwork |
| --- | --- |
| Application icon | [Original](../../assets/logo.svg) with a cyan to blue gradient (#05CEEC to #214DFF) and #A4F6FF ripples |
| Windows notification area | [16 px tray icon](../../assets/logo-tray.svg) with solid #146EFF and white eyes |
| Single-colour output | [Monochrome](../../assets/logo-mono.svg) with transparent eyes |
| Settings and About | White wordmark on dark surfaces. For light backgrounds use #101114. |

Use Segoe UI Variable on the island and Segoe UI in Settings. Use Semibold for headings and Regular for body text.

## Upgrades

Keep the repository URL, Cargo targets, release filenames, single-instance identifiers, startup value and local data directory under their existing GogoIsland names. Changing these independently can break updates or hide existing settings, notes and tasks.
