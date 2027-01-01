# Lintel

Fast, encrypted local file & clipboard transfer across **Windows**, **Android**, and **Web** ([ta13.online/Lintel](https://ta13.online/Lintel/)).

- **Encrypted by default:** Noise XX + Vaudenay SAS verification + BLAKE3 integrity, zero plaintext fallback.
- **Multi-transport:** Wi-Fi LAN, USB Tethering (primary), Wi-Fi Direct, Bluetooth RFCOMM, and WebRTC Browser bridge.
- **Offline-first:** Transfers stay on your local network or direct peer link. Only two explicit user actions contact external servers: the signed update check, and the Windows **Browser** button (`signal.ta13.online` for room introduction + `stun.cloudflare.com` for public address).

---

## Downloads

| Platform | File | Notes |
|---|---|---|
| **Web Edition** | [ta13.online/Lintel](https://ta13.online/Lintel/) | No install required — works on any phone or PC browser |
| **Windows (x64)** | `Lintel-vX.Y.Z-windows-x64.exe` / `portable.zip` | Unsigned binary — SmartScreen may warn on first run |
| **Android — Standard (Official)** | `Lintel-vX.Y.Z-android-arm64.apk` | Browser-installable directly from [ta13.online/Lintel](https://ta13.online/Lintel/) or GitHub Releases (no Play Protect block) |
| **Android — Full Edition (ADB)** | `Lintel-vX.Y.Z-android-arm64-full.apk` | Full automatic background Phone → PC clipboard sync (**requires ADB install**) |

---

## Android Editions & Requirements

### 1. Standard Edition (`Lintel-vX.Y.Z-android-arm64.apk`) — Official / Browser Install
This is the official APK linked on [ta13.online/Lintel](https://ta13.online/Lintel/).
- Installs directly from Chrome, Brave, or any file manager with **zero Google Play Protect block**.
- **PC → Phone clipboard:** 100% automatic in the background (text & images).
- **Phone → PC clipboard:** 1-tap via **Send to PC** in the text selection menu, the **Send copied text** Quick Settings tile, Share Sheet, or opening Lintel.

### 2. Full Edition (`Lintel-vX.Y.Z-android-arm64-full.apk`) — Full Experience via ADB
Includes `CopyWatch` (`AccessibilityService`) so copying text or images anywhere on your phone automatically syncs to your paired PC in the background.

> **Why is ADB required for the Full Edition?**
> Android 10–16 blocks background apps from reading the clipboard, and **Google Play Protect Enhanced Fraud Protection** hard-blocks any APK downloaded from a browser if it declares `BIND_ACCESSIBILITY_SERVICE`. Installing via **ADB** over USB is the clean, official Android method that bypasses browser-sideload blocks without rooting your phone.

#### How to Install the Full Edition via ADB
1. **Enable USB Debugging on your Android phone:**
   - Open **Settings → About phone** and tap **Build number** 7 times to unlock **Developer options**.
   - Open **Settings → System → Developer options** and turn on **USB debugging**.
2. **Download `Lintel-vX.Y.Z-android-arm64-full.apk`** from [GitHub Releases](https://github.com/TarekAboElftuoh/Lintel/releases/latest) onto your PC and connect your phone via USB cable (accept *"Allow USB debugging"* on your phone).
3. **Install using either method:**
   - **Option A — Easiest (Browser, no downloads): [Tango ADB](https://app.tangoapp.dev)**
     1. Open [app.tangoapp.dev](https://app.tangoapp.dev) in **Chrome** or **Edge**.
     2. Click **Add → USB** (select your phone) and click **Connect**. *(If `adb` is already running on your PC, stop it first with `adb kill-server` so the browser can access the USB connection.)*
     3. Open **Install APK** and select `Lintel-vX.Y.Z-android-arm64-full.apk`.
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

## التثبيت على أندرويد (ملخص بالعربي)

- **النسخة الرسمية (`Lintel-vX.Y.Z-android-arm64.apk`):** دي النسخة الموجودة على [ta13.online/Lintel](https://ta13.online/Lintel/) وبتتثبت من المتصفح مباشرة بدون حظر Google Play Protect. النسخ من **الكمبيوتر ← الموبايل** أوتوماتيك بالكامل، ومن **الموبايل ← الكمبيوتر** بضغطة من زرار **ابعت للكمبيوتر** أو شريط الإشعارات.
- **النسخة الكاملة (`Lintel-vX.Y.Z-android-arm64-full.apk`):** بتضيف النسخ التلقائي الكامل في الخلفية من الموبايل للكمبيوتر، و**لازم تتثبت عن طريق ADB** من الكمبيوتر عشان Play Protect بتحظر تثبيت أي APK فيه صلاحية Accessibility من المتصفح:
  1. فعّل **USB debugging** من خيارات المطور على الموبايل ووصله بالكمبيوتر بالـ USB.
  2. حمّل ملف `Lintel-vX.Y.Z-android-arm64-full.apk` من [Releases](https://github.com/TarekAboElftuoh/Lintel/releases/latest).
  3. **أسهل طريقة بدون تنزيل برامج:** افتح [Tango ADB](https://app.tangoapp.dev) في **Chrome أو Edge** ← اضغط **Connect** ← **Install APK** واختار الملف *(لو عندك `adb` شغال على الكمبيوتر اقفله الأول بـ `adb kill-server`)* — أو بالأمر: `adb install -r Lintel-vX.Y.Z-android-arm64-full.apk`.
  4. افتح Lintel وفعّل **نسخ Lintel التلقائي** من إعدادات الـ Clipboard.
