# Security Policy

## Cryptography and network boundaries

Lintel is designed for encrypted local transfers with no plaintext fallback:

- **Handshake & authentication:** Noise XX over X25519 with a 6-digit Vaudenay SAS comparison before devices are paired.
- **Transport encryption:** AES-256-GCM or ChaCha20-Poly1305 per lane, with automatic session key rotation.
- **Integrity:** BLAKE3 per-chunk Merkle verification on every file transfer.
- **Network scope:** All transfers run directly over local interfaces (Wi-Fi LAN, USB tethering, Wi-Fi Direct, Bluetooth RFCOMM) or direct peer-to-peer WebRTC. No telemetry or analytics exist. Only two user-triggered actions contact external servers:
  1. Checking for updates (GitHub Releases, verified against pinned Ed25519 release keys).
  2. Pressing **Browser** on Windows (`signal.ta13.online` for room introduction and `stun.cloudflare.com` for public address discovery). Files never pass through those servers.

Full protocol details are documented in [docs/protocol.md](docs/protocol.md).

## Verifying releases

Every GitHub Release ships with `SHA256SUMS.txt` and GitHub build provenance attestations:

```powershell
# Verify checksums
Get-FileHash .\Lintel-v2.2.0-windows-x64.exe -Algorithm SHA256

# Verify GitHub build provenance (requires GitHub CLI)
gh attestation verify .\Lintel-v2.2.0-windows-x64.exe --repo TarekAboElftuoh/Lintel
```

## Reporting a vulnerability

If you find a security issue in the protocol, cryptography, Windows app, Android app, Web Edition, or signaling worker:

1. **Do not** open a public GitHub issue with exploit details.
2. Use GitHub's private vulnerability reporting on the **Security** tab of this repository, or contact the maintainer directly via [ta13.online](https://ta13.online).
3. Include steps to reproduce, affected version/platform, and any relevant logs.
