# REVOLVE: handoff, 24 December 2026

## Where things stand

- Everything in the 23 December handoff is finished and in `src/`.
- `revolve_architectural_dynamic_level_design_spec.md` has been built. What differs from it, or is missing, is listed below.
- Six more features were then added at the user's request (see "Making it its own game").
- 288 tests: 283 pass, 5 are optional diagnostics that only run on request. Clippy is clean. `target/release/revolve.exe` is current.
- The user's save (`%APPDATA%\Revolve`) loads, and holds their climb at the foot of stratum III. It gained `learned: [Dash]` at 08:57 on 24 December. Only hand play on a real save writes that, so the user probably tried that morning's first build, which had the platform work but not the level spec.
- **Neither the level spec nor the six features have been played by hand, as far as is known.** Their difficulty has only been judged by the bot.

## What the user asked for, and what was done

From their first play session:

| Feedback | Answer |
| :-- | :-- |
| "I can't jump to the first platform" (stratum II) | Prompts name the real button and stay until the move has been done. The pause screen lists every move owned |
| "Make it clear that you can jump through a platform" | Anything you can jump up through is an open grate with climbing green arrows, brighter when you are underneath |
| "The player's head goes through solid platforms" | Stone blocks from below. Characters are drawn in front of grates, never cut in half |

## Making it its own game

The user chose these from a list of ideas, and suggested the D-pad for turning. Everything is described for players in `README.md`; this is what matters for working on it.

- **Turning the tower:** the simulation stays in the tower's own frame. The player's foothold (`Platform::turned`), the camera, the sky, drones and shots move the other way; `Course::turn` is the total. Every ledge is now a dynamic mesh so that it can be held. The bot can turn too, but only does so where a `Keyway` marks a gap.
- **Orbiting shots:** `Shot::swept`. Past 80% of a lap a shot of the player's can hurt them.
- **Wardens:** `warden.rs` holds the fight, `warden:` in each stage file the tuning. The bot wins in 16 to 26 seconds with perfect reactions, so expect two or three times that by hand. Reaching one saves a checkpoint, and the climb clock stops there.
- **Relics:** seven new ones, each offered only once its architecture has appeared.
- **Ghosts and the daily:** `ghost.rs`. A best time keeps its seed and a ghost file beside the save. Times set before 24 December have no ghost until they are beaten. The daily depends only on the date and the game version; there is no online leaderboard.
- **Sister towers:** `assets/towers/`. The climb is parked in memory during a visit, so quitting mid-visit loses the visit and anything since the last save.

Two old bugs came to light on the way and are fixed: respawning on the very lip of a ledge, and a buffered jump firing in mid-air after a respawn. Together they could throw a player off the same ledge again and again.

### Asked for after the first play

- **Shrines never offer what is already carried.** Each shrine holds its whole pool in a fixed order (`Offer::deal`) and shows the first three the player lacks at that moment (`World::offers`).
- **Down alone slams in mid-air.** `Player::pull_down` wants a fresh, mostly downward press, so holding down through a grate does not count. A dash breaks out of a slam, because down also aims the eight-way dash.
- **Flickering ledge ends are fixed.** Parts that shared a plane fought over which was in front: 4,229 pairs of faces across the twelve towers. `MeshBuilder::settle` now grows a new part by 6 to 13 mm wherever it would share a plane with one already placed, and `StageGeometry::start`/`add` pass that knowledge between chunks. The test `no_two_surfaces_share_a_plane` checks every tower. It cannot see props made of separate boxes (`geo.props`, `FrameData::parts`), so keep those from being flush by hand.
- **The chain ride is animated.** `ferry.rs` is the whole performance as a pure function of time: crouch, leap, grab, haul, and the arrival in reverse at the far end and again back home. `Scene::travel` plays it and `HeroPose::trail` is the pose. The climb is frozen meanwhile, so moving platforms and guards stand still. `--scene ride` and `--scene arrive` show it.
- A Seized Tower no longer deals the Millstone Key, at its shrines or in the day's gear (`Offer::needs_turning`).
- Found on the way: any shrine gift used to cancel the daily's Brittle Hull, Seized and Overwound twists. `World::refit` now respects them.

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
- From the original design document: wind gusts and portcullis gates.
- From the list of ideas: scars that last between climbs. The user left that one out.

## Good next steps

1. Watch the user play. Ask about the dark faces, the pace of the sliding bricks, whether the bell and the glass explain themselves, how turning feels on the D-pad, whether their own returning shots are fun or a nuisance, and how long a Warden takes.
2. Find out whether their Nintendo-layout controller works; it has never been tested here.
3. Use `cargo test forgiveness` (see `README.md`) before and after changing any piece.

## Working on this machine

- **Toolchain:** Rust GNU plus WinLibs, both from winget. If `cargo` is not found, add `~/.cargo/bin` and the WinLibs `mingw64/bin` folder to `PATH`.
- **Screenshots:** `target/debug/revolve.exe --headless --autoplay --seed 0 --stage 2 --at 13 --smoke-frames 60 --size 1600x900 --screenshot out.png`. Other screens use `--scene`; see `--help`.
- **The real save:** set `REVOLVE_DATA_DIR` to a scratch folder for windowed runs. `--headless`, `--stage` and `--scene` never write to it.
- **If the game is running,** the release build cannot replace the exe. It also reads `assets/stages/*.ron` live.
- **Blocked commands:** `rm -rf` and `wget`, among others, are denied by the user's settings.
- **Git:** `main`, local only. The first commit is the game as it stood on 23 December, the second is the level spec, and the third is the six features and the first round of fixes. `wip/` is ignored: it holds an old exe and a copy of the user's save, and `wip/solid-platforms/` is already merged.
