# Third-Party SDKs, Fonts & Asset Licensing Notice — Pandora Desktop

## 1. Fonts
Pandora Desktop uses **operating-system native system fonts only** (`Segoe UI`, `Roboto`, `system-ui`, `-apple-system`, `Consolas`, `monospace`). Zero third-party font files or remote font CDNs are bundled or loaded.

## 2. Icons & Design System
- **Google Material Design Icons (`google/material-design-icons`)**: UI SVG icons (`dashboard`, `terminal`, `verified_user`, `tune`, `gpp_good`, `play_arrow`, `refresh`, `delete_forever`) are inlined locally from Material Design Icons under the **Apache License 2.0**.
- **Material Design 3 / MUI Design Tokens (`mui/material-ui`)**: Surface elevation, tonal color roles, shape tokens, and state layers follow Material Design 3 / MUI conventions (MIT).
- **App Launcher Icons**: `src-tauri/icons/icon.png` and `src-tauri/icons/icon.ico` are original procedural assets generated in-repository for AGENT-PANDORA and licensed under `GPL-3.0-or-later`.

## 3. Third-Party Libraries (Audited, Zero Telemetry)
- `tauri` (Apache-2.0 / MIT): Native OS WebView window host.
- `reqwest` (Apache-2.0 / MIT): Loopback HTTP client (`127.0.0.1` only).
- `serde` & `serde_json` (Apache-2.0 / MIT): JSON serialization.
- `@tauri-apps/cli` (Apache-2.0 / MIT, devDependency only): Build-time bundler.
