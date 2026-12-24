//! Presentation of a [`World`]: camera, animation, particles and screen
//! effects. Runs once per rendered frame and only ever reads game state.

use crate::engine::camera::{CameraTarget, OrbitCamera};
use crate::engine::frame::{Actor, FrameData, Palette, PostParams, RibbonKind, Sprite, SpriteKind};
use crate::engine::particles::{Particle, Particles};
use crate::engine::pixel::Canvas;
use crate::engine::timestep::SIM_DT;
use crate::game::enemies::{Mood, TURRET_BEAM};
use crate::game::ferry::{self, Beat, CHAIN_END, Ride, Rider};
use crate::game::ghost::Moment;
use crate::game::hero::{self, Drawing, HERO_GLOW, HeroPose, Motion, Stroke};
use crate::game::horizon::{self, Weather};
use crate::game::physics::{PLAY_OFFSET, play_radius};
use crate::game::player::{MoveEvent, Player, RUN_SPEED};
use crate::game::props::Struck;
use crate::game::stage::{EnemyKind, Stage};
use crate::game::stage_view::{StageView, world_at};
use crate::game::troupe_view;
use crate::game::warden::Deed;
use crate::game::warden_view;
use crate::game::world::{Event, EventKind, STRIKE_TIME, Strike, World};
use crate::game::{foes, stage_view::frame_at};
use crate::math::cylindrical::{CylPos, delta_theta, lerp_theta, radial, tangent, wrap_theta};
use crate::math::rng::Rng;
use crate::math::{damp, lerp, smoothstep};
use glam::{Quat, Vec3, Vec4};
use std::sync::Arc;

const GHOST_LIFE: f32 = 0.26;
/// Enough to clear a ledge's front edge from where characters stand.
const PASS_LIFT: f32 = 1.4;
/// How far inside the wall a crypt passage runs.
const CRYPT_DEPTH: f32 = 3.4;

struct Ghost {
    canvas: Arc<Canvas>,
    pos: Vec3,
    life: f32,
}

/// Verlet strip hanging from the hunter's shoulders, simulated in the world
/// and painted into the sprite.
struct Cape {
    pts: Vec<(Vec3, Vec3)>,
}

const CAPE_NODES: usize = 9;
const CAPE_LINK: f32 = 0.150;

impl Cape {
    fn reset(&mut self, at: Vec3) {
        self.pts = (0..CAPE_NODES)
            .map(|i| {
                let p = at - Vec3::Y * CAPE_LINK * i as f32;
                (p, p)
            })
            .collect();
    }

    /// `side` is the way the hunter faces: the cape stays behind them, but no
    /// more than `room` metres behind.
    fn update(&mut self, root: Vec3, side: Vec3, room: f32, wind: Vec3, time: f32, dt: f32) {
        if self.pts.len() != CAPE_NODES || self.pts[0].0.distance(root) > 4.0 {
            self.reset(root);
        }
        let dt = dt.clamp(1e-4, 1.0 / 30.0);
        // Faster air makes it snap harder, across the way that it streams.
        let flow = ((root - self.pts[0].0) / dt).clamp_length_max(26.0);
        let across = (Vec3::Y * flow.dot(side) - side * flow.y).normalize_or(side);
        let snap = across * (4.0 + 2.2 * flow.length());
        let give = 1.0 - (-24.0 * dt).exp();
        let carried = root - self.pts[0].0;
        for (i, (p, prev)) in self.pts.iter_mut().enumerate().skip(1) {
            let flutter = (time * 14.0 - i as f32 * 0.9).sin() * i as f32 / CAPE_NODES as f32;
            let mut v = (*p - *prev) * (1.0 - 6.5 * dt);
            // When the hunter pulls up out of a dash, the cape catches up at
            // the pace of cloth. Any faster and it flies round their neck.
            v -= side * ((v - carried).dot(side) - 4.0 * dt).max(0.0);
            *prev = *p;
            *p += v + (Vec3::Y * -32.0 + wind + snap * flutter) * dt * dt;
            // There is a body in the way in front, and maybe a wall behind.
            let ahead = (*p - root).dot(side);
            let push = side * ((ahead - ahead.clamp(-room, 0.03)) * give);
            (*p, *prev) = (*p - push, *prev - push * 0.7);
        }
        self.pts[0] = (root, root);
        for _ in 0..6 {
            for i in 1..CAPE_NODES {
                let d = self.pts[i].0 - self.pts[i - 1].0;
                let fix = d * (1.0 - CAPE_LINK / d.length().max(1e-4));
                if i == 1 {
                    self.pts[1].0 -= fix;
                } else {
                    self.pts[i].0 -= fix * 0.5;
                    self.pts[i - 1].0 += fix * 0.5;
                }
            }
        }
    }
}

/// The hunter of an earlier climb, acting out what the ghost file remembers.
#[derive(Default)]
struct Echo {
    motion: Motion,
    pose: HeroPose,
    drawing: Drawing,
    y: f32,
}

impl Echo {
    fn step(&mut self, m: &Moment, radius: f32, time: f32, dt: f32) {
        let running = m.running && !m.airborne;
        let speed = if running { 1.0 } else { 0.0 };
        let vy = (m.y - self.y) / dt.max(1e-4);
        self.y = m.y;
        self.pose = HeroPose {
            // From where they stand, so that their feet grip the floor.
            run_phase: m.theta * m.facing * radius * hero::CYCLES_PER_METRE,
            speed,
            vx: speed,
            airborne: m.airborne,
            vy: if m.airborne {
                vy.clamp(-20.0, 16.0)
            } else {
                0.0
            },
            time,
            blade: crate::game::loadout::Blade::default().stats().look,
            ..Default::default()
        };
        self.drawing = self.motion.step(&self.pose, m.facing, dt);
    }
}

pub struct Scene {
    pub camera: OrbitCamera,
    pub particles: Particles,
    view: StageView,
    cape: Cape,
    ghosts: Vec<Ghost>,
    ghost_timer: f32,
    pub(super) hero: Arc<Canvas>,
    motion: Motion,
    /// The hunter as last drawn.
    pub(super) drawn: Drawing,
    /// Smoothed cloth drag: behind, and upward while falling.
    sway: (f32, f32),
    pub time: f32,
    damage: f32,
    aberration: f32,
    lightning: f32,
    next_bolt: f32,
    ember_debt: f32,
    /// How far the tower had been turned when last drawn.
    turn: f32,
    /// Where the ghost being raced is now.
    pub rival: Option<Moment>,
    echo: Echo,
    /// The chain ferry, while the hunter is on it.
    pub ride: Option<Ride>,
    /// Where a chain is moored, on a tower that was reached by one.
    dock: Option<(f32, f32)>,
    /// Height of the slag, once it no longer follows the climb.
    slag: Option<f32>,
}

/// Smoothly interpolated player position for this frame.
fn player_pose(p: &Player, alpha: f32) -> CylPos {
    let prev = CylPos::new(p.prev.0, p.prev.1, PLAY_OFFSET);
    prev.lerp(&CylPos::new(p.body.theta, p.body.y, PLAY_OFFSET), alpha)
}

impl Scene {
    pub fn new(view: StageView, stage: &Stage, theta: f32, y: f32) -> Self {
        let mut camera = OrbitCamera::new(theta, y, stage.profile.radius_at(y));
        // Whichever way things slide has to look like down.
        camera.roll = -(stage.course.lean * 0.0085).clamp(-0.2, 0.2);
        Self {
            camera,
            particles: Particles::default(),
            view,
            cape: Cape { pts: Vec::new() },
            ghosts: Vec::new(),
            ghost_timer: 0.0,
            hero: Arc::new(Canvas::new(1, 1, 0, 0)),
            motion: Motion::default(),
            drawn: Drawing::default(),
            sway: (0.0, 0.0),
            time: 0.0,
            damage: 0.0,
            aberration: 0.0,
            lightning: 0.0,
            next_bolt: 4.0,
            ember_debt: 0.0,
            turn: stage.course.turn,
            rival: None,
            echo: Echo::default(),
            ride: None,
            dock: None,
            slag: None,
        }
    }

    /// Put the hunter on the chain, coming or going.
    pub fn board(&mut self, ride: Ride) {
        self.dock = Some(ride.dock);
        if ride.inbound {
            let (theta, y, zoom) = ride.view();
            self.camera.zoom = zoom;
            self.camera.snap_to(&CameraTarget {
                theta,
                y,
                vx: 0.0,
                vy: 0.0,
                grounded: true,
                radius: self.camera.radius,
            });
        }
        self.ride = Some(ride);
    }

    /// Advance a ride by one rendered frame, in place of [`Self::update`].
    pub fn travel(&mut self, w: &World, dt: f32) -> Vec<Beat> {
        let Some(mut ride) = self.ride.take() else {
            return Vec::new();
        };
        let profile = &w.stage.profile;
        self.tick(w, dt);
        let place = |r: &Rider| world_at(profile, r.feet.theta, r.feet.y, r.feet.r_offset);
        let last = place(&ride.rider());
        let beats = ride.step(dt);
        let r = ride.rider();
        let feet = place(&r);
        let vel = (feet - last) / dt.max(1e-4);
        let side = tangent(r.feet.theta) * r.facing;
        let (ahead, hand) = (vel.normalize_or(side), feet + self.hand(&r));

        let fx = &mut self.particles;
        let (grey, hot) = (Vec3::new(0.20, 0.19, 0.19), Vec3::new(1.0, 0.7, 0.35));
        for b in &beats {
            match b {
                Beat::Leap => fx.dust(feet, side * 1.6, 8, grey),
                Beat::Grab => {
                    fx.sparks(hand, Vec3::Y * -0.4, 20, 6.0, hot);
                    fx.flash(hand, 0.7, w.stage.palette.accent2 * 2.0, 0.18);
                    self.camera.add_shake(0.10);
                }
                Beat::Haul => {
                    fx.sparks(hand, -side, 16, 7.0, hot);
                    self.camera.add_shake(0.14);
                }
                // The pulley spits as it runs.
                Beat::Link => fx.sparks(hand, ahead * -0.9, 5, 6.0, hot),
                Beat::Release => fx.sparks(hand, Vec3::Y * -0.3, 8, 4.0, hot),
                Beat::Land => {
                    fx.dust(feet, side * 2.6, 14, grey);
                    self.camera.add_shake(0.12);
                }
            }
        }
        // Air rushing by.
        if r.holding && vel.length() > 5.0 && fx.rng.chance(dt * 45.0) {
            let off = fx.dir() * 2.6;
            fx.push(Particle {
                kind: SpriteKind::Spark,
                pos: feet + Vec3::Y + off + ahead * 3.0,
                vel: vel * -0.9,
                life: 0.34,
                size: 0.014,
                color: Vec3::new(0.45, 0.50, 0.55),
                opacity: 0.0,
                ..Default::default()
            });
        }

        let (theta, y, zoom) = ride.view();
        self.camera.zoom = damp(self.camera.zoom, zoom, 4.0, dt);
        let radius = profile.radius_at(y);
        self.camera.follow(
            &CameraTarget {
                theta,
                y,
                vx: 0.0,
                vy: 0.0,
                grounded: true,
                radius,
            },
            dt,
        );
        let pose = HeroPose {
            time: self.time,
            blade: w.loadout.blade.stats().look,
            ..r.pose
        };
        // Cloth streams out along the chain rather than drooping under it.
        let wind = side * (-8.0 * vel.dot(side) - 3.0) - Vec3::Y * (1.1 * vel.y);
        self.paint_hero(&pose, r.facing, feet, side, wind, dt);
        self.ride = Some(ride);
        beats
    }

    /// After the last gate: rise off the summit as the slag drains away and
    /// morning comes. `t` is seconds since it opened.
    pub fn epilogue(&mut self, w: &World, t: f32, dt: f32, aspect: f32) -> FrameData {
        self.time += dt;
        self.particles.update(dt);
        self.damage = 0.0;
        self.aberration = 0.0;
        let k = smoothstep(0.0, 16.0, t);
        let b = w.player.body;
        let c = &mut self.camera;
        c.roll = damp(c.roll, 0.0, 1.0, dt);
        c.theta = wrap_theta(c.theta + (0.035 + 0.025 * k) * dt);
        c.y = damp(c.y, b.y + 1.6 + 13.0 * k, 0.8, dt);
        c.zoom = damp(c.zoom, 18.5 + 30.0 * k, 0.8, dt);
        c.pitch = damp(c.pitch, 3.4 + 7.0 * k, 0.8, dt);
        self.pose_hero(w, b.theta, b.y, 0.0, dt);
        // Down it goes, past everything that was climbed.
        let slag = lerp(w.rising_y, -70.0, smoothstep(2.0, 18.0, t));
        self.slag = Some(slag);
        let mut f = self.draw(w, 1.0, aspect);
        f.abyss_y = slag;
        let p = &mut f.palette;
        let v = Vec3::new;
        let dawn = smoothstep(3.0, 20.0, t);
        p.sky_top = p.sky_top.lerp(v(0.030, 0.075, 0.190), dawn);
        p.sky_low = p.sky_low.lerp(v(0.520, 0.190, 0.080), dawn);
        p.fog = p.fog.lerp(v(0.135, 0.070, 0.070), dawn);
        p.fog_density = lerp(p.fog_density, p.fog_density * 0.30, dawn);
        p.abyss = p.abyss.lerp(v(0.10, 0.025, 0.015), dawn);
        p.key = p.key.lerp(v(1.0, 0.66, 0.40), dawn);
        p.key_strength = lerp(p.key_strength, 4.2, dawn);
        p.ambient_up = p.ambient_up.lerp(v(0.12, 0.14, 0.22), dawn);
        p.ambient_down = p.ambient_down.lerp(v(0.12, 0.055, 0.035), dawn);
        p.stars *= 1.0 - dawn;
        p.storm *= 1.0 - dawn;
        f
    }

    /// From the hunter's boots to the hand that holds the chain.
    fn hand(&self, r: &Rider) -> Vec3 {
        let (x, y) = hero::grip(&r.pose);
        (tangent(r.feet.theta) * (r.facing * x) + Vec3::Y * y) * hero::PIXEL
    }

    /// Everything that runs whatever the hunter is doing.
    fn tick(&mut self, w: &World, dt: f32) {
        self.time += dt;
        if let Some(m) = &self.rival {
            let radius = play_radius(&w.stage.profile, m.y);
            self.echo.step(m, radius, self.time, dt);
        }
        self.ambient(&w.stage, w.rising_y, dt);
        self.particles.update(dt);
        self.damage = damp(self.damage, 0.0, 3.0, dt);
        self.aberration = damp(self.aberration, 0.0, 7.0, dt);
    }

    /// Advance everything cosmetic by one rendered frame.
    pub fn update(&mut self, w: &World, events: &[Event], alpha: f32, dt: f32) {
        for e in events {
            self.react(w, e);
        }
        self.tick(w, dt);

        let p = &w.player;
        let CylPos { theta, y, .. } = player_pose(p, alpha);
        // The view stays with the player while the tower goes by.
        let by = w.stage.course.turn - self.turn;
        if by != 0.0 {
            self.turn = w.stage.course.turn;
            self.camera.theta = wrap_theta(self.camera.theta - by);
            let spin = Quat::from_rotation_y(-by);
            for (p, prev) in &mut self.cape.pts {
                (*p, *prev) = (spin * *p, spin * *prev);
            }
        }
        // Step back for a Warden; there is a lot of it.
        let duel =
            w.warden.as_ref().is_some_and(|k| k.is_awake()) && (y - w.stage.height).abs() < 7.0;
        let zoom = if duel { 24.0 } else { 18.5 };
        self.camera.zoom = damp(self.camera.zoom, zoom, 1.8, dt);
        self.camera.follow(
            &CameraTarget {
                theta,
                y: y + if duel { 1.4 } else { 0.0 },
                vx: p.body.vx,
                vy: p.body.vy,
                grounded: p.ground.is_some(),
                radius: w.stage.profile.radius_at(y),
            },
            dt,
        );
        // The world is drawn a little behind the last step it took.
        let lag = if w.hitstop > 0.0 {
            0.0
        } else {
            (1.0 - alpha) * SIM_DT
        };
        self.pose_hero(w, theta, y, lag, dt);
    }

    /// Slow orbit for the title screen: no player, just the tower.
    pub fn update_orbit(&mut self, stage: &Stage, dt: f32) {
        self.time += dt;
        let y = 20.0 + (self.time * 0.055).sin() * 9.0;
        self.camera.zoom = 25.0;
        self.camera.pitch = 1.0;
        let theta = self.camera.theta + dt * 0.07;
        let target = CameraTarget {
            theta,
            y,
            vx: 0.0,
            vy: 0.0,
            grounded: true,
            radius: stage.profile.radius_at(y),
        };
        self.camera.follow(&target, dt);
        self.camera.theta = theta;
        self.ambient(stage, -4.0, dt);
        self.particles.update(dt);
    }

    fn pose_hero(&mut self, w: &World, theta: f32, y: f32, lag: f32, dt: f32) {
        let p = &w.player;
        // Inside the tower there is a floor, whatever the climb says.
        let grounded = p.ground.is_some() || p.crypt.is_some();
        let f = p.facing;
        let vx = if p.crypt.is_some() {
            1.0
        } else {
            p.body.vx * f / RUN_SPEED
        };
        self.sway.0 = damp(self.sway.0, p.body.vx * f, 11.0, dt);
        self.sway.1 = damp(
            self.sway.1,
            if grounded { 0.0 } else { -p.body.vy },
            9.0,
            dt,
        );
        let stride = p.body.vx.abs() * lag * hero::CYCLES_PER_METRE;
        let pose = HeroPose {
            run_phase: p.run_phase - if grounded { stride } else { 0.0 },
            speed: if grounded { vx.abs().min(1.0) } else { 0.0 },
            vx,
            airborne: !grounded,
            vy: p.body.vy,
            sliding: p.sliding,
            dashing: p.is_dashing(),
            swinging: p.swing.is_some(),
            slamming: p.is_slamming(),
            hurt: p.stun > 0.0,
            squash: p.squash,
            time: self.time,
            blade: w.loadout.blade.stats().look,
            attack: w.fight.swing.map(|s| Stroke {
                k: ((s.t - lag) / s.time).clamp(0.0, 1.0),
                combo: s.pose(),
                reach: w.loadout.blade.stats().reach / hero::PIXEL,
            }),
            recoil: w.fight.recoil,
            sway: self.sway,
            trail: None,
            chain: p.swing.map(|s| {
                let a = w.stage.course.anchors[s.anchor];
                let along = delta_theta(theta, a.theta) * play_radius(&w.stage.profile, y);
                (along * f).atan2((a.y - y - 1.0).max(0.1))
            }),
        };
        let feet = world_at(&w.stage.profile, theta, y, PLAY_OFFSET);
        let side = tangent(theta) * f;
        let wind = tangent(theta) * (-p.body.vx * 1.4 + (self.time * 0.7).sin() * 3.0) - side * 6.0;
        self.paint_hero(&pose, f, feet, side, wind, dt);

        // Afterimages.
        self.ghosts.retain_mut(|g| {
            g.life -= dt;
            g.life > 0.0
        });
        self.ghost_timer -= dt;
        if p.is_dashing() && self.ghost_timer <= 0.0 {
            self.ghost_timer = 0.030;
            self.ghosts.push(Ghost {
                canvas: self.hero.clone(),
                pos: feet,
                life: GHOST_LIFE,
            });
        }
    }

    /// Redraw the hunter's sprite. The cape is simulated in world space so it
    /// trails real motion, then projected onto the sprite's own pixel grid.
    fn paint_hero(
        &mut self,
        pose: &HeroPose,
        facing: f32,
        feet: Vec3,
        side: Vec3,
        wind: Vec3,
        dt: f32,
    ) {
        self.drawn = self.motion.step(pose, facing, dt);
        let root = hero::cape_root(&self.drawn.body);
        let shoulder = feet + (side * root.0 + Vec3::Y * root.1) * hero::PIXEL;
        let room = if pose.sliding { 0.16 } else { 9.0 };
        self.cape.update(shoulder, side, room, wind, self.time, dt);
        // The hem gathers on the floor instead of hanging through it.
        let floor = if pose.airborne { f32::MIN } else { 1.0 };
        let cape: Vec<_> = self
            .cape
            .pts
            .iter()
            .map(|(q, _)| {
                let d = (*q - feet) / hero::PIXEL;
                (d.dot(side), d.y.max(floor))
            })
            .collect();
        let ((cw, ch), (ox, oy)) = (hero::CANVAS, hero::ORIGIN);
        let mut canvas = Canvas::new(cw, ch, ox, oy);
        canvas.clear(facing < 0.0);
        hero::draw(&mut canvas, pose, &self.drawn, &cape);
        self.hero = Arc::new(canvas);
    }

    /// Embers, ash and weather.
    fn ambient(&mut self, stage: &Stage, rising_y: f32, dt: f32) {
        let cam = &self.camera;
        let (theta, y) = (cam.theta, cam.y);
        let weather = stage.def.sky.weather_at(y);
        self.ember_debt += dt
            * match weather {
                Weather::Rain => 150.0,
                Weather::Aether => 26.0,
                _ => 34.0,
            };
        while self.ember_debt >= 1.0 {
            self.ember_debt -= 1.0;
            let r = &mut self.particles.rng;
            let (dt, dy, off) = (r.range(-0.9, 0.9), r.range(-10.0, 8.0), r.range(0.4, 9.0));
            let pos = world_at(&stage.profile, theta + dt, y + dy, off);
            let drift = Vec3::new(r.range(-0.5, 0.5), 0.0, r.range(-0.5, 0.5));
            let life = r.range(2.0, 4.0);
            let size = r.range(0.016, 0.040);
            let ash = Particle {
                kind: SpriteKind::Smoke,
                pos,
                vel: drift - Vec3::Y * 0.6,
                life,
                size: size * 1.4,
                color: Vec3::splat(0.13),
                opacity: 0.55,
                ..Default::default()
            };
            let ember = Particle {
                kind: SpriteKind::Glow,
                pos,
                vel: drift + Vec3::Y * 1.1,
                life,
                size,
                color: stage.palette.accent * 2.4,
                opacity: 0.0,
                ..Default::default()
            };
            let common = r.chance(0.84);
            let fall = r.range(19.0, 24.0);
            self.particles.push(match weather {
                Weather::Ash if common => ash,
                Weather::Embers if common => ember,
                Weather::Ash => ember,
                Weather::Embers => ash,
                // Slanting streaks, with a sour tint.
                Weather::Rain => Particle {
                    kind: SpriteKind::Spark,
                    pos: pos + Vec3::Y * 6.0,
                    vel: tangent(theta) * -3.4 - Vec3::Y * fall,
                    life: 0.62,
                    size: 0.016,
                    color: (stage.palette.key + Vec3::new(0.05, 0.30, 0.0)) * 0.42,
                    opacity: 0.0,
                    ..Default::default()
                },
                // Charge hanging in thin air.
                Weather::Aether => Particle {
                    kind: SpriteKind::Glow,
                    pos,
                    vel: drift * 0.5 + Vec3::Y * 0.12,
                    life: life * 0.6,
                    size: size * 1.2,
                    color: stage.palette.accent2 * 2.2,
                    opacity: 0.0,
                    ..Default::default()
                },
            });
        }
        // Spits from the rising hazard when it is close enough to matter.
        if rising_y > y - 14.0 && self.particles.rng.chance((dt * 26.0).min(1.0)) {
            let r = &mut self.particles.rng;
            let (th, off) = (theta + r.range(-0.8, 0.8), r.range(0.2, 6.0));
            let vel = Vec3::Y * r.range(3.0, 8.0);
            let size = r.range(0.05, 0.14);
            let pos = world_at(&stage.profile, th, rising_y, off);
            self.particles.push(Particle {
                pos,
                vel,
                life: 1.2,
                size,
                color: stage.palette.abyss * 3.0,
                gravity: 9.0,
                ..Default::default()
            });
        }
        // Lightning: a double flicker at irregular intervals.
        if stage.palette.storm > 0.4 {
            self.next_bolt -= dt;
            if self.next_bolt <= 0.0 {
                self.lightning = 1.0;
                let gap = 11.0 - 7.0 * stage.palette.storm;
                self.next_bolt = if self.particles.rng.chance(0.4) {
                    0.13
                } else {
                    self.particles.rng.range(gap * 0.6, gap * 1.7)
                };
            }
        }
        self.lightning = damp(self.lightning, 0.0, 7.0, dt);
    }

    fn react(&mut self, w: &World, e: &Event) {
        let stage = &w.stage;
        let at = |dy: f32| world_at(&stage.profile, e.theta, e.y + dy, PLAY_OFFSET + 0.2);
        let feet = -w.player.body.height * 0.5;
        let side = tangent(e.theta);
        let grey = Vec3::new(0.20, 0.19, 0.19);
        let fx = &mut self.particles;
        match e.kind {
            EventKind::Move(m) => match m {
                MoveEvent::Jump => fx.dust(at(feet), side * 1.4, 5, grey),
                MoveEvent::DoubleJump => {
                    fx.ring(at(feet), 0.30, 4.2, HERO_GLOW * 1.6, 0.26);
                    fx.sparks(at(feet), -Vec3::Y, 10, 5.0, HERO_GLOW);
                }
                MoveEvent::WallJump(away) => {
                    let wall = at(0.0) - side * away * 0.4;
                    fx.dust(wall, Vec3::Y * 1.2, 5, grey);
                    fx.sparks(wall, side * away, 7, 5.0, stage.palette.accent);
                }
                MoveEvent::Land(speed) => {
                    let n = (speed * 0.5) as u32;
                    fx.dust(at(feet), side * (1.0 + speed * 0.09), n.min(12), grey);
                    if speed > 18.0 {
                        self.camera.add_shake(0.10);
                    }
                }
                MoveEvent::Dash => {
                    fx.ring(at(0.0), 0.35, 5.5, HERO_GLOW * 1.3, 0.22);
                    let back = side * -w.player.facing;
                    fx.sparks(at(0.0), back, 14, 7.0, HERO_GLOW);
                    self.aberration = 0.09;
                }
                MoveEvent::GrappleAttach => {
                    if let Some(s) = w.player.swing {
                        let a = stage.course.anchors[s.anchor];
                        let pos = world_at(&stage.profile, a.theta, a.y, PLAY_OFFSET);
                        fx.sparks(pos, Vec3::Y * -0.4, 16, 6.0, stage.palette.accent2);
                        fx.flash(pos, 0.8, stage.palette.accent2 * 2.0, 0.18);
                    }
                }
                MoveEvent::GrappleRelease => fx.ring(at(0.0), 0.3, 3.5, HERO_GLOW, 0.2),
                MoveEvent::SlamStart => fx.flash(at(0.0), 0.7, HERO_GLOW * 1.6, 0.16),
                MoveEvent::SlamLand => {
                    fx.dust(at(feet), side * 5.0, 22, grey);
                    fx.sparks(at(feet), Vec3::Y * 0.7, 26, 9.0, stage.palette.accent);
                    fx.ring(at(feet), 0.4, 13.0, stage.palette.accent * 1.8, 0.28);
                    self.camera.add_shake(0.42);
                    self.aberration = 0.10;
                }
                MoveEvent::Footstep => fx.dust(at(feet), side * 0.4, 1, grey),
                MoveEvent::Thrown(_) => {
                    fx.dust(at(feet), side * 4.0, 18, Vec3::splat(0.32));
                    fx.ring(at(feet), 0.4, 9.0, stage.palette.accent * 1.6, 0.26);
                    fx.sparks(at(feet), Vec3::Y, 18, 10.0, stage.palette.accent);
                    self.camera.add_shake(0.22);
                }
                MoveEvent::ChainJump(_) => {
                    fx.sparks(at(0.6), Vec3::Y * -0.4, 9, 5.0, Vec3::new(1.0, 0.7, 0.35));
                }
                MoveEvent::Warp(_) => {
                    // The player is already at the far window: light both ends.
                    let glass = stage.palette.accent2;
                    fx.ring(at(0.0), 0.4, 11.0, glass * 2.0, 0.34);
                    fx.sparks(at(0.0), side * w.player.facing, 44, 12.0, glass);
                    fx.sparks(at(0.0), Vec3::Y * 0.5, 22, 8.0, stage.palette.accent);
                    fx.flash(at(0.0), 1.8, glass * 2.2, 0.22);
                    self.aberration = 0.16;
                }
                MoveEvent::PylonDash(_) => {
                    fx.ring(at(0.0), 0.3, 9.0, HERO_GLOW * 1.8, 0.28);
                    fx.sparks(at(0.0), Vec3::Y * 0.6, 26, 11.0, HERO_GLOW);
                    self.aberration = 0.10;
                }
                MoveEvent::EnterCrypt | MoveEvent::LeaveCrypt => {
                    fx.dust(at(feet), side * 1.2, 8, grey);
                }
            },
            EventKind::Warden(d) => {
                let hot = stage.palette.accent;
                match d {
                    Deed::Wake => {
                        fx.flash(at(2.0), 3.5, hot * 1.6, 0.6);
                        self.camera.add_shake(0.6);
                    }
                    Deed::Tell(_) | Deed::Bolt(_) => {
                        fx.ring(at(1.5), 1.6, -2.6, hot * 1.6, 0.4);
                    }
                    Deed::Impact(_) => {
                        fx.dust(at(0.1), side * 5.0, 26, grey);
                        fx.sparks(at(0.2), Vec3::Y * 0.8, 24, 10.0, hot);
                        fx.ring(at(0.2), 0.5, 13.0, hot * 1.5, 0.3);
                        self.camera.add_shake(0.34);
                    }
                    Deed::BeamOn => {
                        fx.flash(at(1.0), 2.4, hot * 2.4, 0.25);
                        self.camera.add_shake(0.25);
                    }
                    Deed::Summon(_) => fx.dust(at(1.0), side * 2.0, 14, grey),
                    Deed::Vent(_) => {
                        fx.dust(at(0.6), side * 6.0, 30, Vec3::splat(0.34));
                        fx.sparks(at(0.8), Vec3::Y, 34, 12.0, hot);
                        fx.flash(at(1.0), 2.6, hot * 2.4, 0.2);
                        self.camera.add_shake(0.25);
                    }
                    Deed::Recoil(_) => {
                        fx.ring(at(0.3), 3.4, -6.0, hot * 1.8, 0.5);
                        fx.sparks(at(1.6), Vec3::Y * 0.3, 40, 11.0, Vec3::new(1.0, 0.7, 0.4));
                        fx.flash(at(1.6), 1.6, hot * 2.0, 0.2);
                        self.camera.add_shake(0.35);
                    }
                    Deed::Roar => {
                        fx.ring(at(3.0), 0.8, 18.0, hot * 2.0, 0.5);
                        fx.sparks(at(3.0), Vec3::Y * 0.3, 50, 13.0, hot);
                        self.aberration = 0.2;
                        self.camera.add_shake(0.7);
                    }
                    Deed::Fallen => {
                        for k in 0..9 {
                            let p = at(0.5 + k as f32 * 0.5) + side * ((k % 3) as f32 - 1.0) * 1.6;
                            fx.sparks(p, Vec3::Y * 0.4, 26, 14.0, hot);
                            fx.dust(p, side * 3.0, 10, grey);
                        }
                        fx.ring(at(2.0), 0.8, 24.0, hot * 2.4, 0.8);
                        fx.flash(at(2.0), 6.0, hot * 2.6, 0.6);
                        self.aberration = 0.3;
                        self.camera.add_shake(0.9);
                    }
                }
            }
            EventKind::Lightning => {
                self.lightning = 1.0;
                fx.sparks(at(0.2), Vec3::Y, 40, 13.0, Vec3::new(0.7, 0.85, 1.0));
                fx.ring(at(0.2), 0.4, 11.0, Vec3::new(1.4, 1.7, 2.2), 0.26);
                self.camera.add_shake(0.35);
            }
            EventKind::Incoming => {
                fx.ring(at(0.0), 0.9, -1.6, Vec3::new(1.8, 1.0, 0.3), 0.4);
            }
            EventKind::Grind => {
                // Grit shaken out of the seam behind the ledge.
                let way = side * w.player.turning.signum();
                for k in [-1.0, 0.2, 1.1] {
                    let at = world_at(&stage.profile, e.theta, e.y + feet + 0.1, 0.4) + side * k;
                    fx.dust(at, way * 2.4, 3, grey);
                    fx.sparks(at, way * 0.7, 2, 4.0, stage.palette.accent);
                }
                self.camera.add_shake(0.06);
            }
            EventKind::Awake => {
                fx.dust(at(0.0), side * 2.0, 20, grey);
                fx.sparks(at(0.0), Vec3::Y * 0.4, 14, 7.0, stage.palette.accent);
                self.camera.add_shake(0.12);
            }
            EventKind::Struck(s) => match s {
                Struck::Bell => {
                    let gold = Vec3::new(1.0, 0.76, 0.34);
                    fx.ring(at(0.0), 0.6, 15.0, gold * 2.0, 0.5);
                    fx.flash(at(0.0), 1.6, gold * 2.0, 0.2);
                    self.camera.add_shake(0.20);
                }
                Struck::Pylon => {
                    fx.ring(at(0.0), 0.3, 8.0, HERO_GLOW * 1.8, 0.26);
                    fx.sparks(at(0.0), Vec3::Y, 20, 9.0, HERO_GLOW);
                }
                Struck::Chain | Struck::PinHit => {
                    fx.sparks(at(0.0), Vec3::Y * 0.3, 12, 7.0, Vec3::new(1.0, 0.7, 0.35));
                }
                Struck::Shattered => {
                    for k in 0..7 {
                        let p = at(k as f32 * 0.9) + side * ((k % 3) as f32 - 1.0) * 1.3;
                        fx.dust(p, side * 2.6, 9, grey);
                        fx.sparks(p, Vec3::Y * -0.4, 4, 5.0, stage.palette.accent);
                    }
                    self.camera.add_shake(0.45);
                }
                Struck::PinSheared => {
                    fx.sparks(at(0.0), Vec3::Y, 30, 10.0, Vec3::new(1.0, 0.7, 0.35));
                    fx.flash(at(0.0), 1.0, stage.palette.accent * 2.0, 0.2);
                    self.camera.add_shake(0.25);
                }
            },
            EventKind::Crack => {
                fx.dust(at(feet - 0.4), side * 1.6, 6, grey);
                fx.sparks(at(feet), -Vec3::Y, 5, 2.5, stage.palette.accent);
            }
            EventKind::Collapse => {
                for k in [-1.0, 0.0, 1.0] {
                    let p = at(-0.3) + side * k * 1.2;
                    fx.dust(p, side * 1.4, 9, grey);
                    fx.sparks(p, -Vec3::Y, 6, 4.0, stage.palette.accent);
                }
            }
            EventKind::PlayerHurt => {
                fx.sparks(at(0.0), Vec3::Y * 0.4, 30, 9.0, Vec3::new(1.0, 0.55, 0.25));
                fx.flash(at(0.0), 1.1, Vec3::new(1.6, 0.5, 0.3), 0.16);
                self.damage = 0.42;
                self.aberration = 0.07;
                self.camera.add_shake(0.30);
                // Point back at whatever did it.
                let (theta, y) = w.blame_at;
                let from = world_at(&stage.profile, theta, y, PLAY_OFFSET + 0.3);
                let red = Vec3::new(2.4, 0.35, 0.18);
                fx.ring(from, 1.7, -3.2, red, 0.45);
                fx.ring(from, 0.7, 2.6, red * 0.7, 0.35);
            }
            EventKind::Swallowed => {
                fx.sparks(at(0.0), Vec3::Y, 40, 11.0, stage.palette.abyss);
                fx.flash(at(0.0), 2.2, stage.palette.abyss * 2.4, 0.4);
            }
            EventKind::PlayerDied => {
                fx.sparks(at(0.0), Vec3::Y * 0.3, 70, 12.0, HERO_GLOW);
                fx.dust(at(0.0), side * 2.5, 26, grey);
                fx.ring(at(0.0), 0.5, 11.0, HERO_GLOW * 1.5, 0.5);
                self.camera.add_shake(0.6);
            }
            EventKind::Swing(_) | EventKind::Lunge | EventKind::Shoot => {}
            EventKind::Hit(d) => {
                let away = side * w.arc_to(e.theta).signum();
                let n = (8.0 + d * 5.0) as u32;
                fx.sparks(
                    at(0.0),
                    away * 0.8 + Vec3::Y * 0.2,
                    n.min(34),
                    9.0,
                    Vec3::new(1.0, 0.66, 0.30),
                );
                fx.flash(at(0.0), 0.55, Vec3::new(1.5, 1.2, 0.8), 0.10);
                self.camera.add_shake((0.05 + d * 0.030).min(0.24));
            }
            EventKind::Kill(kind) => {
                fx.sparks(at(0.0), Vec3::Y * 0.5, 46, 12.0, Vec3::new(1.0, 0.55, 0.22));
                fx.flash(at(0.0), 1.4, stage.palette.accent * 2.4, 0.22);
                fx.ring(at(0.0), 0.4, 8.0, stage.palette.accent * 1.4, 0.30);
                let dark = if kind == EnemyKind::Turret {
                    0.17
                } else {
                    0.08
                };
                fx.dust(at(-0.2), side * 1.6, 14, Vec3::splat(dark));
                self.camera.add_shake(0.26);
                self.aberration = self.aberration.max(0.07);
            }
            EventKind::Smoke => {
                fx.dust(at(-0.4), side * 5.0, 26, Vec3::splat(0.045));
                fx.dust(at(0.4), side * 2.5, 14, Vec3::splat(0.06));
            }
            EventKind::Exposed => {
                fx.ring(at(0.0), 0.4, 6.0, Vec3::new(0.8, 0.9, 1.1), 0.3);
                fx.dust(at(-0.5), side * 3.0, 10, Vec3::splat(0.05));
            }
            EventKind::Chant => {
                fx.ring(at(0.3), 3.2, -1.7, Vec3::new(1.6, 1.1, 0.5), 1.2);
            }
            EventKind::Mended => {
                let gold = Vec3::new(1.0, 0.78, 0.42);
                fx.ring(at(0.0), 0.4, 6.0, gold * 2.0, 0.4);
                fx.sparks(at(-0.6), Vec3::Y, 24, 5.0, gold);
                fx.flash(at(0.0), 1.5, gold * 1.8, 0.3);
            }
            EventKind::Broken => {
                fx.sparks(at(0.3), Vec3::Y * 0.4, 34, 9.0, Vec3::new(1.0, 0.52, 0.48));
                fx.flash(at(0.0), 1.0, Vec3::new(2.0, 1.3, 0.9), 0.14);
                self.camera.add_shake(0.10);
            }
            EventKind::Judgement => {
                let gold = Vec3::new(1.0, 0.80, 0.46);
                fx.sparks(at(0.2), Vec3::Y, 30, 11.0, gold);
                fx.ring(at(0.2), 0.4, 8.0, gold * 2.0, 0.26);
                self.camera.add_shake(0.16);
            }
            EventKind::Summoned => {
                let hex = troupe_view::colour(foes::HEX);
                fx.ring(at(0.0), 1.8, -4.0, hex * 2.4, 0.4);
                fx.sparks(at(0.0), Vec3::Y * 0.5, 26, 6.0, hex);
                fx.dust(at(-0.4), side * 1.5, 10, Vec3::splat(0.05));
            }
            EventKind::Snatched => {
                fx.sparks(at(0.0), Vec3::Y, 16, 5.0, Vec3::new(1.0, 0.5, 0.2));
            }
            EventKind::Beat(k) => {
                let last = if k == 3 { 2.4 } else { 0.8 };
                fx.ring(
                    at(0.6),
                    0.4,
                    3.0 + 3.0 * last,
                    Vec3::new(1.0, 0.6, 0.3) * last,
                    0.3,
                );
            }
            EventKind::Tick => {}
            EventKind::EnemyShoot => fx.flash(at(0.0), 0.8, Vec3::new(2.0, 0.7, 0.3), 0.14),
            EventKind::Telegraph(_) => {
                fx.ring(at(0.0), 0.95, -2.2, Vec3::new(1.5, 0.75, 0.25), 0.34);
            }
            EventKind::Beam => {
                fx.flash(at(0.0), 1.1, Vec3::new(2.2, 0.9, 0.4), 0.2);
                self.camera.add_shake(0.10);
            }
            EventKind::Parry => {
                fx.ring(at(0.0), 0.3, 9.0, Vec3::new(1.8, 1.6, 1.1), 0.26);
                fx.flash(at(0.0), 1.2, Vec3::new(2.4, 2.2, 1.6), 0.13);
                fx.sparks(
                    at(0.0),
                    side * w.player.facing,
                    22,
                    11.0,
                    Vec3::new(1.0, 0.92, 0.7),
                );
                self.camera.add_shake(0.16);
            }
            EventKind::Blocked => {
                let back = side * w.arc_to(e.theta).signum() * -1.0;
                fx.sparks(at(0.0), back, 12, 7.0, Vec3::new(0.8, 0.85, 1.0));
            }
            EventKind::Fizzle => fx.sparks(at(0.0), Vec3::Y * 0.3, 5, 3.0, stage.palette.accent),
            EventKind::Shockwave(half) => {
                for i in -7..=7i32 {
                    let th = e.theta + half * i as f32 / 7.0;
                    let p = world_at(&stage.profile, th, e.y + 0.1, PLAY_OFFSET);
                    fx.dust(p, Vec3::Y * 1.5, 2, grey);
                    fx.sparks(p, Vec3::Y, 3, 8.0, stage.palette.accent);
                }
                self.camera.add_shake(0.5);
            }
            EventKind::Healed => {
                fx.ring(at(0.0), 0.9, -2.0, Vec3::new(1.6, 0.3, 0.25), 0.4);
                fx.sparks(at(0.0), Vec3::Y, 16, 4.0, Vec3::new(1.0, 0.30, 0.25));
            }
            EventKind::ShrineTaken => {
                fx.ring(at(0.0), 0.5, 8.0, stage.palette.accent2 * 2.0, 0.6);
                fx.sparks(at(0.0), Vec3::Y, 46, 7.0, stage.palette.accent2);
                fx.flash(at(0.0), 2.0, stage.palette.accent2 * 2.0, 0.35);
            }
            EventKind::GateOpened => {
                fx.ring(at(0.6), 0.6, 9.0, stage.palette.accent2 * 2.0, 0.7);
                fx.sparks(at(0.6), Vec3::Y, 50, 8.0, stage.palette.accent2);
            }
        }
    }

    /// The stratum's colours as they fall on the face now in view: pale under
    /// the moon, and on the far side dark but for the tower's own fires.
    fn face_light(&self, stage: &Stage) -> Palette {
        let mut p = stage.palette;
        let m = stage
            .def
            .sky
            .moonlight(self.camera.theta + stage.course.turn);
        // Dark enough to feel, never so dark that a ledge is lost.
        p.key_strength *= lerp(0.58, 1.30, m);
        p.ambient_up *= lerp(1.05, 1.15, m);
        p.ambient_down *= lerp(1.60, 0.95, m);
        p
    }

    fn begin(&self, stage: &Stage, aspect: f32, abyss_y: f32) -> FrameData {
        let c = &self.camera;
        FrameData {
            reach: (c.zoom - 28.0).max(0.0) * 6.0,
            time: self.time,
            view_proj: c.view_proj(aspect),
            cam_pos: c.eye(),
            cam_theta: c.theta,
            cam_y: c.y,
            cam_axis_dist: c.axis_distance(),
            tower_radius: c.radius,
            turn: stage.course.turn,
            palette: self.face_light(stage),
            abyss_y,
            post: PostParams {
                aberration: self.aberration,
                damage: self.damage,
                lightning: self.lightning,
                ..Default::default()
            },
            ..Default::default()
        }
    }

    /// The tower alone, for menus.
    pub fn draw_orbit(&self, stage: &Stage, aspect: f32) -> FrameData {
        let mut f = self.begin(stage, aspect, -4.0);
        horizon::draw(stage, self.time, &mut f);
        self.view.draw(stage, -4.0, 1.0, self.time, &mut f);
        self.particles.draw(&mut f);
        f
    }

    pub fn draw(&self, w: &World, alpha: f32, aspect: f32) -> FrameData {
        let stage = &w.stage;
        let mut f = self.begin(stage, aspect, w.rising_y);
        horizon::draw(stage, self.time, &mut f);
        let slag = self.slag.unwrap_or(w.rising_y);
        self.view.draw(stage, slag, alpha, self.time, &mut f);

        if let Some(k) = &w.warden {
            let mut lights = Vec::new();
            warden_view::draw(stage, k, self.time, &mut f, &mut lights);
            for (pos, radius, color) in lights {
                f.light(pos, radius, color);
            }
        }
        self.draw_shrines(w, &mut f);
        self.draw_enemies(w, alpha, &mut f);
        troupe_view::draw(w, self.time, &mut f);
        self.draw_shots(w, alpha, &mut f);

        let p = &w.player;
        let rider = self.ride.as_ref().map(Ride::rider);
        let CylPos { theta, y, r_offset } = match &rider {
            Some(r) => r.feet,
            None => player_pose(p, alpha),
        };
        let centre = world_at(&stage.profile, theta, y + 0.95, r_offset);
        // Invulnerability after a hit reads as a fast blink.
        let blink = p.iframes > 0.0
            && rider.is_none()
            && p.crypt.is_none()
            && !p.is_dashing()
            && p.since_dash > 0.1
            && (self.time * 22.0).fract() < 0.4;
        let dead = w.hull <= 0;
        let deep = p.recess();
        if !dead {
            if !blink {
                f.actors.push(Actor {
                    canvas: self.hero.clone(),
                    // Walks in behind the wall, but is never lost from view.
                    pos: world_at(&stage.profile, theta, y, r_offset - deep * CRYPT_DEPTH),
                    pixel: hero::PIXEL,
                    // Long enough to notice, short enough to see past.
                    flash: if p.stun > 0.13 { 0.70 } else { -deep },
                    lift: PASS_LIFT + deep * (CRYPT_DEPTH + 2.0),
                    ghost: None,
                });
            }
            f.player = centre.extend(1.0);
            // The relic throws a little cold light on the wall.
            f.light(
                centre + radial(theta) * 1.1 + Vec3::Y * 0.3,
                4.5,
                HERO_GLOW * 0.30,
            );
        }
        for g in &self.ghosts {
            let k = g.life / GHOST_LIFE;
            f.actors.push(Actor {
                canvas: g.canvas.clone(),
                pos: g.pos,
                pixel: hero::PIXEL,
                flash: 0.0,
                lift: PASS_LIFT,
                ghost: Some((HERO_GLOW * 0.9).extend(k * k)),
            });
        }
        if let Some(m) = &self.rival {
            self.draw_rival(stage, m, &mut f);
        }
        let dock = stage.mooring.map(|m| (m.theta, m.y)).or(self.dock);
        if let Some(d) = dock.filter(|d| (d.1 - self.camera.y).abs() < 14.0) {
            let live = stage.mooring.is_some() && !w.ferried;
            self.draw_mooring(stage, d, live, rider.as_ref(), &mut f);
        }
        for s in &w.strikes {
            self.draw_strike(stage, s, &mut f);
        }
        if let Some(s) = p.swing {
            let a = stage.course.anchors[s.anchor];
            let end = world_at(&stage.profile, a.theta, a.y, PLAY_OFFSET);
            let (x, up) = self.drawn.body.joints().off[2];
            let side = tangent(theta) * p.facing;
            let feet = world_at(&stage.profile, theta, y, r_offset);
            f.beam(
                RibbonKind::Chain,
                feet + (side * x + Vec3::Y * up) * hero::PIXEL,
                end,
                0.055,
                Vec4::new(0.42, 0.36, 0.26, 1.0),
            );
        } else if let Some(i) = self.grapple_hint(w).filter(|_| rider.is_none()) {
            let a = stage.course.anchors[i];
            let pos = world_at(&stage.profile, a.theta, a.y, PLAY_OFFSET + 0.3);
            let pulse = 0.85 + 0.15 * (self.time * 8.0).sin();
            f.sprites.push(Sprite::new(
                SpriteKind::Ring,
                pos,
                0.95 * pulse,
                (stage.palette.accent2 * 1.4).extend(0.0),
            ));
        }
        self.particles.draw(&mut f);
        f
    }

    /// A pale copy of the hunter, keeping to an earlier climb.
    fn draw_rival(&self, stage: &Stage, m: &Moment, f: &mut FrameData) {
        if (m.y - self.camera.y).abs() > 13.0 {
            return;
        }
        let ((cw, ch), (ox, oy)) = (hero::CANVAS, hero::ORIGIN);
        let mut canvas = Canvas::new(cw, ch, ox, oy);
        canvas.clear(m.facing < 0.0);
        let Echo { pose, drawing, .. } = &self.echo;
        let root = hero::cape_root(&drawing.body);
        let cape: Vec<_> = (0..CAPE_NODES)
            .map(|i| (root.0 - i as f32 * 0.9, root.1 - i as f32 * 3.0))
            .collect();
        hero::draw(&mut canvas, pose, drawing, &cape);
        let pos = world_at(&stage.profile, m.theta, m.y, PLAY_OFFSET);
        f.actors.push(Actor {
            canvas: Arc::new(canvas),
            pos,
            pixel: hero::PIXEL,
            flash: 0.0,
            lift: PASS_LIFT,
            ghost: Some(Vec4::new(0.75, 0.95, 1.0, 0.55)),
        });
        f.light(pos + Vec3::Y, 3.5, Vec3::new(0.35, 0.5, 0.6));
    }

    /// The post a chain ferry is tied to, the chain going out from it, and the
    /// pulley when someone is on it.
    fn draw_mooring(
        &self,
        stage: &Stage,
        dock: (f32, f32),
        live: bool,
        rider: Option<&Rider>,
        f: &mut FrameData,
    ) {
        use crate::engine::frame::LocalInstance;
        use crate::engine::mesh::{Mat, Prim};
        use glam::Mat4;
        let at = |t: f32, y: f32, off: f32| world_at(&stage.profile, t, y, off);
        let base = frame_at(dock.0, at(dock.0, dock.1, 0.6));
        let hauled = rider.map_or(0.0, |r| r.k);
        let mut add = |prim, p: Vec3, size: Vec3, turn: Quat, mat, rgb: [f32; 3], e: f32| {
            let m = base * Mat4::from_scale_rotation_translation(size, turn, p);
            f.part(prim, LocalInstance::new(m, mat, rgb, e));
        };
        let v = Vec3::new;
        let id = Quat::IDENTITY;
        let iron = [0.24, 0.24, 0.28];
        add(
            Prim::Box,
            v(0.0, 0.15, 0.0),
            v(1.7, 0.3, 1.1),
            id,
            Mat::Iron,
            iron,
            0.0,
        );
        for x in [-0.55, 0.55] {
            add(
                Prim::Taper,
                v(x, 1.7, 0.0),
                v(0.34, 3.2, 0.42),
                id,
                Mat::Iron,
                iron,
                0.0,
            );
        }
        add(
            Prim::Box,
            v(0.0, 3.3, 0.5),
            v(1.6, 0.26, 1.8),
            id,
            Mat::Brass,
            [1.3; 3],
            0.0,
        );
        let spin = Quat::from_rotation_z(self.time * 0.8 + hauled * 24.0);
        add(
            Prim::Gear,
            v(0.0, 3.3, 1.35),
            v(1.2, 1.2, 0.2),
            spin,
            Mat::Brass,
            [1.5; 3],
            0.0,
        );
        let glow = stage.palette.accent2;
        let live = if live || rider.is_some() { 1.0 } else { 0.12 };
        add(
            Prim::Sphere,
            v(0.0, 2.7, 0.7),
            Vec3::splat(0.34),
            id,
            Mat::Emissive,
            glow.to_array(),
            4.5 * live,
        );
        // Out over the drop and away, pulled down wherever someone hangs.
        let iron = Vec3::new(0.16, 0.14, 0.11).extend(1.0);
        let hung = rider.filter(|r| r.holding);
        let link = |k: f32| {
            let c = ferry::chain(dock, k);
            let sag = hung.map_or(0.0, |r| {
                r.dip * (1.0 - ((k - r.k) / 0.16).abs()).max(0.0).powi(2)
            });
            at(c.theta, c.y - sag, c.r_offset)
        };
        // A joint exactly at the pulley, so that the chain runs through it.
        let mut joints: Vec<f32> = (0..=32).map(|i| i as f32 * CHAIN_END / 32.0).collect();
        joints.extend(hung.map(|r| r.k));
        joints.sort_by(f32::total_cmp);
        for w in joints.windows(2).filter(|w| w[1] - w[0] > 1e-4) {
            f.beam(RibbonKind::Chain, link(w[0]), link(w[1]), 0.10, iron);
        }
        if let Some(r) = hung {
            let feet = at(r.feet.theta, r.feet.y, r.feet.r_offset);
            let (wheel, hand) = (link(r.k), feet + self.hand(r));
            let turn = Quat::from_rotation_z(-r.facing * r.k * 90.0);
            let size = v(0.46, 0.46, 0.14);
            let m = frame_at(r.feet.theta, wheel)
                * Mat4::from_scale_rotation_translation(size, turn, Vec3::ZERO);
            f.part(Prim::Gear, LocalInstance::new(m, Mat::Brass, [1.6; 3], 0.0));
            let strap = Vec4::new(0.42, 0.36, 0.26, 1.0);
            f.beam(RibbonKind::Chain, hand, wheel, 0.05, strap);
            f.light(wheel, 4.0, Vec3::new(1.0, 0.7, 0.35) * 1.2);
        }
        let lamp = at(dock.0, dock.1 + 2.7, 1.6);
        f.light(lamp, 8.0, glow * 4.0 * live);
        f.sprites.push(Sprite::new(
            SpriteKind::Glow,
            lamp,
            1.5,
            (glow * 0.4 * live).extend(0.0),
        ));
    }

    /// Lightning: a tightening thread of light, then the bolt.
    fn draw_strike(&self, stage: &Stage, s: &Strike, f: &mut FrameData) {
        let at = |y: f32| world_at(&stage.profile, s.theta, y, PLAY_OFFSET + 0.2);
        let holy = s.by.is_some();
        let c = if holy {
            Vec3::new(1.0, 0.74, 0.38)
        } else {
            Vec3::new(0.65, 0.82, 1.0)
        };
        let k = (s.t / STRIKE_TIME).min(1.0);
        if s.t < STRIKE_TIME {
            let pulse = 0.6 + 0.4 * (self.time * (10.0 + 30.0 * k)).sin();
            let width = lerp(1.3, 0.3, k);
            let warn = (c * (0.10 + 0.5 * k * pulse)).extend(1.0);
            f.beam(RibbonKind::Haze, at(s.y - 1.0), at(s.y + 12.0), width, warn);
            f.sprites.push(Sprite::new(
                SpriteKind::Ring,
                at(s.y + 0.1),
                lerp(1.6, 0.5, k),
                (c * 1.4 * pulse).extend(0.0),
            ));
            return;
        }
        if holy {
            // Straight down, and gone.
            let k = 1.0 - ((s.t - STRIKE_TIME) / 0.22).min(1.0);
            f.beam(
                RibbonKind::Beam,
                at(s.y),
                at(s.y + 14.0),
                0.75 * k,
                (c * 2.6).extend(1.0),
            );
            f.light(at(s.y + 1.0), 9.0, c * 12.0 * k);
            return;
        }
        let mut rng = Rng::new((self.time * 40.0) as u64);
        let mut from = at(s.y);
        for i in 1..=9 {
            let jag = tangent(s.theta) * rng.range(-0.7, 0.7);
            let to = at(s.y + i as f32 * 1.6) + jag;
            f.beam(RibbonKind::Beam, from, to, 0.26, (c * 4.0).extend(1.0));
            from = to;
        }
        f.light(at(s.y + 1.0), 14.0, c * 26.0);
    }

    fn draw_enemies(&self, w: &World, alpha: f32, f: &mut FrameData) {
        let stage = &w.stage;
        for e in &w.enemies {
            let theta = lerp_theta(e.prev.0, e.body.theta, alpha);
            let y = lerp(e.prev.1, e.body.y, alpha);
            // Gone into its own smoke, or not showing itself for what it is.
            let away = (y - self.camera.y).abs() > 13.0;
            if away || e.is_lure() || e.craft.veil > 0.94 {
                continue;
            }
            let ((cw, ch), (ox, oy)) = (foes::CANVAS, foes::ORIGIN);
            let mut canvas = Canvas::new(cw, ch, ox, oy);
            // Turrets aim freely instead of facing left or right.
            canvas.clear(e.facing < 0.0 && e.kind != EnemyKind::Turret);
            foes::draw(&mut canvas, e);
            let asleep = e.asleep.is_some();
            if asleep {
                canvas.petrify();
            }
            canvas.dissolve(e.craft.veil);
            let fixed = matches!(
                e.kind,
                EnemyKind::Turret | EnemyKind::Binder | EnemyKind::Archer
            );
            // A walker goes through the wall, and leans out of it to strike.
            let within = e.kind == EnemyKind::HollowWalker && e.mood == Mood::Idle;
            let off = if fixed || asleep || within {
                0.75
            } else {
                PLAY_OFFSET
            };
            // Smoke hides any guard but for its shape and its eyes.
            let dim = e.craft.told.smoke && e.kind != EnemyKind::Sootcloak;
            if dim {
                canvas.shroud();
            }
            let pos = world_at(&stage.profile, theta, y, off);
            f.actors.push(Actor {
                canvas: Arc::new(canvas),
                pos,
                pixel: hero::PIXEL,
                flash: match (dim, within) {
                    (true, _) => 0.0,
                    (_, true) if e.flash == 0.0 => -0.40,
                    _ => e.flash * 0.8,
                },
                lift: if fixed || dim { 0.0 } else { PASS_LIFT },
                ghost: None,
            });
            if asleep || dim {
                continue;
            }
            let hot = match e.kind {
                EnemyKind::Votary => Vec3::new(1.0, 0.62, 0.40),
                EnemyKind::Binder => troupe_view::colour(foes::HEX) * 1.4,
                EnemyKind::HollowWalker => Vec3::new(0.30, 0.50, 1.0),
                EnemyKind::Sootcloak => Vec3::new(0.35, 0.40, 0.50),
                _ => Vec3::new(1.0, 0.52, 0.18),
            };
            let centre = pos + Vec3::Y * e.body.height * 0.5;
            f.light(
                centre + radial(theta) * 0.9,
                4.0,
                hot * (0.5 + 3.0 * e.charge()),
            );
            if e.kind == EnemyKind::Turret {
                self.draw_beam(w, theta, y, e, f);
            }
        }
    }

    /// A turret's warning line, then the beam itself.
    fn draw_beam(
        &self,
        w: &World,
        theta: f32,
        y: f32,
        e: &crate::game::enemies::Enemy,
        f: &mut FrameData,
    ) {
        let firing = e.mood == Mood::Strike;
        if !firing && e.charge() == 0.0 {
            return;
        }
        let profile = &w.stage.profile;
        let r = profile.radius_at(y) + PLAY_OFFSET;
        let (mx, my) = e.muzzle();
        let (ux, uy) = (e.aim.sin(), -e.aim.cos());
        // Follow the tower's curve in short chords.
        let at = |d: f32| {
            world_at(
                profile,
                theta + (mx + ux * d) / r,
                y + my + uy * d,
                PLAY_OFFSET,
            )
        };
        let hot = Vec3::new(1.0, 0.42, 0.14);
        let n = 10;
        for i in 0..n {
            let (a, b) = (
                at(TURRET_BEAM * i as f32 / n as f32),
                at(TURRET_BEAM * (i + 1) as f32 / n as f32),
            );
            if firing {
                let k = (e.timer * 14.0).min(1.0) * ((1.05 - e.timer) * 10.0).clamp(0.0, 1.0);
                f.beam(
                    RibbonKind::Beam,
                    a,
                    b,
                    0.42 * k + 0.05,
                    (hot * 3.0).extend(1.0),
                );
                if i % 3 == 1 {
                    f.light(b + radial(theta) * 0.5, 5.5, hot * 5.0 * k);
                }
            } else {
                let c = e.charge();
                let blink = 0.55 + 0.45 * (self.time * (10.0 + 26.0 * c)).sin();
                let v = hot * (0.3 + 1.1 * c * blink);
                f.beam(RibbonKind::Beam, a, b, 0.035 + 0.05 * c, v.extend(0.8));
            }
        }
    }

    fn draw_shots(&self, w: &World, alpha: f32, f: &mut FrameData) {
        let profile = &w.stage.profile;
        for s in &w.shots {
            let (theta, y) = (
                lerp_theta(s.prev.0, s.theta, alpha),
                lerp(s.prev.1, s.y, alpha),
            );
            let pos = world_at(profile, theta, y, PLAY_OFFSET + 0.1);
            let c = Vec3::new(s.color[0] as f32, s.color[1] as f32, s.color[2] as f32) / 255.0;
            let mut c = c * c * (1.0 + 0.5 * s.volley as f32);
            let v = tangent(theta) * s.vx + Vec3::Y * s.vy;
            if s.is_returning() {
                // Turns to amber on its way home: friend or foe, it is coming.
                let near = ((s.swept - std::f32::consts::PI) / 2.0).clamp(0.0, 1.0);
                c = c.lerp(Vec3::new(1.0, 0.55, 0.12) * 1.5, near);
                f.sprites.push(Sprite::new(
                    SpriteKind::Ring,
                    pos,
                    0.34 + 0.08 * (self.time * 26.0).sin(),
                    (c * 1.6 * near).extend(0.0),
                ));
            }
            if s.friendly {
                let tail = Sprite::new(SpriteKind::Spark, pos, 0.13, (c * 4.5).extend(0.0));
                f.sprites.push(tail.stretched(v * 0.018));
                f.sprites.push(Sprite::new(
                    SpriteKind::Glow,
                    pos,
                    0.42,
                    (c * 1.2).extend(0.0),
                ));
            } else {
                // Hostile bolts are fat, round and ringed: read as danger.
                let pulse = 1.0 + 0.15 * (self.time * 30.0).sin();
                f.sprites.push(Sprite::new(
                    SpriteKind::Glow,
                    pos,
                    0.95 * pulse,
                    (c * 1.5).extend(0.0),
                ));
                f.sprites.push(Sprite::new(
                    SpriteKind::Glow,
                    pos,
                    0.30,
                    Vec4::new(3.4, 2.8, 2.2, 0.0),
                ));
                f.sprites.push(Sprite::new(
                    SpriteKind::Ring,
                    pos,
                    0.40 * pulse,
                    (c * 2.2).extend(0.0),
                ));
                let tail = Sprite::new(
                    SpriteKind::Spark,
                    pos - v * 0.05,
                    0.16,
                    (c * 1.6).extend(0.0),
                );
                f.sprites.push(tail.stretched(v * 0.05));
            }
            f.light(pos + radial(theta) * 0.5, 4.5, c * 2.6);
        }
        for (n, a) in w.arcs.iter().enumerate() {
            let (p, q) = (
                world_at(profile, a.from.0, a.from.1, PLAY_OFFSET + 0.2),
                world_at(profile, a.to.0, a.to.1, PLAY_OFFSET + 0.2),
            );
            let blue = Vec3::new(0.40, 0.66, 1.0);
            let frame = (self.time * 40.0) as u64;
            for strand in 0..2u64 {
                let mut rng = Rng::new(frame * 7 + strand + n as u64 * 91);
                let mut prev = p;
                for i in 1..=8 {
                    let k = i as f32 / 8.0;
                    let jag = if i == 8 { 0.0 } else { 0.32 };
                    let next = p.lerp(q, k)
                        + Vec3::Y * rng.range(-jag, jag)
                        + tangent(a.to.0) * rng.range(-jag, jag);
                    f.beam(
                        RibbonKind::Beam,
                        prev,
                        next,
                        0.11,
                        (blue * 2.8 * (a.life * 8.0).min(1.0)).extend(1.0),
                    );
                    prev = next;
                }
            }
            f.light(q, 6.0, blue * 6.0);
        }
    }

    fn draw_shrines(&self, w: &World, f: &mut FrameData) {
        use crate::engine::frame::LocalInstance;
        use crate::engine::mesh::{Mat, Prim};
        use glam::{Mat4, Quat};
        for (s, state) in w.stage.shrines.iter().zip(&w.shrines) {
            if (s.y - self.camera.y).abs() > 14.0 {
                continue;
            }
            // Back from the edge so that the hunter stands in front of it, but
            // clear of the trim on the wall.
            let base = frame_at(s.theta, world_at(&w.stage.profile, s.theta, s.y, 1.0));
            let mut add =
                |prim, at: Vec3, scale: Vec3, rot: Quat, mat, rgb: [f32; 3], glow: f32| {
                    let m = base * Mat4::from_scale_rotation_translation(scale, rot, at);
                    f.part(prim, LocalInstance::new(m, mat, rgb, glow));
                };
            let id = Quat::IDENTITY;
            let iron = [0.24, 0.24, 0.28];
            add(
                Prim::Box,
                Vec3::Y * 0.12,
                Vec3::new(2.1, 0.24, 1.0),
                id,
                Mat::Iron,
                iron,
                0.0,
            );
            add(
                Prim::Box,
                Vec3::Y * 0.34,
                Vec3::new(1.5, 0.22, 0.8),
                id,
                Mat::Brass,
                [1.0; 3],
                0.0,
            );
            add(
                Prim::Taper,
                Vec3::Y * 0.80,
                Vec3::new(0.9, 0.75, 0.7),
                id,
                Mat::Iron,
                iron,
                0.0,
            );
            for x in [-0.95, 0.95] {
                add(
                    Prim::Box,
                    Vec3::new(x, 1.3, -0.1),
                    Vec3::new(0.24, 2.6, 0.3),
                    id,
                    Mat::Iron,
                    iron,
                    0.0,
                );
                add(
                    Prim::Spire,
                    Vec3::new(x, 3.0, -0.1),
                    Vec3::new(0.3, 0.9, 0.3),
                    id,
                    Mat::Brass,
                    [1.2; 3],
                    0.0,
                );
            }
            let glow = w.stage.palette.accent2;
            let live = if state.used { 0.0 } else { 1.0 };
            let bob = (self.time * 1.8).sin() * 0.07 * live;
            let spin = Quat::from_rotation_z(self.time * 0.6 * live);
            let heart = Vec3::new(0.0, 1.75 + bob - 0.35 * (1.0 - live), 0.05);
            add(
                Prim::Gear,
                heart,
                Vec3::new(0.95, 0.95, 0.14),
                spin,
                Mat::Brass,
                [1.5; 3],
                0.0,
            );
            add(
                Prim::Sphere,
                heart,
                Vec3::splat(0.36),
                id,
                if state.used { Mat::Iron } else { Mat::Emissive },
                if state.used { iron } else { glow.to_array() },
                4.5 * live,
            );
            if !state.used {
                let p = base.transform_point3(heart);
                let pulse = 0.8 + 0.2 * (self.time * 2.4).sin();
                f.light(p + radial(s.theta) * 0.9, 8.5, glow * 4.2 * pulse);
                f.sprites.push(Sprite::new(
                    SpriteKind::Glow,
                    p,
                    1.9,
                    (glow * 0.34 * pulse).extend(0.0),
                ));
            }
        }
    }

    /// The pylon grapple would catch right now.
    fn grapple_hint(&self, w: &World) -> Option<usize> {
        use crate::game::player::{Intent, Tech};
        if !w.tech.has(Tech::Grapple) {
            return None;
        }
        w.player
            .best_anchor(&w.stage.course, &w.stage.profile, &Intent::default())
    }

    /// Horizontal screen position hint: how far the camera is behind.
    #[cfg(test)]
    fn lag(&self, w: &World) -> f32 {
        delta_theta(self.camera.theta, w.player.body.theta).abs()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cape_stays_behind_when_a_dash_pulls_up() {
        let mut cape = Cape { pts: Vec::new() };
        let (mut at, mut time) = (Vec3::ZERO, 0.0);
        for (speed, secs) in [(0.0, 0.5), (27.0, 0.16), (6.0, 0.5), (0.0, 0.5)] {
            for _ in 0..(secs * 60.0) as u32 {
                let dt = 1.0 / 60.0;
                at.x += speed * dt;
                time += dt;
                let wind = Vec3::X * (-6.0 - 1.4 * speed);
                cape.update(at, Vec3::X, 9.0, wind, time, dt);
                let ahead = cape.pts.iter().map(|p| p.0.x - at.x).fold(0.0, f32::max);
                assert!(ahead < 0.12, "{ahead:.2} m in front at {speed} m/s");
            }
        }
    }
    use crate::game::autopilot::Autopilot;
    use crate::game::stage::{expand, stage_def, tech_through};
    use crate::game::stage_view;

    /// Play a stage through the full presentation path and make sure the
    /// camera keeps up and everything stays finite.
    #[test]
    fn scene_tracks_live_play() {
        let stage = expand(4, &stage_def(4), 0);
        let (geo, view) = stage_view::build(&stage);
        assert!(geo.dynamic.len() > 5);
        let mut w = World::new(stage, tech_through(4), Default::default());
        let b = w.player.body;
        let mut s = Scene::new(view, &w.stage, b.theta, b.y);
        let mut bot = Autopilot::new(2);
        // Windows and crypts move the player in an instant; give the camera a
        // moment to swing round after them.
        let mut swing: f32 = 0.0;
        for i in 0..(20.0 / SIM_DT) as u32 {
            let input = bot.play(&w);
            w.step(&input, SIM_DT);
            if i % 2 == 0 {
                let events = std::mem::take(&mut w.events);
                let leapt = |e: &Event| {
                    matches!(
                        e.kind,
                        EventKind::Move(MoveEvent::Warp(_)) | EventKind::Swallowed
                    )
                };
                swing -= SIM_DT * 2.0;
                if w.player.crypt.is_some() || events.iter().any(leapt) {
                    swing = 0.6;
                }
                s.update(&w, &events, 1.0, SIM_DT * 2.0);
                let f = s.draw(&w, 1.0, 1.78);
                assert!(f.view_proj.is_finite());
                assert!(
                    f.sprites
                        .iter()
                        .all(|p| p.pos.iter().all(|v| v.is_finite()))
                );
                assert!(
                    f.ribbons
                        .iter()
                        .all(|r| r.pos.iter().all(|v| v.is_finite()))
                );
                // Vertical framing: half the visible height is about 7.5 m.
                if swing <= 0.0 {
                    let off = (s.camera.y - w.player.body.y).abs();
                    assert!(off < 8.5, "player left the frame by {off}");
                    let lag = s.lag(&w) * s.camera.radius;
                    assert!(lag < 9.0, "camera {lag} m behind");
                }
            }
            if w.outcome.is_some() {
                break;
            }
        }
    }
}
