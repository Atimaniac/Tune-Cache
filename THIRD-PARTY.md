# Third-party components

Tune Cache uses the components below. They are included unchanged.

## Inter (interface font)

- Files: `assets/Inter-Regular.ttf` and `assets/Inter-SemiBold.ttf`
  (Inter 4.1), embedded in `tunecache.exe`
- Source: https://github.com/rsms/inter
- Author: The Inter Project Authors
- License: SIL Open Font License 1.1

## Tune Center

- Source: https://github.com/Atimaniac/tune-center
- License: GPL-3.0-or-later
- The tray icon, language and elevation modules (`src/tray.rs`,
  `src/i18n.rs`, `src/elevation.rs`), the icon and the read-tracking approach
  of its Fast Load page come from Tune Center, by the same author.

## Rust crates

Built with `eframe`/`egui` (MIT OR Apache-2.0), `serde` and `serde_json`
(MIT OR Apache-2.0), `windows` (MIT OR Apache-2.0) and `winresource` (MIT).
The full dependency list with versions is in `Cargo.lock`.
