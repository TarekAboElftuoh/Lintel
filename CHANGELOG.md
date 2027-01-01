# Changelog

All notable releases of Lintel are documented here.

## [v2.2.0] - 2027-01-01

- **Windows Browser connect:** Pair any phone without installing an app by scanning a QR code or entering a 6-digit room code at `ta13.online/Lintel`.
- **Two-way clipboard images & text:** Share copied pictures and text between Windows and Android.
- **Two Android APK editions:**
  - `Lintel-v2.2.0-android-arm64.apk` (Standard): browser-installable with zero Google Play Protect block.
  - `Lintel-v2.2.0-android-arm64-full.apk` (Full): adds background automatic Phone → PC clipboard sync (`CopyWatch`) for ADB installation.
- **Web Edition resilience:** Paired web transfers survive app switching / frozen mobile tabs for up to 5 minutes and resume automatically.
- **Signaling hardening:** Per-IP join rate limiting (`30/min`) and stricter Radar auth on `signal.ta13.online`.

## [v2.1.0] - 2026-12-30

- **Multi-transport bonding:** Simultaneous Wi-Fi LAN, USB tethering, and Wi-Fi Direct lanes with automatic failover and Bluetooth RFCOMM fallback.
- **Web Edition (`ta13.online/Lintel`):** Svelte 5 + WebGL2 Optical Fibers UI, multi-lane WebRTC striping, and 0-KB offline hotspot QR pairing.
- **Unified Optical Fibers design & motion** across Windows (Slint + FemtoVG), Android (Jetpack Compose), and Web, with full English and Arabic RTL support.
- **Signed update verification** and Windows Portable mode.

## [v2.0.0] - 2026-12-29

- Ground-up Rust core rewrite (`lintel-core`, `lintel-crypto`, `lintel-proto`) with Noise XX, Vaudenay SAS, BLAKE3 Merkle trees, and zero plaintext fallback.

## [v1.0.0] - 2026-12-28

- Initial release.
