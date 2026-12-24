# REVOLVE: handoff, 24 December 2026

## Where things stand

- Everything in the 23 December handoff is finished and in `src/`.
- `revolve_architectural_dynamic_level_design_spec.md` has been built. What differs from it, or is missing, is listed below.
- 241 tests: 237 pass, 4 are optional diagnostics that only run on request. Clippy is clean. `target/release/revolve.exe` is current.
- The user's save (`%APPDATA%\Revolve`) loads, and holds their climb at the foot of stratum III. It gained `learned: [Dash]` at 08:57 on 24 December. Only hand play on a real save writes that, so the user probably tried that morning's first build, which had the platform work but not the level spec.
- **The level spec has not been played by hand, as far as is known.** Its difficulty has only been judged by the bot.

## What the user asked for, and what was done

From their first play session:

| Feedback | Answer |
| :-- | :-- |
| "I can't jump to the first platform" (stratum II) | Prompts name the real button and stay until the move has been done. The pause screen lists every move owned |
| "Make it clear that you can jump through a platform" | Anything you can jump up through is an open grate with climbing green arrows, brighter when you are underneath |
| "The player's head goes through solid platforms" | Stone blocks from below. Characters are drawn in front of grates, never cut in half |

## The level design spec

Every section is represented. The parts worth knowing:

- **Schema (section 8):** `TowerFeature` in `src/game/features.rs`. Every stratum's opening section uses it, and shows off that stratum's signature pieces.
- **Generated pieces:** `src/game/pieces.rs`, 18 kinds. 35 to 38% of each stratum's route is now reactive architecture; a test keeps it above 30%.
- **Reactive props:** `src/game/props.rs`. They live in the `Course`, so the bot sees them too.
- **Tower variety (section 1):** `src/game/architecture.rs` and `wall_skin` in `world.wgsl`.
- **Horizon (section 2):** `src/game/horizon.rs`.

### Where it differs from the spec

- `r_offset` moves the masonry, not the collision. Play still happens on one curved surface.
- Distant towers stand at real positions instead of using a damped camera angle. Damping the angle would make the view jump after a full lap. Only their height is damped.
- `Slope`, `Prop` and `PivotBeam` gained a `side` flag, and `GearWheel`, `BucketChain` and `Crane` were added.

### Not built

- The short trap hallway inside a crypt: doors lead straight through to the far face.
- Climbing along the inside of a breached shell. Breaches are visual: you see through the tower, but climb outside it.
- Buttresses radiating outward from the widest drums.
- From the original design document: Warden bosses, wind gusts and portcullis gates.

## Good next steps

1. Watch the user play. Ask about the dark faces, the pace of the sliding bricks, and whether the bell and the glass explain themselves.
2. Find out whether their Nintendo-layout controller works; it has never been tested here.
3. Use `cargo test forgiveness` (see `README.md`) before and after changing any piece.

## Working on this machine

- **Toolchain:** Rust GNU plus WinLibs, both from winget. If `cargo` is not found, add `~/.cargo/bin` and the WinLibs `mingw64/bin` folder to `PATH`.
- **Screenshots:** `target/debug/revolve.exe --headless --autoplay --seed 0 --stage 2 --at 13 --smoke-frames 60 --size 1600x900 --screenshot out.png`. Other screens use `--scene`; see `--help`.
- **The real save:** set `REVOLVE_DATA_DIR` to a scratch folder for windowed runs. `--headless`, `--stage` and `--scene` never write to it.
- **If the game is running,** the release build cannot replace the exe. It also reads `assets/stages/*.ron` live.
- **Blocked commands:** `rm -rf` and `wget`, among others, are denied by the user's settings.
- **Git:** the first commit is the game as it stood on 23 December; the second is everything above. `wip/` is ignored: it holds an old exe and a copy of the user's save, and `wip/solid-platforms/` is already merged.
