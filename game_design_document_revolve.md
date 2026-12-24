# Game Design Document: **REVOLVE**

## 1. Executive Summary
**REVOLVE** is a dark, atmospheric, 2.5D cylindrical precision platformer and action-roguelite built in a **custom, native Rust engine** for PC. Players ascend a colossal, decaying monolith that fuses Gothic medieval architecture with brutalist high-tech mecha engineering. 

Instead of flat side-scrolling levels, gameplay literally *revolves* around the exterior and interior ribs of a massive tower. As the player climbs higher, the tower's radius shifts dynamically, platforms grow more treacherous, enemies become more lethal, and the player unlocks high-skill movement tech and modular weapon upgrades.

*   **Genre:** 2.5D Cylindrical Action-Platformer / Light Roguelite
*   **Platform:** PC Native (Windows / Linux)
*   **Tech Stack:** Rust + Custom Engine (`wgpu` for rendering, `winit` for windowing, `hecs` or `bevy_ecs` for ECS, `rodio`/`kira` for audio)
*   **Visual Tone:** Dark Gothic-Industrial / Medieval-Mecha (*Blasphemous* meets *Armored Core* and *Nebulus*)
*   **Target Length:** 6–10+ hours per full campaign clear (high replayability via roguelite weapon/relic loadouts and speedrun/mastery paths)

---

## 2. Core Concept & Visual Direction
### 2.1 Aesthetic: "Reliquary & Reactor"
*   **Lower Strata (Foundations & Foundry):** Heavy wrought iron, weeping stonework, boiling slag troughs, giant piston-driven drawbridges, dim ember-lit braziers.
*   **Mid Strata (Clockwork & Nave):** Flying buttresses reinforced with hydraulic struts, massive rotating gear-rings, stained-glass data-wards, suspended chain-lifts, arc-welding pylons.
*   **Upper Strata (Aether & Crown):** Oxidized bronze plating, wind-swept obsidian spires, exposed fusion conduits, orbital antennae, blinding lightning arcs against a pitch-black stratosphere.

### 2.2 The Cylindrical Perspective
The game is played on a continuous 2D manifold wrapped around a 3D central axis.
*   **Coordinate System:** Every entity uses Cylindrical Coordinates: $(\theta, y, r)$, where:
    *   $\theta \in [0, 2\pi)$ is the angular position around the tower.
    *   $y \in [0, H]$ is the altitude (height).
    *   $r(\theta, y)$ is the radial distance from the tower's core, derived from the tower's current **Width Profile** plus an optional layer offset (inner wall, ledge, outer rail).
*   **Variable Width:** The tower is *not* a uniform pipe. As you ascend a stage, the radius $r$ swells and narrows—from tight, claustrophobic chimneys ($r = 8\text{m}$) to sprawling cathedral drums ($r = 28\text{m}$) with recessed alcoves and jutting balconies.
*   **Camera:** Positioned outside the cylinder looking inward toward $(\theta_{\text{cam}}, y_{\text{cam}}, 0)$. The camera smoothly tracks the player's angular velocity and altitude, giving a dramatic parallax view of the curved horizon wrapping away on both sides, while lower/higher strata loom in volumetric fog.

---

## 3. Core Gameplay Loop & Progression
1.  **Stage Entry:** Start at a specific altitude stratum (e.g., Floor 12).
2.  **Ascent & Combat:** Navigate around the tower's circumference, leaping across rotating platforms, grappling anchor points, and fighting mechanical-medieval sentinels.
3.  **Shrine / Armory Alcoves:** Mid-stage and end-of-stage airlocks offer a choice between **1 of 3 Weapon Mods / Relics** (roguelite variance) or restoring hull integrity.
4.  **Strata Gate / Boss:** At the top of each major zone, defeat a multi-phase Warden boss that utilizes the cylindrical arena (e.g., sweeping laser beams around the circumference, collapsing platform rings).
5.  **Persistence vs. Run:** Core movement abilities (Double Jump, Dash, Grapple, etc.) are **permanent unlocks** as you reach higher altitudes/tiers, ensuring every stage can be balanced around tight, high-skill platforming tech. Weapons, passive relics, and scrap currency add roguelite build variety to each climb.

---

## 4. UI, Menus & Loading Flow
**REVOLVE** features a complete, cohesive, diegetic-industrial UI suite designed to feel like an iron-and-brass telemetry interface:
*   **Title / Main Menu:** Rendered live over a slow-orbiting camera view of the tower in atmospheric fog. Options: **Continue**, **New Climb**, **Strata Select** (unlocked altitudes), **Settings**, and **Quit**.
*   **Loading Screen:** Smooth fade-to-obsidian transition between strata/stages featuring a rotating cylindrical gear/sigil progress indicator, stratum name & altitude readout, and brief atmospheric lore fragments.
*   **Pause Menu:** Instant toggle (`Esc` / `Start`) with Resume, Restart Stratum, Settings, Return to Title, and Quit.
*   **Settings Menu:** Functional tabs for **Display** (Resolution, Fullscreen/Windowed, VSync, Frame Cap), **Audio** (Master, SFX, Music volume), and **Controls** (Keyboard/Controller remapping hints).
*   **In-Game HUD:** Minimalist diegetic display—hull integrity pips, dash/grapple charge runes, current altitude meter ($y$), active weapon/relic icons, and a subtle boss health bar when engaged.
*   **Death / Stratum Clear Overlays:** Clean stats summary (climb time, enemies slain, altitude reached, relic loadout) with instant retry or next-stratum progression.

---

## 5. Movement & Tech Progression
Precision platforming feel is paramount. The custom physics engine must implement **coyote time (120ms)**, **jump buffering (130ms)**, **variable jump height**, and **hitstop/freeze-frames** on heavy impacts and dashes.

| Altitude Band | Stratum Name | Unlocked Tech / Ability | Environmental Mechanics |
| :--- | :--- | :--- | :--- |
| **0–500m** | **I. The Ash Crypts** | Run, Jump, Wall Slide & Wall Jump, Basic Slash | Static stone ledges, crumbling grates, rising slag |
| **500–1200m** | **II. The Ironworks** | **Double Jump**, Heavy Slam | Moving piston-platforms, horizontal conveyor rings, steam vents |
| **1200–2000m** | **III. The Belfry** | **Horizontal Dash** (with i-frames) | Swinging censer-pendulums, timed portcullis gates, wind gusts |
| **2000–3000m** | **IV. The Engine Nave** | **Grapple Hook / Swing** (chain-lance) | Grapple pylons, electrified rails, rotating outer armor plates |
| **3000–4200m** | **V. The Reliquary** | **8-Way Directional Dash** + **Double Dash** | Phase-shifting platforms, anti-gravity reactor cores, zero-g rings |
| **4200m+** | **VI. The Apex Spire** | **Full Mastery** (Tech chaining & Dash-resets) | All mechanics combined, collapsing spire geometry, orbital winds |

---

## 6. Combat & Roguelite Arsenal
Enemies scale in density, armor, and aggression with altitude:
*   **Halberdier Automatons:** Shielded clockwork guards that patrol curved ledges and lunge along $\theta$.
*   **Gargoyle Drones:** Hovering brass constructs that track the player in 3D cylindrical space and telegraph plasma bolts.
*   **Cenotaph Turrets:** Wall-mounted siege cannons that sweep arcs across the tower face.
*   **Belfry Wardens (Bosses):** Towering mecha-knights bolted to the tower axis, forcing the player to circle-strafe the cylinder while climbing.

### Weapon Categories (Roguelite Drops)
*   **Kinetic Blades:** *Halberd-Saw*, *Pneumatic Rapier*, *Thermal Greatsword*
*   **Ranged Relics:** *Crossbow Railgun*, *Alchemical Flak Cannon*, *Chain-Lightning Arc-Thrower*
*   **Relic Modifiers:** e.g., *"Vampiric Oil"* (heal on dash-kill), *"Aether Capacitor"* (+1 dash charge after aerial parry), *"Heavy Ballast"* (slam creates a shockwave around $30^\circ$ of the tower).

---

## 7. Custom Rust Engine Architecture
To ensure native PC performance, crisp 144Hz+ frame pacing, and total control over the cylindrical rendering and physics:

*   **Core Loop:** Fixed timestep simulation (`dt = 1.0 / 120.0`) decoupled from variable-rate rendering with state interpolation.
*   **Rendering (`wgpu`):**
    *   Custom WGSL vertex shader that accepts cylindrical coordinates $(\theta, y, r)$ directly or pre-baked curved geometry so the entire tower wraps cleanly with zero seams at $\theta = 0 / 2\pi$.
    *   Forward+ or Deferred-lite lighting with dynamic point lights (torches, reactor glow, plasma sparks), normal mapping, fog/atmospheric depth, and crisp pixel-art or high-contrast cel/PBR hybrid shading.
    *   Post-processing: subtle bloom for emissive mecha elements, vignette, directional screen shake, and chromatic aberration on heavy hits.
*   **Physics & Collision:**
    *   Custom cylindrical AABB solver handling angular wrap-around natively (shortest angular distance $\Delta\theta$).
    *   Sub-stepping on high-velocity dashes so the player never tunnels through thin platforms.
*   **Level Format:** Data-driven `.ron` (Rusty Object Notation) files defining tower radius splines $r(y)$, platform segments $(\theta_{\text{start}}, \theta_{\text{end}}, y, \text{height}, \text{type})$, enemy spawns, grapple nodes, and lighting cues.