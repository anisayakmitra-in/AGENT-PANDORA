# Third-Party SDKs, Fonts & Asset Licensing Notice — Pandora Desktop

## 1. Fonts
Pandora Desktop uses **operating-system native system fonts only** (`Segoe UI`, `system-ui`, `-apple-system`, `Consolas`, `monospace`). Zero third-party font files or remote font CDNs (e.g., Google Fonts) are bundled or loaded.

## 2. Icons & Visual Assets
`src-tauri/icons/icon.png` and `src-tauri/icons/icon.ico` are original procedural vector/raster assets generated in-repository for AGENT-PANDORA and licensed under `GPL-3.0-or-later`.

## 3. Third-Party Libraries (Audited, Zero Telemetry)
- `tauri` (Apache-2.0 / MIT): Native OS WebView window host.
- `reqwest` (Apache-2.0 / MIT): Loopback HTTP client (`127.0.0.1` only).
- `serde` & `serde_json` (Apache-2.0 / MIT): JSON serialization.
- `@tauri-apps/cli` (Apache-2.0 / MIT, devDependency only): Build-time bundler.
