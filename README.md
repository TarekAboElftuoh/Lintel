<div align="center">

# Lintel

**Encrypted local file and clipboard transfer for Windows, Android, and the browser.**

[![Latest Release](https://img.shields.io/github/v/release/TarekAboElftuoh/Lintel?color=6ef2c2&label=release)](https://github.com/TarekAboElftuoh/Lintel/releases/latest)
[![Web Edition](https://img.shields.io/badge/Web%20Edition-ta13.online%2FLintel-6ef2c2)](https://ta13.online/Lintel/)
[![License](https://img.shields.io/github/license/TarekAboElftuoh/Lintel)](LICENSE)

<br />

<img src="docs/media/03-live-transfer.gif" alt="Lintel live encrypted file transfer over LAN Direct with animated Optical Fibers" width="760" />

<sub>Real capture of a live transfer over LAN Direct (0 KB internet) — WebGL2 Optical Fibers reacting to live throughput and BLAKE3 verification.</sub>

</div>

---

## What Lintel does

- **Sends files and folders directly between devices.** Everything travels over your local network or USB cable, with a Rust core handling encryption and integrity checks.
- **Bonds every available link at once.** Lintel combines Wi-Fi LAN, USB tethering, Wi-Fi Direct, and Bluetooth RFCOMM into one transfer. If you unplug the cable or walk out of Wi-Fi range, the remaining links keep the transfer moving without restarting.
- **Works with any phone that has a browser.** Press **Browser** on Windows, scan the QR code (or type the 6-digit code at [ta13.online/Lintel](https://ta13.online/Lintel/)), and send files both ways with no app installed on the phone.
- **Syncs your clipboard (text and images).** Copy text or a picture on Windows and paste it on Android, or send copied items back to your PC.
- **Encrypts everything by default.** Devices verify a 6-digit SAS code during pairing (Noise XX + X25519), encrypt traffic with AES-256-GCM or ChaCha20-Poly1305, and check every chunk with BLAKE3. There is no plaintext fallback.
- **Stays offline until you ask.** No accounts, no cloud uploads, and no telemetry. The only two buttons that reach the internet are the signed update check and the Windows **Browser** bridge (which uses `signal.ta13.online` to introduce the two devices and `stun.cloudflare.com` to discover public addresses; files never touch either server).
- **Supports English and Arabic (RTL)** natively across Windows, Android, and Web.

## Windows desktop app

<table>
  <tr>
    <td width="33%">
      <img src="docs/media/windows-idle.png" alt="Lintel Windows desktop stage with live Optical Fibers" />
      <p align="center"><sub>Windows stage — live Optical Fibers, Send &amp; Connect</sub></p>
    </td>
    <td width="33%">
      <img src="docs/media/windows-connect.png" alt="Lintel Windows Connect sheet showing Nearby, QR code, 6-digit code, USB cable, No router, and Browser" />
      <p align="center"><sub>Connect sheet — Nearby, QR, 6-digit code, USB, No router, Browser</sub></p>
    </td>
    <td width="33%">
      <img src="docs/media/windows-browser-qr.png" alt="Lintel Windows Browser button QR and 6-digit code sheet" />
      <p align="center"><sub>Browser button — QR &amp; 6-digit code for any phone</sub></p>
    </td>
  </tr>
</table>

## Every state in motion

All five captures below are real off-screen recordings of live transfers — no mockups or staged animations.

<table>
  <tr>
    <td width="50%">
      <img src="docs/media/01-idle-connect.gif" alt="Idle Optical Fibers stage opening the Connect QR and 6-digit code sheet" />
      <p align="center"><sub><b>1. Before connecting</b> — calm Optical Fibers and Connect sheet (QR, 6-digit code, 0-KB offline hotspot)</sub></p>
    </td>
    <td width="50%">
      <img src="docs/media/02-sas-pairing.gif" alt="Real Noise XX handshake and 6-digit Vaudenay SAS code match" />
      <p align="center"><sub><b>2. Encrypted pairing</b> — live Noise XX handshake and 6-digit Vaudenay SAS lock-in</sub></p>
    </td>
  </tr>
  <tr>
    <td width="50%">
      <img src="docs/media/04-pause-resume.gif" alt="Instant zero-bleed Pause shifting Optical Fibers to amber and snapping back on Resume" />
      <p align="center"><sub><b>3. Pause &amp; Resume</b> — zero-bleed pause shifts the fibers to amber (0 MB/s), then resumes cleanly</sub></p>
    </td>
    <td width="50%">
      <img src="docs/media/05-cancel-transfer.gif" alt="Two-step coral Confirm cancel guard and clean reset back to ready queue" />
      <p align="center"><sub><b>4. Safe Cancel</b> — two-step <code>Confirm cancel</code> guard stops immediately and keeps your queue ready</sub></p>
    </td>
  </tr>
</table>

---

## Speed: measured vs. hardware ceiling

Numbers below come from real transfers and `lintel-bench --release` runs, with SHA-256 verified on every file.

### Real device measurements (Windows PC → Android 16 phone, 500–600 MB)

| Link configuration | Measured speed | Notes |
|---|---|---|
| Router Wi-Fi alone | **25 MB/s** | 5 GHz router link |
| Wi-Fi Direct alone | **27–31 MB/s** | Direct radio link (no router) |
| USB tethering alone | **30 MB/s** | Limited by the phone's USB 2.0 port |
| Wi-Fi + USB bonded | **50–52 MB/s** | Simultaneous lanes |
| Wi-Fi Direct + USB bonded | **59–60 MB/s** | Simultaneous lanes |
| **Wi-Fi + USB + Wi-Fi Direct bonded** | **67–70 MB/s** | Screen off (60 MB/s screen on); phone radio + USB 2.0 were the bottleneck |
| Mid-transfer Wi-Fi drop (USB kept) | **32–50 ms** pause | Zero corruption, identical SHA-256 |

### Engine ceiling and faster hardware

On the same Windows PC over encrypted local loopback (`lintel-bench --release`):

- **End-to-end encrypted engine throughput:** **526 MB/s** (1 lane) up to **596–603 MB/s (~4.8 Gbps)** across 2–3 bonded lanes.
- **Single-core crypto throughput:** AES-256-GCM at **4,234 MB/s** (PC) and **2,115 MB/s** (ARM64 phone); BLAKE3 hashing at **~4,500 MB/s**.

The test phone above topped out around **70 MB/s** because of its USB 2.0 port (480 Mbps theoretical, ~30–35 MB/s practical) and shared 5 GHz Wi-Fi channel. Because the engine sustains ~600 MB/s encrypted, faster hardware scales with the physical link:

| Hardware link | Theoretical link rate | Practical ceiling with Lintel |
|---|---|---|
| USB 2.0 tethering | 480 Mbps | ~30–38 MB/s |
| Gigabit Ethernet / Wi-Fi 6 | 1–1.2 Gbps | ~100–115 MB/s |
| USB 3.0 / 3.2 tethering | 5 Gbps | ~350–450+ MB/s (storage-limited) |
| Bonded USB 3.x + Wi-Fi 6E / 2.5GbE | Combined lanes | Up to **~600 MB/s** engine ceiling (disk-limited on most devices) |

---

## Downloads

Get the latest installers from [GitHub Releases](https://github.com/TarekAboElftuoh/Lintel/releases/latest) or open the Web Edition directly:

| Platform | File / Link | Notes |
|---|---|---|
| **Web Edition** | [ta13.online/Lintel](https://ta13.online/Lintel/) | No install needed; works on Android, iOS, Windows, macOS, and Linux |
| **Windows (x64)** | `Lintel-vX.Y.Z-windows-x64.exe` / `portable.zip` | Unsigned binary; SmartScreen may warn on first run |
| **Android — Standard (Official)** | `Lintel-vX.Y.Z-android-arm64.apk` | Official browser-installable APK (also linked on [ta13.online/Lintel](https://ta13.online/Lintel/)) |
| **Android — Full Edition (ADB)** | `Lintel-vX.Y.Z-android-arm64-full.apk` | Adds automatic background Phone → PC clipboard sync (**requires ADB install**) |

---

## Android editions & installation

Lintel ships two Android APKs signed with the same release key so you can pick between effortless browser installation and automatic background clipboard sync.

### 1. Standard Edition (`Lintel-vX.Y.Z-android-arm64.apk`) — Official / Browser Install

This is the official APK linked on [ta13.online/Lintel](https://ta13.online/Lintel/).

- Installs directly from Chrome, Brave, or any file manager with **no Google Play Protect block**.
- **PC → Phone clipboard:** automatic in the background for text and images.
- **Phone → PC clipboard:** one tap via **Send to PC** in the text selection menu, the **Send copied text** Quick Settings tile, the Share sheet, or opening Lintel.

### 2. Full Edition (`Lintel-vX.Y.Z-android-arm64-full.apk`) — Full Auto-Copy via ADB

Includes `CopyWatch` (`AccessibilityService`) so copying text or images in any app on your phone sends them to your paired PC automatically.

> **Why does the Full Edition require ADB?**
> Android 10–16 blocks background apps from reading the clipboard, and **Google Play Protect Enhanced Fraud Protection** hard-blocks any APK downloaded from a browser if it declares `BIND_ACCESSIBILITY_SERVICE`. Installing via **ADB** over USB is the official Android install path that avoids the browser-sideload block without rooting your phone.

#### How to install the Full Edition

1. **Enable USB Debugging on your phone:**
   - Open **Settings → About phone** and tap **Build number** 7 times to unlock **Developer options**.
   - Open **Settings → System → Developer options** and turn on **USB debugging**.
2. **Download `Lintel-vX.Y.Z-android-arm64-full.apk`** from [GitHub Releases](https://github.com/TarekAboElftuoh/Lintel/releases/latest) onto your PC and plug in your phone via USB (accept *"Allow USB debugging"* on the phone).
3. **Install using either method:**
   - **Option A — Easiest (Browser, no downloads): [Tango ADB](https://app.tangoapp.dev)**
     1. Open [app.tangoapp.dev](https://app.tangoapp.dev) in **Chrome** or **Edge**.
     2. Click **Add → USB**, select your phone, and click **Connect**. *(If `adb` is already running on your PC, stop it first with `adb kill-server` so the browser can claim the USB connection.)*
     3. Open **Install APK** and pick `Lintel-vX.Y.Z-android-arm64-full.apk`.
   - **Option B — Command Line (ADB Platform-Tools):**
     Download [SDK Platform-Tools](https://developer.android.com/tools/releases/platform-tools) and run:
     ```powershell
     adb devices
     adb install -r Lintel-vX.Y.Z-android-arm64-full.apk
     ```
4. **Enable automatic copy inside Lintel:**
   - Open **Lintel → Settings → Clipboard sync** and turn on **Lintel automatic copy** in Android Accessibility settings.
   - *(If Android shows "Restricted setting", open **App info → ⋮ → Allow restricted settings**, then enable it in Accessibility.)*

---

## Security & verification

- Protocol specification: [docs/protocol.md](docs/protocol.md)
- Vulnerability reporting and release verification (`SHA256SUMS.txt` & `gh attestation verify`): [SECURITY.md](SECURITY.md)

---

## Repository layout

```text
crates/
  lintel-crypto/    Noise XX, X25519, Vaudenay SAS, AEAD, BLAKE3 Merkle trees
  lintel-proto/     Binary wire protocol & framing
  lintel-core/      Multi-transport scheduler, bonding, failover, clipboard engine
  lintel-webrtc/    Native WebRTC driver & STUN/room signaling for Browser connect
  lintel-app/       Windows desktop app (Slint + FemtoVG OpenGL)
  lintel-jni/       ARM64 JNI bridge for Android
  lintel-update/    Signed Ed25519 update verifier
  lintel-bench/     Loopback & multi-lane throughput benchmarks
android/            Jetpack Compose Android app (standard & full flavors)
web/                Svelte 5 + WebGL2 Web Edition (ta13.online/Lintel)
worker/             Cloudflare Worker for WebRTC room signaling & release API
design/             Shared design tokens, icons, and EN/AR strings
docs/               Protocol specification and media assets
scripts/            JNI build, benchmarking, and local release signing scripts
```

## Building from source

```powershell
# Rust tests & Windows release binary (GNU toolchain + MinGW)
cargo +stable-x86_64-pc-windows-gnu test --workspace
cargo +stable-x86_64-pc-windows-gnu build --release -p lintel-app --locked

# Android ARM64 JNI core + both APK flavors
.\scripts\build-jni.ps1
cd android
.\gradlew.bat testStandardReleaseUnitTest testFullReleaseUnitTest assembleStandardRelease assembleFullRelease

# Web Edition
cd web
npm ci && npm test && npm run build
```

## License

See [LICENSE](LICENSE).
