# Privacy & Zero-Telemetry Policy — Pandora Desktop

**Effective Date:** December 18, 2026  
**Project:** AGENT-PANDORA (`Pandora Desktop`)  
**Repository & Contact:** https://github.com/anisayakmitra-in/AGENT-PANDORA

## 1. Zero Telemetry & Zero User Data Collection
Pandora Desktop is a **100% local-first** application. It does **not** collect, transmit, sell, or share any personal data, analytics, crash reports, usage telemetry, IP addresses, or device identifiers with the maintainers or any third party.

## 2. Strictly Local Network Boundary
The desktop app communicates **only** with your local loopback address (`http://127.0.0.1:<port>`) to talk to your own local `pandora` CLI runtime. Content Security Policy (`connect-src 'self' http://127.0.0.1:*`) blocks external web tracking calls.
*(If you configure an external AI model provider inside the `pandora` CLI, requests go directly from your machine to the provider you chose under that provider's own privacy policy.)*

## 3. Cookies & Tracking Technologies
Pandora Desktop sets **zero tracking cookies, zero advertising cookies, and zero third-party analytics cookies**. Because no non-essential cookies or trackers are used, no tracking consent banner is required.

## 4. Third-Party SDKs
Pandora Desktop includes **zero** advertising, analytics, or telemetry SDKs. It uses only open-source Rust crates (`tauri`, `reqwest`, `serde`, `serde_json`) compiled locally.

## 5. Children's Privacy
Pandora Desktop does not collect personal information from anyone, including children under 13 (COPPA) or 16 (GDPR).

## 6. Email Communications
Pandora Desktop does not collect email addresses and sends zero marketing or promotional emails.

## 7. Data Deletion Request (Local Wipe)
Because all data stays on your device (`%LOCALAPPDATA%\Pandora\data` or `PANDORA_DATA_DIR`), you have full control at all times. You can delete all local Pandora Desktop/CLI data immediately using the **Delete All Local Data** button inside **Privacy & Legal** in the app, or by deleting that folder manually.
