# REVOLVE: Architectural & Dynamic Level Design Specification

## Problem Statement
Currently, levels in **REVOLVE** rely too heavily on flat horizontal arc segments defined by `(theta_start, theta_end, y, height, type)` at a largely static radial offset. Even with moving, trapped, or disappearing variants, gameplay reads as flat 2D rectangles wrapped around a tube.

**Design Goal:** Exploit the cylindrical coordinate system $(\theta, y, r)$, variable tower width $r(\theta, y)$, and Gothic-mecha architecture so the tower itself becomes the playground—while breaking up visual monotony through structural variety and a vast, atmospheric background world of neighboring monoliths. **Rule of thumb:** Avoid placing a platform whose only job is *"stand here."* Every piece of masonry should push you, tilt under you, hide a route inside it, react to your weapon, or be driven by the tower's own machinery.

---

## 1. General Tower Variety (Breaking Visual & Structural Sameness)
Beyond individual platform mechanics, the tower itself should constantly change *silhouette, texture, density, and mood* as the player climbs so no two stretches feel generated from the same kit.

* **Asymmetric Silhouettes & Material Shifts:** Avoid repeating the same grey ashlar brick texture around all $360^\circ$. Blend weathered sandstone, riveted cast-iron bulkheads, scorched furnace slag, oxidized copper domes, and cracked obsidian plating—even within the same stratum. Let one face of the tower be heavily fortified mecha armor while the opposite face ($\theta + \pi$) is crumbling gothic stonework overtaken by rust and iron scaffolding.
* **Rhythm of Density vs. Open Air:** Alternate tightly packed, claustrophobic interiors and cluttered machinery clusters with sweeping, sparse "breather" vistas where only a lone buttress or chain crosses open sky.
* **Dynamic Damage & Decay States:** Show the tower's history on its facade—shattered bell towers, half-collapsed siege bridges, severed hydraulic conduits venting steam, burned-out reactor husks, and giant embedded harpoons or chains from ancient battles.
* **Shifting Lighting & Weather Bands:** Tie visual variety to altitude and face orientation. As the player rotates around the cylinder, transition from pitch-black shadow faces lit only by amber braziers and welding arcs to storm-lit faces drenched in pale moonlight, acid rain, drifting ash, or orbital lightning.
* **Non-Uniform Section Profiles:** Vary floor-to-floor geometry heavily: octagonal masonry tiers, fluted cathedral ribs, exposed skeletal steel trusses, bulbous reactor drums, and narrow jagged spires.

---

## 2. The Universe of Towers (Parallax Backgrounds & World-Building)
The skybox shouldn't just be flat fog. Frame **REVOLVE** inside a colossal, haunting mega-structure horizon filled with **other monoliths** stretching into the abyss.

* **Distant Sister Towers (Cylindrical Parallax):** Place silhouettes of neighboring towers at varying radial distances in the background layer. Because the camera orbits the player's tower, these distant monoliths sweep smoothly across the horizon in dramatic parallax—creating an immediate sense of immense scale.
* **Distinct Tower Archetypes on the Horizon:**
  * *Ruined / Leaning Spires:* Broken monoliths snapped in half or tilted at impossible angles, pouring slow plumes of ash and smoke.
  * *Active Foundry Towers:* Distant dark silhouettes pulsing with molten orange furnace slits, rising slag-glow, and faint searchlight beams.
  * *Connected Mega-Bridges & Catenary Chains:* Colossal, sagging suspension chains, aqueduct pipes, and rusted orbital cables linking the player's tower to neighboring monoliths—some stretching far off into the fog.
  * *Lightning-Wracked Crown Spires:* Tall, needle-thin silhouettes in the upper strata drawing constant silent lightning arcs from the stratosphere.
* **Dynamic Background Events:** Make the distant world feel alive with tiny distant welding flashes, slow-moving freighter silhouettes or mechanical drakes circling far-off towers, colossal gear-rings rotating on neighboring shafts, and altitude-layered volumetric cloud banks you literally climb *above*.
* **Technical Fit (`wgpu`):** Render distant towers as ultra-low-poly cylindrical/silhouetted meshes placed on a secondary sky-dome pass driven by a damped fraction of the player camera's $(\theta_{\text{cam}}, y_{\text{cam}})$, shaded with simple distance fog, rim-lighting, and emissive window/reactor masks.

---

## 3. Exploit the Missing Axis ($r$): Depth, Bricks & Windows
Pulling geometry inward and outward along the radial axis $r$ breaks the single-shell feel immediately.

* **Telescoping Masonry ("The Tower Breathes"):** Instead of floating blocks popping into thin air, individual ashlar bricks push straight out from the curved tower wall on hydraulic pistons, acting as temporary ledges before retracting flush into the stone. Stagger them in spiraling waves around $\theta$, or trigger them in reaction to nearby impacts. (*Inspiration: Super Mario Bros. Wonder, Celeste rhythm blocks.*)
* **Stained-Glass "Phase" Windows:** Massive rose windows or data-wards flush in the cathedral wall that behave like *Celeste*'s Dream Blocks. Dashing into one dissolves the player into light/data, pulls them *through* the solid masonry curvature, and launches them out a linked window pane or skylight while preserving velocity.
* **Recessed Doorways & Core Cut-Throughs:** A modern twist on *Nebulus*. Arched crypt portals let the player step *inward* along $r$ into a dark interior rib behind the facade, navigate a short trap hallway, or emerge on the opposite face of the tower ($\theta + \pi$). Use cut-away lighting so the player's silhouette remains visible behind exterior iron grates.
* **Hinged Buttress Ribs & Drawbridges:** Iron walkways folded vertically flush against the tower skin. They read as decorative wall ribs until the player slashes a glowing bronze pin or shoots a pulley (e.g., with the Crossbow Railgun), slamming the rib down into a permanent shortcut or angled bridge.

---

## 4. Turn Ornament Into Traversal (No-Floor Verticality)
Build vertical stretches with zero traditional floors—only architectural props to climb, deflect, shatter, or ride.

* **Gargoyles (3 Readable States):**
  1. *Weathered Stone:* Small, sloped perches shaped like hunched shoulders—tight breathers vulnerable to ranged fire.
  2. *Cracked Gargoyles:* Tremble under weight, then shear off and plummet downward as falling stone you can jump off immediately or ride into a secret alcove.
  3. *Living/Mecha Gargoyles:* Statues bolted to the masonry that awaken when approached, flapping into open air so you can pogo-slash off their brass wings to chain upward. (*Inspiration: Bō: Path of the Teal Lotus.*)
* **Resonant Belfry Bells:** Massive cracked bronze bells mounted to exterior buttresses. Hitting one with a slash or Heavy Slam sends a visible golden shockwave ring sweeping $180^\circ$ to $360^\circ$ around the tower. The ring temporarily freezes spinning gears, solidifies holographic data-ledges, or shakes loose hanging chains. (*Inspiration: Blasphemous 2.*)
* **Swaying Chain-Curtains & Censer Pendulums:** Vertical iron chains that physically bend and sway when dashed past or jumped off. Pushing off imparts angular swing, enabling momentum-based vaulting—especially once the chain-lance grapple is unlocked. (*Inspiration: Sanabi.*)
* **Counterweight Scaffolds (Trebuchets & Seesaws):** Wide iron beams suspended on a central brass axle bolted to the masonry. Standing on one end dips it down and lifts the opposite end toward a high niche. Heavy Slamming the low end while an automaton stands on it—or dropping onto the beam from above—catapults the player skyward along the arc.
* **Steam Vents & Boiler Flaps:** Riveted copper hatches over slag vents. Standing on a closed hatch pressurizes it until it bursts open sideways or diagonally, launching the player along the curve. Include steady upward steam plumes that can be deflected by closing louvers. (*Inspiration: Animal Well.*)

---

## 5. Break the Horizontal Grid: Slopes, Wheels & Collapse
Replace predictable horizontal hops with continuous curves, rotating machinery, and reactive destruction.

* **Helical Ramps & Curved Flying Buttresses:** Diagonal stone ramps and arched flying buttresses that spiral up or down the cylinder. Sliding down a buttress builds rapid angular velocity $\dot{\theta}$ for long launches across open air, adding bursts of kinetic downhill flow between tight climbs. (*Inspiration: Gravity Circuit, Pizza Tower.*)
* **Clockwork Teeth & Freight Lifts:** Make the outer teeth of giant vertical gear-wheels physical footholds that scoop the player along a curved arc, carry them over spinning axles, and hand them off onto meshing wheels. Pair with moving overhead gantry hooks and molten-slag ore buckets.
* **Shattering Facade Cascades:** Towering walls of cracked masonry where a Heavy Slam—or baiting a Cenotaph Turret's shot—shatters an entire section into tumbling stone slabs. Falling bricks retain physical collision briefly, turning demolition into an improvised mid-air staircase. (*Inspiration: Dead Cells, Ori and the Will of the Wisps.*)
* **Parry/Dash Nodes Built Into Traps:** Glowing capacitor pylons, plasma bolts, and rotating welding sparks placed across vertical shafts with no platforms. Letting players parry-bounce or dash-reset off active hazards turns danger into a high-skill highway. (*Inspiration: Nine Sols, Ori's Bash.*)

---

## 6. Architecture Only a Cylinder Can Do
Leverage variable width $r(\theta, y)$ and circular wrap-around so the tower never feels like a flat level bent into a tube.

* **Concentric "Combination Lock" Rings:** Split a towering drum into 2–3 stacked cylindrical bands rotating at different speeds. Arched window shafts, recessed ledges, and ladder-ribs align into a vertical chimney only briefly—forcing players to surf horizontally across seams as the tower twists underneath them.
* **Pinch Chimneys vs. Cathedral Drums:**
  * *Pinch ($r \approx 8\text{m}$):* Wall-jump off both sides of the viewport simultaneously or grapple straight across the exterior curve.
  * *Swell ($r \approx 28\text{m}$):* Expose giant flying buttresses radiating outward into empty fog with long orbital wind arcs.
* **Astrolabe / Crane Sweepers (Upper Strata):** Massive bronze crane arms or rotating astronomical rings attached to the central core. Grappling a sweeping tip whips the player $180^\circ$ around the back of the tower before flinging them off at peak angular velocity.
* **Exterior-to-Interior Breach:** Shatter a section of outer cathedral plating so the player climbs along the *inside curve* of the remaining stone shell, with lightning and sky flashing behind massive exposed ribs.

---

## 7. Stratum-by-Stratum Architectural Mapping
Align each stratum's signature architecture with its permanent movement unlock:

| Stratum | Key Unlock | Signature Architectural Pieces | Background / Horizon Tone |
| :--- | :--- | :--- | :--- |
| **I. The Ash Crypts** | Wall Slide / Jump | Telescoping masonry bricks, cracked slam-through slabs, recessed crypt doorways ($\theta \to \theta + \pi$) | Dense ash fog, glowing slag-bases of neighboring foundry towers |
| **II. The Ironworks** | Double Jump, Heavy Slam | Seesaw counterweight beams, pressurized boiler hatches, vertical slag-buckets, destructible brick cascades | Towering iron stacks, catenary supply chains spanning to distant silhouettes |
| **III. The Belfry** | Horizontal Dash | Resonant bronze bells (shockwave rings), gargoyle perches/awakenings, swaying censer chain-curtains | Leaning broken spires, slow-moving clouds, distant searchlight sweeps |
| **IV. The Engine Nave** | Grapple / Chain-Lance | Meshing clockwork gear-teeth, hinged iron buttress bridges, sweeping gantry crane arms | Colossal rotating outer gear-rings on adjacent monoliths |
| **V. The Reliquary** | 8-Way & Double Dash | Stained-glass phase windows (pass-through momentum), concentric rotating drum rings, parry-boost pylons | Above the storm deck; rose-window glow from twin cathedral towers |
| **VI. The Apex Spire** | Full Tech Chaining | Exposed curved flying buttresses, orbiting astrolabe rings, exterior-to-interior shattered shell arenas | Pitch-black stratosphere, lightning-wracked crown needles |

---

## 8. Recommended Upgrade to `.ron` Level Schema & Rust Types
The current flat-arc tuple `(theta_start, theta_end, y, height, type)` encourages flat shelves. Upgrading to an enum-driven geometry schema allows the existing cylindrical collision solver and WGSL renderer to support all mechanics above cleanly:

```rust
pub enum TowerFeature {
    /// Traditional arc ledge, plus optional radial depth extrusion along `r`
    Ledge {
        theta: (f32, f32),
        y: f32,
        r_offset: f32,
        piston_curve: Option<AnimCurve>,
    },
    /// Helical ramp or arched flying buttress (non-zero dy/dtheta)
    Slope {
        start: (f32, f32, f32), // (theta, y, r_offset)
        end: (f32, f32, f32),
        slide_boost: f32,
    },
    /// Interactive wall-mounted prop that reacts instead of simply blocking movement
    Prop {
        kind: PropKind,
        theta: f32,
        y: f32,
        radius_m: f32,
        linked_id: Option<u32>,
    },
    /// Rotating cylindrical band holding nested features (offsets theta dynamically)
    DrumRing {
        y_band: (f32, f32),
        omega: f32, // rad/s
        children: Vec<TowerFeature>,
    },
    /// Axle-mounted seesaw or swinging crane arm
    PivotBeam {
        anchor: (f32, f32), // (theta, y)
        span_rad: f32,
        max_tilt: f32,
        counterweight: bool,
    },
}

pub enum PropKind {
    Bell { shockwave_arc_rad: f32, freeze_duration_s: f32 },
    StainedGlassPortal { exit_id: u32, exit_boost: f32 },
    CryptDoorway { exit_theta: f32, exit_y: f32 },
    Gargoyle { state: GargoyleState },
    HingeBridge { length_rad: f32, pin_hp: u8 },
    BoilerHatch { launch_vel: (f32, f32), charge_time_s: f32 },
    ParryPylon,
}

pub enum GargoyleState {
    WeatheredStone,
    Cracked { drop_delay_s: f32 },
    Awakening { wake_radius_m: f32 },
}

/// Background parallax monoliths forming the wider "universe of towers"
pub struct HorizonTower {
    pub theta_anchor: f32,
    pub distance_factor: f32, // Controls cylindrical parallax rate
    pub silhouette: TowerSilhouette, // LeaningSpire, FoundryStack, CrownNeedle, RuinedColossus
    pub emissive_color: [f32; 3],
    pub linked_chains: bool,
}
```

### Quick Implementation Priority
Even replacing **30–40%** of existing flat segments with `Slope` buttresses, piston-driven `Ledge` masonry, and interactive `Bell`/`Gargoyle` props—while dropping a handful of silhouetted `HorizonTower` meshes into the background pass—will dramatically transform how alive and monumental the world feels.