# Changelog

## v0.1.0 — 2026-12-22

- First public release.
- Built-in AES key for the Fallen Doll / Paralogue 0.91 PAK v12 main archives.
- Reads both the 30 encrypted v12 main paks and the 10 unencrypted v7 `zz_*`
  update paks.
- Added `info`, `list`, `extract`, and `verify` commands.
- Batch extraction overlays update paks over base paks in a deterministic order
  and writes a game-root-relative directory tree.
- Added path sanitisation, glob filtering, dry-run mode, and overwrite
  protection.
- Vendored `repak` 0.2.3 with PAK v12 reading support and a read-only metadata
  API; removed unused native compression backends.
- 112 automated tests pass (100 repak read/write tests plus 12 fd-unpak unit,
  integration, and repak-internal tests); v0.91 full-content validation passed
  for all 158,565 entries.
