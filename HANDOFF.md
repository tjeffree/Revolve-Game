# REVOLVE: handoff, 24 December 2026

## Where things stand

- Everything in the 23 December handoff is finished and in `src/`.
- `revolve_architectural_dynamic_level_design_spec.md` has been built. What differs from it, or is missing, is listed below.
- Six more features were then added at the user's request (see "Making it its own game").
- The user then played all six strata in 21 minutes without dying, was watched through `--playtest`, and asked for everything that came out of it (see "After the first watched playtest").
- 333 tests: 324 pass, 9 are optional diagnostics that only run on request. Clippy is clean. `target/release/revolve.exe` is current.
- The user's save (`%APPDATA%\Revolve`) loads. They have climbed the tower once, so the Second Ascent is open to them.
- **Difficulty has been retuned since that playtest, and nobody has played the new version by hand.** Ask how the Wardens and the last two strata feel.

## What the user asked for, and what was done

From their first play session:

| Feedback | Answer |
| :-- | :-- |
| "I can't jump to the first platform" (stratum II) | Prompts name the real button and stay until the move has been done. The pause screen lists every move owned |
| "Make it clear that you can jump through a platform" | Anything you can jump up through is an open grate with climbing green arrows, brighter when you are underneath |
| "The player's head goes through solid platforms" | Stone blocks from below. Characters are drawn in front of grates, never cut in half |

## Making it its own game

The user chose these from a list of ideas, and suggested the D-pad for turning. Everything is described for players in `README.md`; this is what matters for working on it.

- **Turning controls:** the right stick on a controller, Q and R on a keyboard. The D-pad turned the tower at first; on 24 December the user asked for it to be movement only.
- **Turning the tower:** the simulation stays in the tower's own frame. The player's foothold (`Platform::turned`), the camera, the sky, drones and shots move the other way; `Course::turn` is the total. Every ledge is now a dynamic mesh so that it can be held. The bot can turn too, but only does so where a `Keyway` marks a gap.
- **Orbiting shots:** `Shot::swept`. Past 80% of a lap a shot of the player's can hurt them.
- **Wardens:** `warden.rs` holds the fight, `warden:` in each stage file the tuning. Reaching one saves a checkpoint, and the climb clock stops there.
- **Relics:** seven new ones, each offered only once its architecture has appeared.
- **Ghosts and the daily:** `ghost.rs`. A best time keeps its seed and a ghost file beside the save. Times set before 24 December have no ghost until they are beaten. The daily depends only on the date and the game version; there is no online leaderboard.
- **Sister towers:** `assets/towers/`. The climb is parked in memory during a visit, so quitting mid-visit loses the visit and anything since the last save.

Two old bugs came to light on the way and are fixed: respawning on the very lip of a ledge, and a buffered jump firing in mid-air after a respawn. Together they could throw a player off the same ledge again and again.

### Watching somebody play

The user asked to be watched while playing. `--playtest DIR` (`diary.rs`) logs what hurt them (`World::blame`), falls, deaths, first sightings, long stalls, slow frames and which moves they use, with a small picture at each. It records only the game's own frames. `wip/Playtest.bat` starts it with their real save, into `wip/playtest`, which git ignores.

### After the first watched playtest

The recording is in `wip/playtest/run-01`. The user liked the right stick for turning. What it showed, and what was done:

- **Wardens fell in 12 to 29 seconds.** More health, and losing 15% of it in one opening now shuts the heart: `Mood::Recoil`, a fast turn and a local steam `vent`. Blows chain once it is hurt. The bot now takes 34 to 75 seconds; the user is about 0.7 times the bot.
- **Guards died before doing anything.** More health by stratum, classes start with their trick ready, shields soften frontal blade blows (`past_guard`), and `guards:` in a stage file posts extra ones (`cast::reinforce`).
- **54 shots against 419 strikes.** The gun hits harder and earns cells back from kills. A slam dazes what it does not kill.
- **The first turning puzzle held them for 25 seconds.** `Keyway` knows which way to push and shows it, and wind returns twice as fast.
- **Things cut through each other.** Gates, shrines and moorings are placed last, clear of each other and of grates (`Plan` in `stage.rs`). Cornices stop at fixtures (`Site::fixtures`) and windows find a clear spot. `nothing_cuts_across_a_window_or_stands_half_over_a_grate` checks 120 towers.
- **Being hit hid the hitter.** The attacker is ringed and named, and the red stays at the edge of the screen.
- **The end was a menu.** `Scene::epilogue` and `screens::ending` replace it, with totals for the whole climb (`Tally`).
- **Second Ascent:** `StageDef::ascend`. `Stage::tier` decides how tough guards are. The slag stops getting faster after the third ascent, because the bot could not outrun it on stratum VI beyond that.

### The hunter's animation

The user asked for more frames, "sort of like Prince of Persia", as if rotoscoped, "especially the sword actions". A sub-agent built it.

- **`hero/body.rs`** is a skeleton with fixed bone lengths, **`hero/clips.rs`** the hand-keyed poses, **`hero/motion.rs`** chooses between them and lets the old pose fade limb by limb. `Scene::pose_hero` fills in a `HeroPose`; nothing in the simulation knows about any of it.
- **The combo** is a rising cut, a falling cut and an overhead cleave, each starting where the last ended. Damage begins at 10% of a swing, so the wind-up is only about one frame. More would mean changing combat timing.
- **Between cuts the blade stops at the floor** (`hero::sword`), and the cape cannot overtake the hunter faster than cloth would (`Cape::update`).
- **Known and left alone:** the cleave carries the drawn body about half a metre ahead of the real one, so a foot can hang over an edge for a moment, and the rapier makes the same wide cuts as the other blades.
- It was judged from strips of frames, not in motion. Ask how it feels.

### Sound

The user found the synthesised sound "a bit metallic and AI-ish". It is all gone.

- **Effects** are layered from CC0 recordings by `tools/sounds/build.py`, which pins every source by commit and checksum. No file in the repository may come from a source that forbids redistribution: Sonniss, Freesound and OpenGameArt were all ruled out.
- **The score** (`audio/score.rs`) is written as chords and a tune and played by sampled instruments. Tension brings instruments in, a Warden doubles the pace, and the ending is in the major.
- **The echo** (`audio/hall.rs`) has sixteen drifting delays. An eight-delay version rang audibly on measurement, which is the same fault the old sound had.
- **Nobody has listened to any of this while making it.** It was judged by measurement only: loudness, how soon each sound speaks, how much of it is a pure ringing tone, tuning, and octave. Ask the user which sounds they dislike; each is one short function in `build.py`.
- Better steam, whooshes, falling stone and grinding exist on bigsoundbank.com (CC0), but the site bars automated downloads. The user could fetch them in a browser.

### The enemy classes

The user asked for RPG-style enemies: a rogue with smoke, a paladin who heals, a warlock with an imp or void walker. A sub-agent designed those and three more, and the user asked for all of them. They said smoke may hide other guards, and that a false ember needs a subtle tell besides turning the tower.

- **Casting** (`cast.rs`) runs after a tower is laid out, with its own random numbers, so a seed still gives the same layout. Ghosts recorded before 24 December met different guards.
- **Ids:** `Enemy::id` is stable; the place in `World::enemies` is not. Shots, summoned creatures and judgements all refer to ids.
- **`Told`** is what the world tells each enemy before it steps (smoke, patients, embers, the beat). Enemies answer with an `Action`, and `troupe.rs` carries it out.
- **Bound creatures** never feed Vampiric Oil, or they could be farmed.
- **A false ember's tells:** sparks sink, no light on the wall, movement in ticks, a blink every 3.7 seconds, a faint click nearby, and it drifts when the tower turns.
- Two bugs went at the same time: Wardens that call gargoyles could stop if two were left awake far below, and a piercing shot could miss the enemy after one it killed.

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

1. Watch the user play again (`wip/Playtest.bat`). Compare Warden times, hits taken and shots fired with run-01, and ask which sounds they dislike.
2. Ask about what has not come up yet: the dark faces, the pace of the sliding bricks, whether the bell and the glass explain themselves, and whether their own returning shots are fun or a nuisance.
3. Use `cargo test forgiveness` (see `README.md`) before and after changing any piece.

## Working on this machine

- **Toolchain:** Rust GNU plus WinLibs, both from winget. If `cargo` is not found, add `~/.cargo/bin` and the WinLibs `mingw64/bin` folder to `PATH`.
- **Screenshots:** `target/debug/revolve.exe --headless --autoplay --seed 0 --stage 2 --at 13 --smoke-frames 60 --size 1600x900 --screenshot out.png`. Other screens use `--scene`; see `--help`.
- **The real save:** set `REVOLVE_DATA_DIR` to a scratch folder for windowed runs. `--headless`, `--stage` and `--scene` never write to it.
- **If the game is running,** the release build cannot replace the exe. It also reads `assets/stages/*.ron` live.
- **Blocked commands:** `rm -rf` and `wget`, among others, are denied by the user's settings.
- **Git:** `main`, on the user's public GitHub repository. `.github/workflows/release.yml` tests each push and publishes a Windows release from it. Commits use GitHub's no-reply address at the user's request; `wip/before-email-change.bundle` holds the originals.
- **Git history:** The first commit is the game as it stood on 23 December, the second is the level spec, and the third is the six features and the first round of fixes. `wip/` is ignored: it holds an old exe and a copy of the user's save, and `wip/solid-platforms/` is already merged.
