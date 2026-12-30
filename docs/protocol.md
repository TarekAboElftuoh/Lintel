# Lintel wire protocol, version 2

Normative for every crate and client. All integers are **big-endian**. "Close" means: drop the
connection and send nothing. There is **no plaintext mode** and no fallback.

## 1. Connection layout

```
preface (27 B, clear) | handshake messages | [SAS records] | encrypted records ...
```

One TCP or RFCOMM connection is one **channel**: its own preface, handshake, keys and nonces.
RFCOMM service record name: `"Lintel"`, UUID: `7c1a2f64-9b3e-4d8a-a5c1-4c494e54454c`. Through ADB the
phone listens on the abstract sockets `<package>.usb` and `<package>.pair`, for uid 0 and 2000 only.
## 2. Preface and canonical prologue

```
preface  = magic[4] | version u8 | pattern u8 | offered_suites u16 | selected_suite u8
           | channel_type u8 | flags u8 | session_id[16]                         (27 B)
prologue = b"Lintel-v2" (9 B) | preface                                          (36 B)
```

| Field | Values |
|---|---|
| `magic` / `version` | `89 58 46 32` / `2` |
| `pattern` | `1` XXpsk3, `2` XX, `3` IK |
| `offered_suites` | bit 0 AESGCM, bit 1 ChaChaPoly; other bits must be 0 |
| `selected_suite` | `1` AESGCM, `2` ChaChaPoly; its bit must be set in `offered_suites` |
| `channel_type` | `1` Wi-Fi LAN, `2` USB (tethering or ADB), `3` Wi-Fi Direct, `4` RFCOMM |
| `flags` / `session_id` | `0` (none defined) / 16 CSPRNG bytes, initiator-chosen, **new per connection** |

- The **initiator** sends the preface once; both sides pass the 36-byte prologue to Noise.
- Suites are `Noise_<pattern>_25519_{AESGCM|ChaChaPoly}_SHA256`. Every build implements both.
  Initiator offers both and selects AESGCM only if both sides have AES hardware (QR or peer
  record); otherwise ChaChaPoly.
- Refuse and close: short preface, wrong magic/version, unknown value, nonzero flags,
  unoffered `selected_suite`, or `channel_type` mismatching the accepting listener.
- Bytes starting `TURB` are removed v1: show "Update the other device" locally, close.

## 3. Handshakes

Each handshake message is `len u16 | message`, `len <= 4096`, with an **empty payload**.
The 5 s deadline covers first to last message. Refuse peer static key == local static key.

| Case | Pattern | Messages | Authenticated by |
|---|---|---|---|
| QR pairing | `XXpsk3` | 3 | one-time PSK and pinned PC static key |
| First pairing without QR | `XX` | 3 | six-digit SAS, both users confirm (section 4) |
| Paired peer | `IK` | 2 | pinned static keys |

**XXpsk3 (QR).** PSK index is always 3 (never on wire). PC shows QR and responds; phone dials
and compares PC static key with QR in constant time **before** msg 3. PSK is 256 random bits,
lives 120 s, burned by first completed handshake or 3 failures.
QR payload (encoded/decoded in **QR Byte Mode** raw bytes, never UTF-8 string mode):
`ver u8 = 1 | pc_static[32] | psk[32] | aes_hw u8 | count u8 | count x (family u8 (4|6),
addr[4|16], port u16) | ssid_len u8 | ssid | pass_len u8 | passphrase`.
Validate: `aes_hw in 0..=1`, `1 <= count <= 16`, `port != 0`, every IP passes §10 local-only
(excluding loopback/multicast/broadcast/unspecified), `ssid_len in 0 | 1..=32`,
`pass_len in 0 | 16..=63` (printable ASCII, per-session), `(ssid_len == 0) == (pass_len == 0)`,
no trailing bytes. With an `ssid` the phone opens that Wi-Fi Direct group, the PC joins, beacons, is dialed.

**IK (reconnect).** Msg 1 is exactly 96 B, empty payload (replayable). Responder scans peers in
constant time, rejects an ephemeral key in that peer's last 256, and closes uniformly on error.
**Responder sends no record and takes no action until the initiator's first record decrypts to
a matching `HELLO`** (§6). On simultaneous dial for the same `channel_type`, the smaller static
public key (bytewise) survives and the other closes.

## 4. Vaudenay commit-reveal SAS (after `XX`)

`h` = handshake hash, `s_I`/`s_R` = static keys, `||` = concat. Encrypted records (§5), raw
plaintext (**not a frame**). `r_I`/`r_R` are 32 CSPRNG bytes. No typed PIN, no SPAKE2.

1. I -> R: `C_I = BLAKE3_keyed(key = h, "Lintel-SAS-Commit-v2" || s_I || s_R || r_I)`
2. R -> I: `r_R`. Responder counts a failed attempt **before** sending; refunded on success.
3. I -> R: `r_I`. R recomputes `C_I` in constant time; mismatch closes.
4. `d = BLAKE3("Lintel-SAS-v2" || h || s_I || s_R || r_I || r_R)`;
   `code = u64(d[0..8]) mod 1_000_000`, shown as `XXX XXX`.
5. After user taps **Match**, each side sends `b"Lintel-SAS-Match-v2"`.
6. Only after sending and receiving Match may a side store the peer key or send frames.

- **Display rule (supersedes `security_audit.md` §1):** Before mutual Match, display **only**
  `XXX XXX` (+ local transport type) — never a peer device name. Authenticated `HELLO.name`
  appears immediately post-Match with an unpair/rename action.
- **Timeouts & concurrency:** 5 s deadline for `C_I -> r_R -> r_I`; **`SAS_TTL = 120 s`**
  (matching `lintel-crypto`) for mutual Match confirmation. Hold the handshake slot (or cap at
  4 concurrent unauthenticated SAS sessions) until SAS completes or closes.

## 5. Record layer

```
record = len u16 | nonce u64 | ciphertext (plaintext + 16 B AEAD tag)
len    = 8 + plaintext_len + 16          (len field itself not counted)
```

| Channel | max `len` | max plaintext | max frame body |
|---|---|---|---|
| Wi-Fi LAN, USB, Wi-Fi Direct | 65535 | **65511** | **65489** |
| RFCOMM | 8216 | **8192** | **8170** |

- Reject `len < 24` or above channel max before allocating; close.
- Until a peer is authenticated and its `HELLO` accepted, max `len` is **4096**.
- Nonce is a per-direction counter from 0 (SAS records included); never derived from offsets or
  retries. Each channel **must emit records in strict nonce order** (serialize writes by nonce,
  or bound parallel-sealed in-flight records `< 1024` with strictly ordered control frames).
- Receiver keeps a 1024-record sliding window advancing only after authentication. Any
  **`Replay`** (duplicate or too-old nonce) or AEAD failure **closes the channel** (no silent
  drop on TCP/RFCOMM).

| Per direction | Soft: start new `IK` channel | Hard: close |
|---|---|---|
| Plaintext bytes / Records / Age | 64 GiB / 2^24 - 2^16 / 55 min | 128 GiB / 2^24 / 60 min |

Re-handshake: the side that dialed a channel dials it again at its soft cap, and retries until the
hard cap; the new channel replaces the old one, whose unacknowledged ranges are sent again. RFCOMM
allows one connection per service between two devices: that channel closes first, then is redialed.

## 6. Frames

A record holds one or more whole frames; **a frame never spans records**.

```
header (22 B) = type u8 | flags u8 = 0 | transfer u32 | file u32 | offset u64 | len u32
```

Reject (`ERROR(12)` + close): unknown type, nonzero flags, `len` above channel max or past
record end, `offset + len` overflow, nonzero unused header fields, or trailing body bytes
(except `HELLO`). `str8`/`str16` = `u8`/`u16` length + UTF-8. Sanitize/reject ASCII control
and Unicode BiDi override/isolate chars in `HELLO.name` and `OFFER.title`.

| # | Type | Header use | Body |
|---|---|---|---|
| 1 | HELLO | - | `session_id[16]` `channel_type u8` `group_id[16]` `caps u32` `name str8` (<=64 B) |
| 2 | OFFER | transfer | `entries u32` (0 = unknown) `bytes u64` (0 = unknown) `title str16` (<=255 B) |
| 3 | ACCEPT | transfer | `conflict u8` (1 keep both, 2 skip, 3 replace) |
| 4 | DECLINE | transfer | `code u16` |
| 5 | MANIFEST | transfer, file=first idx | entries (see below; >= 1 entry required) |
| 6 | RANGE | transfer, file, offset | file bytes |
| 7 | ACK | transfer, file, offset | `len u64` `status u8` (see below) |
| 8 | CREDIT | - | `granted u64`: monotonic total RANGE body bytes allowed on this channel |
| 9/10 | PING/PONG | - | `token[8]` (echoed in PONG) |
| 11 | ABORT | transfer (0 = all) | `code u16` |
| 12 | DONE | transfer, file, offset | `scope u8` + scope payload (see below) |
| 13 | CLIP | transfer=clip_id, offset | `total u32` (1..=1 MiB; PNG 16 MiB) `kind u8` (1 UTF-8, 2 PNG, opt-in) `bytes` |
| 14 | ERROR | transfer, file | `code u16` (`file = 0xFFFFFFFF` for transfer-wide error) |
| 15 | PATHS | - | `seq u32` `count u8` (0..=8) `[kind u8 (1..=3), family u8 (4/6), addr, prefix u8, port u16]` |
| 16 | CADENCE | - | `max_silence_ms u32` (`100..=60000`) |

- **HELLO:** First frame on every channel (initiator, then responder; alone in initiator's first
  record). **Both** sides validate `session_id` (matches preface), `channel_type`, zero unused
  header fields, and `group_id != [0; 16]` (including `IkInitiator`). Ignore trailing bytes and
  unknown `caps` bits (`caps` bit 0 = `AES_HW`, bit 1 = `PATHS`, bit 2 = `CADENCE`, bit 3 = `PICTURE`).
- **PATHS (cap bit 1):** Full replacement list of local IP listeners over an authenticated lane;
  never sent to a peer lacking bit 1. Ignore `seq <= prev` (reset on new `group_id`). Accept at
  most **4/s** (`ERROR(12)` + close on excess or malformed). Dial only if `is_local` **and**
  on-link for a local interface, always via full `IK` handshake. Never log addresses.
- **CADENCE (cap bit 2):** "I stay silent on this lane at most this long" (`100..=60000` ms; a
  receiver counts at most 5000). Sent first and before each rhythm change (§8.6), never
  without bit 2.
- **OFFER & Transfer IDs:** Chosen by offerer, never 0; bit 31 = 1 iff offerer has the larger
  static key. Receiver validates `transfer != 0` and bit 31 `== (remote_static > local_static)`
  (else `ERROR(12)` + close). Persist and reuse across restarts for resume.
- **MANIFEST:** Entry: `kind u8` (1 file, 2 folder) `path str16`, plus `size u64` `mtime_ms i64`
  for files. Never split; >= 1 entry. Entry `k` has index `header.file + k`. Receiver enforces
  sequential `header.file == next_index` across the transfer (reject gaps/mismatched retries
  with `ERROR(12)` + close). Path > 8148 B on RFCOMM-only fails with `ERROR(13)`.
- **DONE:** `scope=1` leaf (`offset % 1 MiB == 0 && offset < size`, BLAKE3 of leaf, 32 B; max
  3 retries before `ERROR(9)`); `scope=2` file (`offset=0`, 32 B root
  `BLAKE3("Lintel-FileRoot-v2" || leaf_0 || ... || leaf_{n-1})`; 0-byte file has 0 leaves and
  sends no `scope=1`; mismatch sends `ERROR(9)`); `scope=3` transfer (`file=0, offset=0`,
  empty); `scope=4` manifest (`file=0, offset=0`, `count u32`).
- **ACK:** `status`: `1` stored, `2` verified, `3` resend, `4` MANIFEST received (`file`=first
  idx, `len`=count), `5` file committed (`len`=size), `6` transfer complete (`file=0, len=0`),
  `7` manifest complete (`file=0, len`=total entries), `8` file skipped (`len=0`). Statuses 4-8
  use `offset=0`. **Resume:** before `ACK(4)` on the same channel, receiver sends `ACK(2)`
  strictly for **digest-verified extents** (`FileResume::verified()`), never unverified bytes,
  and **must re-emit `ACK(2)` + `ACK(4)`** on duplicate `MANIFEST` failover retries.
- **CREDIT:** `granted` must be monotonically non-decreasing; decreasing `granted` or `RANGE`
  bytes exceeding `granted` triggers `ERROR(12)` + close.
- **CLIP:** `clip_id != 0` monotonic; `total in 1..=1 MiB` (PNG 16 MiB; above 1 MiB only to a peer
  with bit 3, never on RFCOMM), `offset + bytes.len() <= total`, consistent `(total, kind)` per `clip_id`. Drop (or reply `ERROR(11)`) when disabled.

## 7. Limits and timeouts

| Item | Value |
|---|---|
| Unauth memory/conn / Concurrent handshakes | 4 KiB / 8 whole process (<= 4 in SAS) |
| Handshake / SAS commit-reveal / `SAS_TTL` | 5 s / 5 s / 120 s |
| Backoff per key (256 LRU) | 1, 2, 4 ... 300 s (pre-auth: IPv4 or IPv6 /64; post-`IK` m1: static key) |
| Pairing screen | only while open; 3 failures/opening or 10/hr close it |
| Entries / Path nodes / Path memory | 1,000,000 / 1,000,000 / 64 MiB (raw + folded + 96 B/node) |
| Path rules | relative `/`-sep, depth <= 64, component <= 255 B, NFC + full case-fold collision |
| Path rejects | `< > : " \| ? *`, control/BiDi chars, `.`, `..`, trailing dot/space, device names |
| Extents/file (rx & verified) / Leaf / Unit | 4096 each / 1 MiB / 64 KiB; rx buffers 32 MiB PC, 16 MiB Android |

## 8. Multi-channel bonding and failover

1. Channels bond on **authenticated peer static key** + received `HELLO` `group_id` (random per app
   run, non-zero), never on `session_id`. A new `group_id` of the same `remote_static` closes all
   channels of the old one, and ends (14) sends past their OFFER and receives not mentioned for 3 s.
2. Each channel handshakes independently. One active channel per `channel_type` per group;
   newer authenticated channel replaces it. Initial CREDIT is 0.
3. Sender cuts files into 64 KiB units; channels **pull** work when credited and only if faster
   than peers. Beside a healthy faster link RFCOMM takes data only from 8 MiB of queued bytes up.
4. Sender owns a range until `ACK(1)` or `ACK(2)`; channel death or `ACK(3)` requeues it.
   Order holds within one channel (§5). Idempotent control frames resend on another channel if
   unanswered: OFFER (ACCEPT/DECLINE), ACCEPT (MANIFEST), MANIFEST (ACK 2+4), DONE leaf
   (ACK 2/3), DONE file/transfer/manifest (ACK 5/8, 6, 7), ABORT/DECLINE (until peer stops).
   RANGE follows its file's `ACK(4)`. Hold early DONE; drop late frames of aborted transfers.
5. Receiver skips bytes already held. With the queue empty, an idle channel copies ranges of a SUSPECT
   or slow one: `max(4 MiB, 1 %)`, plus any silent for over 1 s.
6. **Rhythm:** *busy* = a transfer offered or running, or under 3 s since file bytes or a new
   channel. Idle PING every 100 ms busy (RFCOMM 1 s); at rest 5 s to a `CADENCE` peer, else 250 ms
   (1 s). `CADENCE` precedes a change; speeding up also PINGs. **SUSPECT:** bytes in flight and
   silent `max(300 ms, 2 x best RTT)`; or silent `max(600 ms, 3 x RTT, 2 x cadence + 100 ms)`, on
   RFCOMM `max(2.5 s, 2 x cadence + 500 ms)`. On turning busy, a peer with cadence > 1 s must be
   heard within `max(600 ms, 3 x RTT)` (RFCOMM 2.5 s). No work or control until any authenticated
   record. Closed after `max(5 s, 4 x smoothed RTT, 4 x record send time, 4 x cadence)`, at most
   30 s. Redial jittered 250 ms to 8 s. Dial only a `channel_type` that is missing or due for new
   keys, typed by the **own** interface. ADB counts as USB, never beside tethering.
   Beacons are anonymous: at most 3 refused `IK` per host in
   15 min unless that device has another channel up, none while pairing, at most 6 dials at once.
7. PING, PONG, ACK, CREDIT, ABORT preempt queued data. Credit/ACK never cross peers; all queues bounded.

## 9. Error codes (`code u16`)
Sent only on authenticated channels (handshake/SAS/AEAD failures close). `file = 0xFFFFFFFF`
for transfer-wide errors. Per-file: `6-10` (skipped also sends `ACK(8)`). Fatal: `1-5, 13, 14`;
channel-fatal: `12` (close); per-item/feature: `11`. Errors never carry paths, names or keys.

| Code | Name | Code | Name |
|---|---|---|---|
| 1 / 2 | cancelled / declined | 8 / 9 | source changed / digest mismatch |
| 3 / 4 | busy / no space | 10 / 11 | file exists (skipped) / unsupported |
| 5 / 6 | storage permission / invalid path | 12 / 13 | protocol violation (close) / limit exceeded |
| 7 | disk read or write failed | 14 | timeout |

## 10. Local-only rule
Unmap IPv4-mapped IPv6 (`::ffff:0:0/96`) before checks. Destinations must be on-link in RFC1918,
`169.254/16`, `fe80::/10`, `fc00::/7` or loopback; reject multicast, broadcast, unspecified
(`0.0.0.0`, `::`), `100.64/10`, `fd7a:115c:a1e0::/48` and VPN interfaces. Never listen on `0.0.0.0`
or `[::]`. No DNS except mDNS (rotating random id + port, no names/MACs). The first 8 bytes of a
beacon id are the same on all adapters of one device.
