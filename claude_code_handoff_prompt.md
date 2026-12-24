# Role & Objective
You are a Senior Rust Game Engine Architect and Gameplay Programmer. Your task is to build **REVOLVE**, a native PC 2.5D cylindrical action-platformer with a dark medieval-meets-mecha aesthetic, written entirely in **Rust** with a **custom engine** (no Unity, Unreal, Godot, or Bevy—build a lean, purpose-built engine directly on `winit` + `wgpu` + `glam`).

You must work iteratively, compiling, testing, and visually/mathematically verifying your work at every single milestone before moving forward.

---

# Core Technical Architecture
1. **Workspace Layout:**
   - `Cargo.toml` (dependencies: `winit`, `wgpu`, `pollster`, `bytemuck`, `glam`, `serde`, `ron`, `log`, `env_logger`, and a lightweight UI/text renderer such as `glyphon` or `wgpu_text` / custom SDF quad renderer).
   - `src/main.rs` — Window initialization, event loop, fixed-timestep (`1/120s`) simulation driver with interpolation, and top-level **GameState** machine (`MainMenu`, `Loading`, `Playing`, `Paused`, `Settings`, `Death`, `StratumClear`).
   - `src/engine/` — Custom rendering pipeline (`wgpu`), WGSL shaders, camera, input buffering, particle/debug renderer, and UI/overlay renderer.
   - `src/math/cylindrical.rs` — Core cylindrical coordinate math: `CylPos { theta: f32, y: f32, r_offset: f32 }`, angular wrapping `wrap_theta`, shortest angular delta `delta_theta`, tower radius profile spline `TowerProfile::radius_at(y)`.
   - `src/game/` — Player controller (coyote time, jump buffer, double jump, dash, 8-way dash, grapple), cylindrical AABB physics & collision, moving platforms, enemy AI, combat/weapons, stage loader (`.ron` files).
   - `src/ui/` — Fully functional menu system (Main Menu, Strata Select, Pause Menu, Settings Menu with persisted config, Loading Screen with progress indicator & transition fades, in-game HUD, and Death/Clear overlays).
   - `assets/shaders/` — WGSL shaders implementing cylindrical vertex projection, dynamic point lighting, atmospheric depth fog, and metallic/stone shading.
   - `assets/stages/` — Procedural + authored `.ron` stage definitions across ascending strata.

2. **Visual & Aesthetic Direction:**
   - Dark, moody atmosphere: deep charcoal/indigo sky, warm ember/torch point lights, cold cyan/amber mecha emissives.
   - Tower surface visibly varies in radius $r(y)$ with structural ribs, stone buttresses, glowing furnace grates, and iron rings wrapping the cylinder.
   - Player silhouette reads immediately against the tower (dark iron knight-mech with a glowing visor/cape trail and distinct weapon arc).
   - UI matches the dark medieval-mecha aesthetic (iron-framed panels, muted gold/amber highlights, crisp typography, smooth hover/focus states for both mouse and keyboard/controller navigation).

---

# Self-Verification & Iteration Rules (CRITICAL)
You are strictly required to verify your work at every step:
1. **Compile Check:** Run `cargo check` and `cargo build` after every module edit. Zero errors; keep warnings clean.
2. **Unit Tests:** Write and run `cargo test` for:
   - `wrap_theta` and `delta_theta` across the $0 \leftrightarrow 2\pi$ seam.
   - Cylindrical AABB overlap & separation (including platforms spanning $\theta = 6.1$ to $0.2$).
   - Fixed-timestep accumulator and dash sub-stepping (no tunneling).
   - `.ron` stage deserialization and settings config load/save.
   - GameState transition validity (e.g., `MainMenu` -> `Loading` -> `Playing` -> `Paused` -> `Playing`).
3. **Runtime Smoke Test:** Run the binary in headless or automated test mode (or with a timed exit flag `--smoke-frames 60`) to verify the `wgpu` surface, shaders, UI overlay, and game loop execute without panicking.
4. **Iterative Polish:** After each milestone is green, audit code for game feel (input responsiveness, camera smoothing, visual readability, menu navigation) and apply targeted improvements before starting the next milestone.

---

# Execution Milestones

### Milestone 1: Engine Skeleton & Cylindrical Renderer
- Set up `winit` + `wgpu` window with a clean dark atmospheric clear color.
- Implement `src/math/cylindrical.rs` with full unit tests for seam wrapping and variable radius splines.
- Write WGSL shaders that render a variable-width 3D tower mesh wrapping around the Y axis, with directional + point lighting and depth fog.
- Implement a smooth orbiting cylindrical camera that tracks a target `(theta, y)`.

### Milestone 2: Core Platforming & Feel
- Implement the player entity with cylindrical AABB collision and seam-safe platform resolution.
- Add crisp platformer feel: variable jump height, **120ms coyote time**, **130ms jump buffer**, wall-slide, and wall-jump.
- Render the player silhouette, glowing visor, and a basic motion/cape trail.
- Build **Stratum 1 (The Ash Crypts)** in `.ron` with static ledges, varying tower width, and clear vertical sightlines.

### Milestone 3: Advanced Movement & Moving Geometry
- Add **moving platforms** (oscillating horizontally along $\theta$ and vertically along $y$), crumbling ledges, and rotating gear rings.
- Implement unlockable/toggleable progression tech:
  - Double Jump
  - Horizontal Dash & 8-Way Directional Dash (with brief i-frames + afterimage ghosts)
  - Double Dash
  - Grapple Hook / Swing to pylon anchors
- Ensure dash sub-stepping prevents tunneling through thin ledges.

### Milestone 4: Full Menu System, Loading Screen & HUD
- Implement the `GameState` machine: `MainMenu`, `Loading`, `Playing`, `Paused`, `Settings`, `Death`, `StratumClear`.
- Build the live **Main Menu** over a slowly orbiting background camera of the tower (Continue, New Climb, Strata Select, Settings, Quit).
- Build the **Loading Screen** with fade transitions, animated gear/sigil progress bar, stratum title/altitude, and lore snippet.
- Build the **Pause Menu** (`Esc`) and **Settings Menu** (Display, Audio, Controls) with `.ron` persistence to disk.
- Add the minimal in-game **HUD** (hull integrity, dash/grapple charges, altitude meter, active weapon/relic icons).

### Milestone 5: Combat, Enemies & Roguelite Loop
- Implement melee slash & ranged projectile combat with hitstop (freeze frames), screen shake, and spark particles.
- Add 3 distinct enemy archetypes (Halberdier Automaton, Gargoyle Drone, Cenotaph Turret) with clear telegraph animations.
- Build an Armory/Shrine alcove trigger at stage intervals offering 1 of 3 weapon/relic upgrades via a crisp diegetic UI overlay.
- Chain multiple `.ron` stages together via the Loading Screen so ascending reaches higher, harder, more visually distinct strata.

---

# Start Instructions
Begin with **Milestone 1**. Inspect the directory, initialize the Cargo workspace, implement the cylindrical math library with unit tests, and set up the `winit` + `wgpu` rendering skeleton. Report test results and any design trade-offs clearly after each milestone.