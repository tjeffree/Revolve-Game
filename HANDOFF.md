# REVOLVE: handoff, 23 December 2026

## Where things stand

- All five milestones in `claude_code_handoff_prompt.md` are built. `README.md` covers controls, command line, code layout and stage editing.
- `src/` and `target/release/revolve.exe` are the last good version: 175 tests pass, clippy was clean when last run on it, and a windowed smoke run is fine.
- Work on the user's latest feedback has started but is **not** in `src/`. It is in `wip/solid-platforms/` and does not pass its tests yet.
- The user is mid-climb (just reached stratum III). Their save is `%APPDATA%\Revolve\progress.ron`.

## What the user asked for

From their first play session:

1. "I reached the second stage and can't jump to the first platform, it's too high up." They later found the double jump themselves.
2. "I'd also like something to make it clear that you can jump through a platform."
3. "It's also not wonderful that the players head just goes through solid platforms."

Earlier, and already done: a Castlevania-style pixel-art player instead of a mech, and controller support including Nintendo layout. The user has not said whether their own controller works, and it has not been tested here.

### What was found

The double jump works. A test cleared stratum I, entered stratum II and jumped using Nintendo-layout input: the ledge is 3.80 m up, a single jump peaks at 3.26 m, a double jump at 5.90 m. The fault was teaching: the only hint was a banner after the stratum title, and it named no button. Dash, grapple and the other unlocks are taught the same way.

## The design being built

These were my decisions, described to the user, who has not commented on them:

- **If it looks solid, it is solid.** Plain stone ledges and floors block from below. A ledge is only stone if there is at least 1 m of clear air beside it to jump up through.
- **Everything else is an open grate** you can jump up through: all moving, crumbling, gear, belt and phase ledges, plus static ones that must be entered from below. Each floor gets a grated hatch where the route comes up.
- **One sign for "jump through":** glowing upward arrows under the front edge, brighter when the player is underneath.
- **The player passes in front of a grate**, never cut in half by it.
- **Prompts that teach by doing**, with the real button for the device in use, shown until the move has been performed.

## What is in `wip/solid-platforms/`

`solid-platforms.patch` applies to the current `src/` (checked: it recreates the unfinished code exactly). From the project folder, in Git Bash:

```
patch -p1 < wip/solid-platforms/solid-platforms.patch
```

It changes `physics.rs`, `platforms.rs`, `player.rs`, `enemies.rs`, `world.rs`, `stage.rs` and `autopilot.rs` in `src/game/`:

- `Platform` gains `solid` and `terrace`; `Solid` gains `climbable`, so ledge sides are not wall-jump walls.
- Physics gains ceilings with 0.30 m of headroom, corner forgiveness, and stepping up onto a stone lip.
- `stage.rs` gains hatches (`Hatch`), the stone rule (`lay_stone`), and `Stage::prove`, which turns stone into grates where the bot cannot get past.

`lessons.rs` belongs at `src/ui/lessons.rs`. It holds the prompts (`Tutor`) and a move list for the pause screen (`moves`). It has **never been compiled**.

## Test results with the patch applied

174 pass, 5 fail. Strata II to VI pass; stratum I is the problem.

| Failing test | Cause |
| :-- | :-- |
| `stratum_1_is_climbable`, `soak_stratum_1`, `autopilot_clears_the_first_stratum`, `autoplay_climbs_through_the_app` | Most likely the hatch is too narrow (below) |
| `a_lift_cannot_push_a_rider_through_stone` | Head goes slightly further than the test's 0.05 m allowance. Probably the `y_overlap < 0.05` skip in `move_body` plus one step of lift travel. Not confirmed |

**Why the hatch looks wrong.** The failing hops I looked at are nearly all the last step or two below a floor. In stratum I the ledges at 32.2 m and 34.2 m sit under the floor at 36.0 m. Its stone underside is at 35.4 m, or 35.1 m after headroom. A player standing at 32.2 m can rise only about 1.15 m before hitting it, and needs 2.0 m. The hatch opens above the last ledge but not above the jump *towards* it. This is worked out from the numbers, not yet proven by a fix.

## Next steps

1. Apply the patch. In `expand()` in `stage.rs`, widen the hatch to run from the last ledge across to the near edge of the one before it, plus about 1.5 m. Rerun the tests. Seeds 16 and 17 fail somewhere else, so check them separately: step 10, the hop from the 19.2 m ledge (which has spikes) to the 21.4 m ledge below the wall-jump shaft.
2. Settle the lift test: fix the threshold or, if the overshoot is harmless, the allowance.
3. Draw it (nothing here is started):
   - Two new materials in `world.wgsl`, using `discard` for holes: an open grating and the scrolling arrows. Do the same cut-out in the shadow pass so grates cast slatted shadows.
   - Rebuild the one-way ledges in `stage_view.rs::ledge()` as a thin deck with an open lattice front. The front matters most, because the camera sees tops at a shallow angle.
   - Draw the player in front while passing through: `ActorInst.origin.w` in `actor.wgsl` is unused and can carry a depth offset of about 1.4 m towards the camera.
4. Wire in `lessons.rs`:
   - add it to `ui/mod.rs`, and update the tutor from `App::play`;
   - save learned lessons in `Progress`, with `#[serde(default)]` so existing saves load;
   - on a controller, label the directions "Up" and "Down", because `PadSettings::label` returns "Stick / D-Pad" for them;
   - let the shrine prompt win when both want the same spot.
5. Show the move list on the pause screen.
6. Check stratum II's opening and each hatch in screenshots, run everything, then rebuild the release.

## Working on this machine

- **Toolchain:** Rust GNU plus WinLibs, both from winget. Terminals opened before the install lack them; if `cargo` or `dlltool` is missing, open a new one.
- **Checks:** `cargo test` (a few seconds once built), `cargo clippy --all-targets`, `cargo fmt`.
- **Screenshots:** `target/debug/revolve.exe --headless --autoplay --seed 0 --stage 2 --at 13 --smoke-frames 60 --size 1600x900 --screenshot out.png`. Other screens use `--scene`; see `--help`.
- **The real save:** set `REVOLVE_DATA_DIR` to a scratch folder for windowed runs. `--headless`, `--stage` and `--scene` never write to it.
- **If the game is running,** the release build cannot replace the exe. It also reads `assets/stages/*.ron` live, so avoid changing those mid-session.
- **Blocked commands:** `rm -rf` and `wget`, among others, are denied by the user's settings.
- The project is not a git repository, so there is no history to fall back on.

## Known gaps

- Warden bosses, wind gusts, pendulums and portcullis gates from the design document are not built. They were not in the milestones.
- Difficulty has been tuned only against the bot.
- Never run on Linux.
