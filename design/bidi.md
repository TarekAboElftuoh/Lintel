# Mixed-direction text (blueprint 1.5)

| What | Wrap | Helper (Windows) |
|---|---|---|
| Number with unit, IP, fingerprint, code, time | LRI `U+2066` … PDI `U+2069` | `format::ltr` |
| Names of files and devices | FSI `U+2068` … PDI `U+2069` | `format::own` |

Rules:

- Apply at display only. Never store, send, log or compare marked text.
- String tables hold `{placeholders}` with no marks. The caller wraps the value
  before substituting it, so nothing is wrapped twice.
- Accessibility labels use the same helpers.
- Western digits everywhere. Decimal units: 1 GB = 10^9 bytes.
- Long names ellipsize in the middle and keep the extension.
- Mirror layout, arrows and fibre direction in RTL. Never mirror the logo, QR,
  SAS digits or media icons.

| Placeholder | Wrapper |
|---|---|
| `{name}` `{title}` | `own` |
| `{size}` `{done}` `{total}` `{ip}` `{time}` | `ltr` |
| `{count}` `{n}` | plain digits |
| `{route}` `{side}` | another table entry, plain |
