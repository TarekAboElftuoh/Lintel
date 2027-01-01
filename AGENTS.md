# TurboDrop — Project Rules

## Isolation & Scope
- All project changes stay strictly inside `C:\TurboDrop`.
- Never modify `%USERPROFILE%\.claude`, `.codex`, `.gemini`, or `.agents`.
- Do not modify the Master Skills Archive (`skills-library`).

## File & Token Economy
- Keep every created/edited file `<= 240` lines where practical.
- Use minimal, surgical edits; avoid speculative abstractions and duplicate code.
- Persist multi-step state in `.handoff/` (`task_plan.md`, `findings.md`, `progress.md`).

## Architecture Constraints (Non-Negotiable)
- **Rust core**, from-scratch rewrite.
- **100% offline**, except two things that run only when the user presses their button: one signed update check, and Browser on Windows, which asks `signal.ta13.online` to introduce a phone without Lintel and `stun.cloudflare.com` for this PC's public address. Files never pass through them, and no name is told. No telemetry, no other endpoints.
- **Multi-transport**: Wi-Fi LAN, USB/ADB/RNDIS, Wi-Fi Direct, Bluetooth RFCOMM with simultaneous bonding & single-channel failover.
- **Encrypted local transfer** across Windows PC, Android, and companion Web portal.
- Final architecture, security protocol, UI/UX framework, and TA13 Brand Kit identity owned by `Claude Opus 5.6`.

## Git & Review Hygiene
- Stage files by exact path only (never `git add .` or `git add -A`).
- Never commit secrets, keystores, `.env*`, build outputs, or `.handoff/`.
- Run cross-platform review checks before committing:
  - Security/crypto/unsafe diffs: `differential-review`, `rust-review`, `zeroize-audit`, `constant-time-analysis`.
  - Config/bind/handshake diffs: `insecure-defaults`.
  - Android native/service/UI diffs: `android-skills` (`performance`, `security`, `system`, `jetpack-compose`).
  - UI/motion diffs: `impeccable` (global) + `motion-design`.

## Approved Phase 0 Decisions (2026-12-28)
- Product name: **Lintel**. Fresh repository, no legacy history. The folder stays `C:\TurboDrop`; the protocol crate is `crates/lintel-proto`.
- Legacy `TURB v1` is dropped completely: no compatibility mode, **zero plaintext fallback**.
- UI direction: **Optical Fibers** ("fibre light"), approved, described in `.handoff/findings.md` section 8.
- USB: **USB Tethering is primary**; ADB is optional and used only when an ADB server already runs.

## Approved Windows UI PoC Decisions (2026-12-28)
- Windows UI stack locked to **`Slint 1.19 + renderer-femtovg`** (OpenGL; Parley+HarfRust handles Arabic/RTL without Skia/MSVC bloat).
- Wrap dynamic LTR numbers/units inside RTL Arabic strings with Unicode LRI/PDI (`\u{2066}` / `\u{2069}`).
- Windows targeted drag-and-drop uses a custom Win32 OLE `IDropTarget` bridge hooked after Slint HWND creation.
- All workspace crates use `lintel-*` naming.
