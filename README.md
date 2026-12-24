# REVOLVE

A dark 2.5D action-platformer that wraps around the outside of a colossal tower.
Climb six strata, outrun what is rising beneath you, and fight clockwork guards
with a gothic hunter drawn in pixel art and lit by the 3D world around him.

Written in Rust on a purpose-built engine (`winit` + `wgpu` + `glam`). There are
no image, model or sound files: stonework, characters, music and effects are all
generated in code. Only the two fonts are third-party.

## Run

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
| Pause | Esc | Menu | + | Options |
| Menu confirm / back | Enter / Esc | A / B | A / B | Cross / Circle |

Play buttons go by **position**, so jump is always the lowest face button. Menus
go by **label**, so confirm is the button marked A on Nintendo pads.

The layout is detected automatically. If a pad presents itself to Windows as a
generic Xbox controller, choose *Settings > Controls > Controller Layout*. Any
key or button can be rebound there by selecting it and pressing the new one.

Moves worth knowing: down + strike in the air slams (or bounces off enemies
before the slam is unlocked), up + strike hits overhead, down + jump drops
through a grate, and striking an enemy bolt sends it back. The pause screen
lists every move you own with the buttons for the device in your hands.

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
| `--autoplay` | Watch the built-in climber |
| `--dev` | F1-F7 toggle movement tech, F8 repairs, F9 clears |
| `--headless --scene title --screenshot out.png` | Render any screen offscreen |
| `--smoke-frames 60` | Exit after 60 frames |

`WGPU_BACKEND=dx12` or `vulkan` picks the graphics API.

## Where things are

```
src/main.rs            window, event loop, frame pacing, command line
src/app.rs             state machine wiring, loading thread, menus, saves
src/state.rs           the seven game states and their legal transitions
src/config.rs          settings and progress, saved as .ron
src/math/cylindrical.rs  theta/y/r maths, seam wrapping, tower radius spline
src/engine/            renderer, camera, input, controllers, pixel canvas, audio, UI
src/game/              physics, player, platforms, stages, enemies, combat, relics
src/game/features.rs   what a stage file can ask for, and how it is built
src/game/pieces.rs     generated set-pieces made from those features
src/game/props.rs      bells, windows, doors, chains, steam, pylons, facades
src/game/architecture.rs  shape and skin of the wall, breaches, wreckage
src/game/horizon.rs    sister towers, traffic, weather, moonlight
src/game/autopilot.rs  the climbing bot that proves stages can be finished
src/ui/                menus, HUD, loading, settings and shrine screens
assets/shaders/        WGSL
assets/stages/         one .ron file per stratum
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
places the sister towers.

## Tests

`cargo test` covers the maths, physics, combat, menus, saves, controllers and
shaders. It also climbs 24 generated versions of every stratum, climbs every
set-piece on its own with only the moves owned when it first appears, and plays
each stratum from start to finish with live enemies.

Two diagnostics help when changing layouts:

```
REVOLVE_STAGE=3   cargo test forgiveness -- --ignored --nocapture
REVOLVE_HOP=1,17,10 cargo test look_at_hop -- --ignored --nocapture
```

The first shows how often careless attempts at each kind of hop succeed on
stratum IV (stages count from 0). The second prints what stands around one hop:
stage, seed, step.

Preview sheets of the pixel art:

```
REVOLVE_SHEET=hero.png cargo test sprite_sheet -- --ignored
REVOLVE_FOES=foes.png  cargo test foe_sheet    -- --ignored
```

## Fonts

Cinzel and Rajdhani, both under the SIL Open Font License; the licence texts are
in `assets/fonts/`.
