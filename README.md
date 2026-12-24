# REVOLVE

A dark 2.5D action-platformer that wraps around the outside of a colossal tower.
Climb six strata, outrun what is rising beneath you, and fight clockwork guards
with a gothic hunter drawn in pixel art and lit by the 3D world around him.

![The hunter swings a burning mace as lightning leaps between two guards](docs/screenshots/cover.jpg)

Written in Rust on a purpose-built engine (`winit` + `wgpu` + `glam`). The game
has no model files, and its only image file is the icon: stonework and characters
are all generated in code, and so was that. The effects are made from
public-domain recordings, and the score is played live by recorded strings,
organ, harpsichord, bells and drums as you climb.

## The six strata

| | |
| :-: | :-: |
| ![Running to a shrine on a stone ledge](docs/screenshots/1-ash-crypts.jpg)<br>I. The Ash Crypts | ![Leaping between furnace-lit gratings](docs/screenshots/2-ironworks.jpg)<br>II. The Ironworks |
| ![Facing the Bell Warden at its gate](docs/screenshots/3-belfry.jpg)<br>III. The Belfry | ![Jumping across turning rings under a gun turret](docs/screenshots/4-engine-nave.jpg)<br>IV. The Engine Nave |
| ![A Votary calls down light among stained glass](docs/screenshots/5-reliquary.jpg)<br>V. The Reliquary | ![Gargoyles circling the spire above red slag](docs/screenshots/6-apex-spire.jpg)<br>VI. The Apex Spire |

## Play

Download the latest Windows build from
[Releases](https://github.com/tjeffree/Revolve-Game/releases/latest), unzip it
and run `revolve.exe`. It is not signed, so Windows may ask before it starts it
the first time: choose *More info*, then *Run anyway*.

## Build

```
cargo run --release
```

The first build compiles the dependencies and takes several minutes. On Windows
with the GNU toolchain, a full MinGW (for example WinLibs) must be on `PATH`.

## Controls

| Action | Keyboard | Xbox | Nintendo | PlayStation |
| :-- | :-- | :-- | :-- | :-- |
| Move / aim | WASD or arrows | Stick or D-pad | Stick or D-pad | Stick or D-pad |
| Jump | Space | A | B | Cross |
| Strike | J or left mouse | X | Y | Square |
| Fire relic | K or right mouse | RB | R | R1 |
| Dash | Left Shift | RT or B | ZR or A | R2 or Circle |
| Grapple (hold) | L | LT or LB | ZL or L | L2 or L1 |
| Interact | E | Y | X | Triangle |
| Turn the tower | Q / R | Right stick | Right stick | Right stick |
| Pause | Esc | Menu | + | Options |
| Menu confirm / back | Enter / Esc | A / B | A / B | Cross / Circle |

Play buttons go by **position**, so jump is always the lowest face button. Menus
go by **label**, so confirm is the button marked A on Nintendo pads.

The layout is detected automatically. If a pad presents itself to Windows as a
generic Xbox controller, choose *Settings > Controls > Controller Layout*. Any
key or button can be rebound there by selecting it and pressing the new one.


Moves worth knowing: down in the air slams once you have learned it, and a dash
breaks out of the slam; before that, down + strike bounces off enemies. Up +
strike hits overhead, down + jump drops through a grate, and striking an enemy
bolt sends it back. The pause screen
lists every move you own with the buttons for the device in your hands.

## Turning the tower

Stand still and push the right stick left or right (or hold Q or R). You and the ledge you
are on stay put while the whole tower turns behind you, so distant ledges,
doors, steam and guards come round to you. It runs on a wind, shown as a gear
under your hull, that comes back when you let go. Guards lose their footing as
it moves. A ledge left out of place drifts home a few seconds after you leave
it. A great brass key in the wall marks a gap that is meant to be crossed this
way; push the way its golden arrows run.

## Shots go all the way round

Bolts and rails fly right round the tower. That is how to hit a shielded guard
in the back. It also means they come home: past the far side they turn amber,
you hear them, and they will hurt you. Jump, dash through, or strike them to
send them round again, harder.

## Wardens

Each stratum ends with a Warden barring the gate. It always turns to face you,
and its heart is always on the opposite side of the tower. Get round while it
is committed to a blow, turn the tower, or shoot the long way. The strip under
its health bar is the whole ring unrolled, with you in the middle. Everything it
sends round the ring can be jumped. If you fall, you can face it again without
repeating the climb.

Hurt it enough in one go and it shuts its heart, swings round fast and blasts
steam where you stood, so get clear. Once it is wounded it follows some blows
with a second.

## Who is standing on it

From the second stratum up, halberdiers and Votaries turn aside most of a strike
that meets their guard. Shoot them (the gun hits harder than the blade, and a
kill gives back a cell), get behind them, or slam nearby to daze them.

Besides halberdiers, gargoyles and turrets:

- **Sootcloak** (II up): throws down a cloud of soot and strikes out of it once.
  Watch for its eyes. Slam to blow the smoke away, or turn the tower and slide
  its ledge out from under the cloud. Other guards can stand in the smoke too;
  ledges, arrows, hazards and shots always show through.
- **Votary** (IV up): a mace up close and a falling light from afar. Badly hurt,
  it kneels to heal itself or a worse-off guard, twice at most. Two points of
  damage, a hard turn or a bell breaks the prayer, and the first break drops a
  hull repair.
- **Binder** (III up): calls up two imps, or from stratum V a Hollow Walker, on
  chains of light. Kill it and they go too. Any hit stops it calling. Imps throw
  cinders and steal hull repairs. A Walker comes through the stone by the
  shorter way round, swallows shots from the front, and is open after it grabs.
- **Meridian Archer**: posted a quarter of the way round. Its arrow goes the long
  way and arrives behind you with a whine. Jump it, or bat it back.
- **Carillonneur** (III to V): makes every guard nearby strike together, on the
  last of four beats shown over their heads. A real bell stuns the lot.
- **False Ember** (III up): not every hull repair is one. Look at which way its
  sparks go, whether it lights the wall, and whether it just blinked.

## Other ways to climb

- **Second Ascent** (title screen, once you have reached the top): the same
  tower with more guards, tougher ones, stronger Wardens and faster slag. There
  is a third after it, and so on. Best times are kept for the first ascent only.
- **Daily Tower** (title screen): one layout, two twists and one set of gear,
  the same for everyone on a given day (UTC).
- **Race your ghost** (Strata Select, Interact on a stratum marked GHOST KEPT):
  the layout of your best time, against yourself. The clock stops at the
  Warden, so old times still compare.
- **Sister towers:** on the first floor of each stratum a chain is moored to a
  tower on the horizon. Ride it to a short climb where some law of nature does
  not hold, with a shrine at the top. Fail, and the chain drags you home with
  one plate of hull. One trip per climb.

## Reading the tower

- **Stone is solid. Green arrows mean you can jump up through it.**
- Bricks slide out of the wall in a rising ripple, and shudder before they go
  back. A slam nearby drives them out early.
- Running down a buttress builds speed; jump at the very end to use it.
- Land hard on a lit end of a counterweighted beam, or stand on a boiler hatch,
  to be thrown upward.
- Strike a bell and its golden ring stops gears, lifts and drums for a few
  seconds, and holds flickering wards solid.
- Dash into glowing glass to come out of its twin with your speed kept. Dash
  through (or strike) a pylon to get your air moves back.
- Jump off hanging chains in mid-air. Hold grapple as a crane or astrolabe arm
  goes by.
- Cracked facades shatter into a falling staircase, and glowing pins hold up
  drawbridges. Blades, slams and shots all work on both, enemy shots included.
- Grey gargoyles may be statues, may be cracked, and may be asleep.
- Floating embers mend one plate of hull. They are never on the main route.

## Command line

`revolve --help` lists everything. The useful ones:

| Option | Effect |
| :-- | :-- |
| `--stage 3 --at 40` | Practise stratum III from 40 m up; your save is untouched |
| `--stage 3 --at 103.9` | Go straight to its Warden (use the height of its top floor) |
| `--stage 3 --scene tower` | Visit its sister tower |
| `--stage 3 --scene ride` | Watch the ride there |
| `--scene daily --day 20811` | The daily tower of a given day, counted from 1970 |
| `--stage 4 --foe Votary` | Practise on one enemy; repeat `--foe` for several |
| `--autoplay` | Watch the built-in climber |
| `--dev` | F1-F7 toggle movement tech, F8 repairs, F9 clears |
| `--headless --scene title --screenshot out.png` | Render any screen offscreen |
| `--smoke-frames 60` | Exit after 60 frames |
| `--playtest DIR` | Play as usual, keeping a log and a picture every few seconds in `DIR` |

`WGPU_BACKEND=dx12` or `vulkan` picks the graphics API.

## Releases

Every push to `main` is tested and, if it passes, published as a new release by
`.github/workflows/release.yml`. Changes to Markdown files alone are skipped.
Raise `version` in `Cargo.toml` to change the first part of the name.

## Where things are

```
src/main.rs            window, event loop, frame pacing, command line
src/app.rs             state machine wiring, loading thread, menus, saves
src/state.rs           the seven game states and their legal transitions
src/config.rs          settings and progress, saved as .ron
src/math/cylindrical.rs  theta/y/r maths, seam wrapping, tower radius spline
src/engine/            renderer, camera, input, controllers, pixel canvas, UI
src/engine/audio.rs    mixer; `audio/score.rs` is the music, `audio/hall.rs` the echo
src/game/              physics, player, platforms, stages, enemies, combat, relics
src/game/hero.rs       paints the hunter; `hero/clips.rs` holds the poses,
                       `hero/motion.rs` how they run into each other
src/game/features.rs   what a stage file can ask for, and how it is built
src/game/pieces.rs     generated set-pieces made from those features
src/game/props.rs      bells, windows, doors, chains, steam, pylons, facades
src/game/architecture.rs  shape and skin of the wall, breaches, wreckage
src/game/horizon.rs    sister towers, traffic, weather, moonlight
src/game/warden.rs     how the Wardens fight; `warden_view.rs` draws them
src/game/enemies.rs    how guards think; `enemies/classes.rs` has the classes
src/game/foes.rs       how they are painted; `foes/classes.rs` has the classes
src/game/troupe.rs     smoke, judgement, summoning, song; `troupe_view.rs` draws it
src/game/cast.rs       which guards become which class
src/game/ghost.rs      ghosts, the daily tower and its twists
src/game/ferry.rs      the chain ride to and from a sister tower
src/game/autopilot.rs  the climbing bot that proves stages can be finished
src/ui/                menus, HUD, loading, settings and shrine screens
assets/shaders/        WGSL
assets/stages/         one .ron file per stratum
assets/towers/         one .ron file per sister tower
assets/icon.ico        the icon, drawn by `src/game/hero/icon.rs`
assets/sound/          effects and instrument notes, as small Ogg files
tools/sounds/          the script that makes them from the original recordings
```

Settings and progress live in `%APPDATA%\Revolve` on Windows and
`~/.config/revolve` on Linux. Set `REVOLVE_DATA_DIR` to use another folder.

## Editing stages

Each file in `assets/stages/` is a stack of sections, either placed feature by
feature or generated from a seeded recipe. Run from the project folder and edits
are picked up without rebuilding. While loading, the bot climbs every generated
layout with the real player controller; if any jump is impossible, the layout is
rolled again.

**Authored sections** list `features` in climbing order: `Ledge` (with an
optional `piston_curve`), `Slope`, `PivotBeam`, `DrumRing`, `GearWheel`,
`BucketChain`, `Crane` and `Prop`. A `Prop` is a `Bell`, `StainedGlassPortal`,
`CryptDoorway`, `Gargoyle`, `HingeBridge`, `BoilerHatch`, `ParryPylon`,
`ChainCurtain`, `SteamPlume`, `CrackedFacade`, `CrackedSlab` or `Ember`. Add
`side: true` to anything that is not on the way up. Portals find each other by
`linked_id` and `exit_id`.

**Generated sections** draw from weighted `styles` (single ledges) and `pieces`
(set-pieces), and hang `extras` around ordinary ledges at the chance given.

**Around the climb**, `masonry` sets the wall's skins, cross-sections and
breaches; `sky` sets the moon, cloud decks, weather and traffic; and `horizon`
places the sister towers. `warden` sets who bars the gate and how it fights,
`cast` says which classes take over which share of the generated guards,
`mooring` says which tower the first floor's chain runs to, and `quirk` (for
sister towers) changes gravity, makes the air slide, or calls down lightning.

## Changing sounds

Run from the project folder and any file in `assets/sound/` is used in place of
the built-in one the next time the game starts, so a sound can be tried by saving
an Ogg Vorbis file over it. `slash_0` to `slash_3` are takes of one sound: the
game picks between them. To rebuild them all from the original recordings:

```
python tools/sounds/build.py CACHE_FOLDER
```

It needs `curl`, `ffmpeg`, `numpy` and `scipy`.

## Tests

`cargo test` covers the maths, physics, combat, menus, saves, controllers and
shaders. It also climbs 24 generated versions of every stratum, climbs every
set-piece on its own with only the moves owned when it first appears, and plays
each stratum from start to finish with live enemies.

Five diagnostics help when changing layouts, Wardens, enemies or sound:

```
REVOLVE_STAGE=3   cargo test forgiveness -- --ignored --nocapture
REVOLVE_HOP=1,17,10 cargo test look_at_hop -- --ignored --nocapture
cargo test duels -- --ignored --nocapture
cargo test what_the_classes_cost -- --ignored --nocapture
REVOLVE_LISTEN=folder cargo test listen -- --ignored
```

The first shows how often careless attempts at each kind of hop succeed on
stratum IV (stages count from 0). The second prints what stands around one hop:
stage, seed, step. The third times the bot against every Warden. The fourth
counts the hits it takes without the enemy classes, with them, and on later
ascents. The last writes every effect and mood of the music as raw 48 kHz stereo
floats.

Preview sheets of the pixel art:

```
REVOLVE_SHEET=hero.png cargo test sprite_sheet -- --ignored
REVOLVE_FOES=foes.png  cargo test foe_sheet    -- --ignored
REVOLVE_HERO=folder    cargo test hero_strips  -- --ignored
```

The last draws every one of the hunter's moves frame by frame at 60 a second.
`REVOLVE_TAKE=run,combo` picks moves, and `REVOLVE_BLADE=HalberdSaw` a blade.

The icon is drawn by the same code. After changing it, or the hunter, redraw it
with this and build again:

```
REVOLVE_ICON=assets/icon.ico cargo test draw_the_icon -- --ignored
```

## Credits

**Fonts:** Cinzel and Rajdhani, both under the SIL Open Font License; the licence
texts are in `assets/fonts/`.

**Sound:** public-domain (CC0) recordings by Versilian Studios, Ivy Audio,
Karoryfer Samples and Kenney. `assets/sound/CREDITS.md` has the details.
