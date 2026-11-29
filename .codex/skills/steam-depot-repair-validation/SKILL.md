---
name: steam-depot-repair-validation
description: Use this skill when validating SteamUltraLite game updates, file verification, repair, or resume against a real installed game. Isolate a copy, distinguish game-generated changes from missing files, and prove the source library was not modified.
---

# Validate Steam depot repair without changing the player's game

**Failure pattern:** A normal game run rewrites Ren'Py `.pyo` files; Steam manifests can give empty files a 20-byte zero SHA-1. A naive verifier reports false damage, and a naive installer cannot complete those empty files.
**Verified by:** On a copy of AppID 610670, the fixed verifier changed 110 reported mismatches to 106. Repair then changed 106 to 0; 106 originals were backed up, and the source app manifest SHA-256 remained unchanged.

## Procedure

1. Read `docs/ULTRALITE_STABLE_PLAN.md` and inspect the current `ultralite` diff. Keep the original Steam library read-only.
2. Select an owned, closed game. Copy its `steamapps/common/<folder>`, `steamapps/appmanifest_<AppID>.acf`, and every `<depot>_<gid>.manifest` named by `InstalledDepots` into a new library folder on E:. Never overwrite an existing test folder. Compare file count, total bytes, and app manifest SHA-256 between source and copy.
3. Build `cargo build --locked --offline --release -p steam-ultralite`. Scan the exact EXE with Kaspersky `avp.com SCAN <exe> /i0 /fa /RA:<log>`; inspect detections and skipped count. Launch that exact artifact.
4. Add the copied library through **Обзор…**. If the source library has the same AppID, remove only its path from UltraLite's library list for this test; `scan_roots` displays one game per AppID. Do not delete source files.
5. Run **Проверить целостность** first. Investigate mismatches before repair. For a local cached manifest, parse it with `depot::Manifest::parse`; compare file sizes and SHA-1. `verify.rs` contains an ignored, read-only diagnostic test activated with `ULTRALITE_DIAG_LIBRARY` and `ULTRALITE_DIAG_APPID`.
6. Repair only the copy. Recheck file counts in the UI and against the local cached manifest. Confirm originals of modified files exist under `steamapps/common/.steam-ultralite-backups/<folder>/`. Recheck the source manifest and representative source files by SHA-256.
7. Run `cargo test --locked --offline -p steam-ultralite -p depot` and `deslop-please steam-ultralite`. Report manual gaps separately from passing tests. Restore the original library path in the UI when testing ends.

## Gotchas

- A 20-byte zero SHA-1 is valid only for an empty file. Do not disable hashing for nonempty files.
- A game-generated `.pyo` mismatch does not prove malware or a broken game. Keep backups before replacing it.
- `steamapps` may be on a different drive than the official Steam client. Copy depot manifests into the test library's own `depotcache`.
- Kaspersky `/i0` is report-only; inspect the actual log and hash the scanned artifact.
- Account credentials stay in the client window. This procedure needs no password or token in commands.

## What didn't work

- Adding the copy while the original path was first in the list showed `0 игр` for E:; the shared AppID was deduplicated. Removing the original path from the UI list exposed the copy.
- Treating all SHA-1 mismatches as corruption reported four empty Steam files incorrectly. Their manifest SHA-1 was all zeros, not the standard SHA-1 of empty bytes.
- Repairing the source library would have overwritten game-generated files. The separate E: copy allowed a real repair test without touching the player's game.
