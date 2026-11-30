---
name: steam-ultralite-launch-regression
description: Use this skill when validating SteamUltraLite direct game launch, compatibility status, process tracking, or fallback to the official Steam client on a Windows test machine.
---

# Validate a SteamUltraLite launch against the running release EXE

**Failure pattern:** Closing the Steam window can leave `steam.exe` running, so a game appears to work without Steam when it does not. Async capsule loading can move the launch button after a screenshot is taken.
**Verified by:** The stage 10 release candidate started KOLOBOK and Set Yourself on Fire from UltraLite. Their game EXEs were visible under `D:\Games`, `steam.exe` was absent, the client showed “В игре”, disabled repeat launch, then recorded a completed session after normal exit.

## Procedure

1. Read `docs/ULTRALITE_STABLE_PLAN.md` stage 10 and `apps/ultralite/compatibility.json`. Check installed AppID, BuildID, EXE path and PE machine bitness. Unknown or changed builds must use Steam.
2. Build `cargo test --locked --offline -p steam-ultralite --bin steam-ultralite` and `cargo build --locked --offline --release -p steam-ultralite`. Copy the release EXE to a new candidate folder; never overwrite a running candidate. Scan that exact copy with Kaspersky `avp.com SCAN <exe>` and record its SHA-256.
3. Close the previous UltraLite and exit Steam. Check `Get-Process steam-ultralite,steam -ErrorAction SilentlyContinue`; the Steam background process can remain after its window closes. Stop only the confirmed stale Steam process before a no-Steam test.
4. Launch the copied candidate, select an installed verified game, and wait for its capsule to load before locating the launch button. Check the displayed compatibility status and actual EXE after clicking Launch. Check `Get-Process steam` separately. For batches, derive the installed folder from `appmanifest_<AppID>.acf` `installdir`, never the displayed title.
5. While the direct child is running, verify “В игре” and a disabled launch button. Exit from the game's own menu. Verify child exit, restored launch button, and local session duration. Do not infer process status for `steam://run` launches.
6. Select an unknown AppID and verify the card offers only “Запустить через Steam”. Do not count a shown button as proof that the game itself ran.

## What didn't work

- Clicking fixed screen coordinates from a screenshot taken before capsule loading opened the game's folder instead of launching it. Wait for layout to settle and inspect the current screen.
- Trusting the Steam window being closed was insufficient; `steam.exe` remained in the background until checked and terminated.
- A batch inferred Tiny Bunny's folder from its title and failed to find the running process under the real `TinyBunny` folder. Stop the batch if a game process is not found; resolve paths from appmanifest before retrying.
- Everlasting Summer appeared after a 30-second timeout. A timeout means “not observed yet”, not a confirmed failure; recheck processes before launching the next game. Exclusive fullscreen can make `CopyFromScreen` fail until the game exits.

## Limits

- Two direct-launch checks do not satisfy the stage 10 matrix of 20 actually tested games. Record each untested engine or Steamworks/anti-cheat case as pending.
- Never type a Steam password or Guard code into test commands or this skill.
