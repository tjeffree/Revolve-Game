//! Generated set-pieces: short, self-contained stretches of route built out
//! of the tower's own architecture. Each takes a cursor at the ledge before
//! it, lays down whatever it needs, and hands back a cursor at the ledge it
//! ends on. Whether a layout can really be climbed is settled afterwards by
//! the bot.

use crate::game::features::{Builder, Drum};
use crate::game::platforms::{Anchor, Look, Platform, PlatformKind, Sweep};
use crate::game::props::{Prop, PropKind};
use crate::game::stage::{EnemyKind, EnemySpawn, LEDGE_THICKNESS};
use crate::math::cylindrical::{CylAabb, wrap_theta};
use crate::math::rng::Rng;
use serde::Deserialize;
use std::f32::consts::{PI, TAU};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum PieceKind {
    /// Bricks sliding out of the wall in a climbing ripple.
    Bricks,
    /// Flying buttress to run up.
    Buttress,
    /// Buttress to race down, then a leap no standing jump could make.
    Chute,
    /// Weathered gargoyle: a perch barely wider than your boots.
    Perch,
    /// Cracked gargoyle that shears off.
    Cracked,
    /// Counterweighted beam that throws a hard landing upward.
    Seesaw,
    /// Boiler hatch.
    Hatch,
    /// Slag buckets on an endless chain.
    Buckets,
    /// Teeth of great upright gears, handing you from one to the next.
    Wheel,
    /// Hanging chains over open air.
    Chains,
    /// Two bands of the tower turning against each other.
    Drum,
    /// Stained-glass portal.
    Window,
    /// Crypt door through to the far face of the tower.
    Crypt,
    /// Slewing gantry crane.
    Crane,
    /// Capacitor pylons up a bare shaft.
    Pylons,
    /// Orbiting arm that whips you round the back of the tower.
    Astrolabe,
    /// Column of steam between louvres.
    Plume,
    /// One broad ledge and a lot of sky: room to breathe.
    Vista,
    /// A ledge far out of reach, until the tower is turned to bring it round.
    Turnkey,
}

/// Optional extras hung around an ordinary ledge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum Extra {
    /// A bell whose ring stills the machinery round about.
    Bell,
    /// A gargoyle asleep on the wall.
    Roost,
    /// Cracked facade hiding a shortcut.
    Facade,
    /// Hull repair, off the beaten track.
    Ember,
    /// A cracked slab over an alcove with an ember inside.
    Alcove,
}

/// The last ledge placed: centre angle, height and half width in metres.
#[derive(Debug, Clone, Copy)]
pub struct Cursor {
    pub theta: f32,
    pub y: f32,
    pub half: f32,
}

/// Room to stand between a piece's last ledge and the floor above.
const HEADROOM: f32 = 2.0;

struct Site<'a, 'b> {
    b: &'a mut Builder<'b>,
    dir: f32,
    r: f32,
}

impl Site<'_, '_> {
    /// Angle `m` metres further along the route than `theta`.
    fn along(&self, theta: f32, m: f32) -> f32 {
        wrap_theta(theta + self.dir * m / self.r)
    }

    fn ledge(&self, theta: f32, y: f32, width: f32) -> CylAabb {
        CylAabb::new(theta, width * 0.5 / self.r, y - LEDGE_THICKNESS, y)
    }

    /// A plain ledge as the next route step; returns the cursor on it.
    fn land(&mut self, theta: f32, y: f32, width: f32) -> Cursor {
        let box_ = self.ledge(theta, y, width);
        self.b.step(Platform::new(PlatformKind::Static, box_));
        Cursor {
            theta,
            y,
            half: width * 0.5,
        }
    }
}

impl PieceKind {
    /// Most a piece can climb, so the generator knows whether it fits.
    fn height(self) -> f32 {
        match self {
            Self::Bricks => 7.2,
            Self::Buttress => 5.6,
            Self::Chute => 2.6,
            Self::Perch | Self::Cracked => 3.2,
            Self::Seesaw => 7.0,
            Self::Hatch => 9.8,
            Self::Buckets => 6.4,
            Self::Wheel => 6.4,
            Self::Chains => 3.2,
            Self::Drum => 7.6,
            Self::Window => 8.4,
            Self::Crypt => 4.6,
            Self::Crane => 3.4,
            Self::Pylons => 11.6,
            Self::Astrolabe => 3.6,
            Self::Plume => 6.8,
            Self::Vista => 2.6,
            Self::Turnkey => 2.8,
        }
    }

    /// Whether the way on is in plain sight from a floor beneath it. The rest
    /// need a ledge of their own to start from.
    fn suits_a_floor(self) -> bool {
        matches!(
            self,
            Self::Bricks | Self::Buttress | Self::Perch | Self::Cracked | Self::Vista | Self::Crypt
        )
    }

    /// Whether it may have to be waited for.
    fn takes_patience(self) -> bool {
        matches!(
            self,
            Self::Bricks
                | Self::Buckets
                | Self::Wheel
                | Self::Drum
                | Self::Crane
                | Self::Astrolabe
                | Self::Plume
                | Self::Turnkey
        )
    }

    /// `room` is the height left below the next floor. `hurried` means the
    /// ledge before it will not hold for long, so nothing that needs waiting
    /// for may follow.
    pub fn fits(self, room: f32, on_floor: bool, hurried: bool) -> bool {
        room > self.height() + HEADROOM
            && (!on_floor || self.suits_a_floor())
            && !(hurried && self.takes_patience())
    }

    /// Build it. `gap` and `rise` are this step's rolled jump, already within
    /// what the stratum's moves allow.
    pub fn build(
        self,
        b: &mut Builder,
        c: Cursor,
        dir: f32,
        (gap, rise): (f32, f32),
        rng: &mut Rng,
    ) -> Cursor {
        let r = b.r(c.y + 2.0);
        let mut s = Site { b, dir, r };
        match self {
            Self::Bricks => {
                let (period, duty) = (rng.range(4.4, 5.4), 0.75);
                let base = rng.unit();
                let mut at = c;
                for i in 0..3 {
                    let (w, gap) = (rng.range(2.2, 2.7), gap.min(rng.range(0.8, 1.5)));
                    let y = at.y + rng.range(1.8, 2.3);
                    let theta = s.along(at.theta, at.half + gap + w * 0.5);
                    // Each brick follows the one below: the ripple climbs. It
                    // lags by a little more than a hop takes, so whoever keeps
                    // up gains time on every step.
                    let kind = PlatformKind::Piston {
                        period,
                        duty,
                        offset: base - 0.85 / period * i as f32,
                    };
                    let home = s.ledge(theta, y, w);
                    s.b.step(Platform::new(kind, home));
                    at = Cursor {
                        theta,
                        y,
                        half: w * 0.5,
                    };
                }
                at
            }
            Self::Buttress => {
                let run = rng.range(7.5, 10.5);
                let climb = (run * rng.range(0.34, 0.46)).min(4.4);
                let y0 = c.y + rng.range(0.3, 1.2);
                let t0 = s.along(c.theta, c.half + rng.range(0.4, 1.3));
                let t1 = s.along(t0, run);
                let y1 = y0 + climb;
                let ramp = Platform::ramp((t0, y0), (t1, y1), LEDGE_THICKNESS, 5.0);
                s.b.step(ramp);
                Cursor {
                    theta: s.along(t1, -0.6),
                    y: y1,
                    half: 0.6,
                }
            }
            Self::Chute => {
                let run = rng.range(9.5, 11.5);
                let drop = run * rng.range(0.27, 0.32);
                let y0 = c.y + rng.range(1.5, 2.2);
                let t0 = s.along(c.theta, c.half + rng.range(0.6, 1.4));
                let t1 = s.along(t0, run);
                let y1 = y0 - drop;
                s.b.step(Platform::ramp((t0, y0), (t1, y1), LEDGE_THICKNESS, 7.0));
                let w = rng.range(4.6, 5.6);
                let theta = s.along(t1, rng.range(6.0, 7.0) + w * 0.5);
                s.land(theta, y1 + rng.range(0.8, 1.6), w)
            }
            Self::Perch | Self::Cracked => {
                let (kind, w) = if self == Self::Perch {
                    (PlatformKind::Static, 1.5)
                } else {
                    (PlatformKind::Fall, 1.8)
                };
                let y = c.y + rise.min(3.0);
                let theta = s.along(c.theta, c.half + gap * 0.85 + w * 0.5);
                let home = s.ledge(theta, y, w);
                s.b.step(Platform::new(kind, home).looking(Look::Gargoyle));
                if self == Self::Cracked && rng.chance(0.4) {
                    // Something to ride it down for.
                    let at = s.along(theta, 0.4);
                    s.b.prop(Prop::new(PropKind::Ember, at, y - 5.0));
                }
                Cursor {
                    theta,
                    y,
                    half: w * 0.5,
                }
            }
            Self::Seesaw => {
                let w = rng.range(6.0, 7.0);
                let y = c.y + rng.range(1.2, 1.9);
                let theta = s.along(c.theta, c.half + rng.range(0.8, 1.6) + w * 0.5);
                let kind = PlatformKind::Tilt {
                    max: 0.85,
                    sprung: true,
                };
                let home = CylAabb::new(theta, w * 0.5 / s.r, y - 0.4, y);
                s.b.step(Platform::new(kind, home));
                let to = s.along(theta, w * 0.5 + rng.range(0.8, 1.8) + 2.2);
                s.land(to, y + rng.range(4.4, 5.0), 4.4)
            }
            Self::Hatch => {
                let w = 2.8;
                let y = c.y + rise.min(2.2);
                let theta = s.along(c.theta, c.half + gap.min(2.4) + w * 0.5);
                let up = rng.range(6.0, 7.2);
                let kind = PlatformKind::Hatch {
                    launch: (s.dir * 3.0, (80.0 * (up + 1.4)).sqrt()),
                    charge: 0.55,
                };
                let home = s.ledge(theta, y, w);
                s.b.step(Platform::new(kind, home));
                let to = s.along(theta, w * 0.5 + rng.range(1.6, 2.6) + 2.0);
                s.land(to, y + up, 4.0)
            }
            Self::Buckets => {
                let hub = s.along(c.theta, c.half + 1.4 + 1.3 + 1.0);
                let period = rng.range(6.2, 7.6) * rng.sign();
                let y = c.y + 3.5;
                s.b.hoist((hub, y), (1.3, 3.0), 2, period, 2.0, false, true);
                let to = s.along(hub, 1.3 + 1.0 + rng.range(1.0, 1.8) + 2.0);
                s.land(to, c.y + rng.range(5.4, 6.0), 4.0)
            }
            Self::Wheel => {
                let radius = 3.0;
                let hub = s.along(c.theta, c.half + 1.6 + radius);
                // The near side climbs, so it scoops you up and over.
                let period = -s.dir * rng.range(7.5, 9.5);
                let size = (radius, radius);
                s.b.hoist((hub, c.y + 3.3), size, 5, period, 1.7, true, true);
                let mut end = hub;
                if rng.chance(0.4) {
                    // Its neighbour meshes, and so turns the other way.
                    end = s.along(hub, radius * 2.0 + 1.0);
                    s.b.hoist((end, c.y + 3.3), size, 5, -period, 1.7, true, true);
                }
                let to = s.along(end, radius + rng.range(1.6, 2.4) + 2.0);
                s.land(to, c.y + rng.range(4.6, 5.8), 4.0)
            }
            Self::Chains => {
                let first = c.half + rng.range(3.4, 3.9);
                let spacing = rng.range(3.7, 4.3);
                let n = 2 + rng.chance(0.4) as u32;
                let t = s.along(c.theta, first);
                let top = c.y + 7.6;
                s.b.chains((t, top), n, spacing * s.dir, 6.0);
                let past = first + spacing * (n - 1) as f32 + rng.range(3.4, 4.0);
                let to = s.along(c.theta, past + 2.2);
                s.land(to, c.y + rng.range(1.6, 3.0), 4.4)
            }
            Self::Drum => {
                let speed = rng.range(1.3, 2.0) / s.r * rng.sign();
                let mut y = c.y;
                for k in 0..2 {
                    let omega = if k == 0 { speed } else { -speed };
                    let below = y;
                    y += rng.range(2.1, 2.6);
                    let n = ((TAU * s.r) / 8.6).round().max(3.0) as u32;
                    let turn = rng.range(0.0, TAU);
                    for i in 0..n {
                        let theta = turn + TAU * i as f32 / n as f32;
                        let home = s.ledge(theta, y, 4.4);
                        s.b.put(
                            Platform::new(PlatformKind::Static, home).spinning(omega),
                            true,
                        );
                    }
                    s.b.route += 1;
                    s.b.drums.push(Drum {
                        y0: below + 0.9,
                        y1: y + 0.7,
                        omega,
                    });
                }
                s.land(c.theta, y + rng.range(2.0, 2.4), 4.6)
            }
            Self::Window => {
                let enter = (s.along(c.theta, c.half + 2.0), c.y + 1.4);
                let exit = (
                    s.along(enter.0, rng.range(8.0, 11.0)),
                    c.y + rng.range(6.4, 7.6),
                );
                s.b.windows(enter, exit, 5.0);
                let to = s.along(exit.0, rng.range(4.6, 6.0) + 2.0);
                s.land(to, exit.1 + rng.range(-0.4, 0.4), 4.6)
            }
            Self::Crypt => {
                let w = 4.6;
                let near = s.along(c.theta, c.half + gap.min(2.6) + w * 0.5);
                let a = s.land(near, c.y + rise.min(2.4), w);
                // Straight through the middle to the opposite face.
                let far = wrap_theta(near + PI);
                let z = s.land(far, a.y + rng.range(0.6, 1.6), w);
                s.b.crypt((a.theta, a.y), (z.theta, z.y));
                z
            }
            Self::Crane => {
                let hub = s.along(c.theta, c.half + 7.6);
                let sweep = Sweep::Crane {
                    amp: 5.7 / s.r,
                    period: rng.range(5.4, 6.8),
                    phase: rng.range(0.0, TAU),
                };
                s.b.anchors.push(Anchor::moving(hub, c.y + 8.6, sweep));
                let w = 4.8;
                let to = s.along(c.theta, c.half + rng.range(12.0, 13.6) + w * 0.5);
                s.land(to, c.y + rng.range(1.6, 3.0), w)
            }
            Self::Pylons => {
                let mut x = c.half + 1.4;
                let mut y = c.y + 1.2;
                for k in 0..3 {
                    y += rng.range(3.1, 3.5);
                    x += if k % 2 == 0 { 0.5 } else { -0.7 };
                    let theta = s.along(c.theta, x);
                    s.b.prop(Prop::new(PropKind::Pylon, theta, y));
                }
                let to = s.along(c.theta, x + 1.8 + 2.0);
                s.land(to, y + rng.range(0.2, 0.9), 4.2)
            }
            Self::Astrolabe => {
                let speed = s.dir * rng.range(0.80, 1.0);
                let sweep = Sweep::Astrolabe { speed };
                // Two arms on one ring, so there is never long to wait.
                let at = rng.range(0.0, TAU);
                for arm in [at, at + PI] {
                    s.b.anchors.push(Anchor::moving(arm, c.y + 8.4, sweep));
                }
                let far = wrap_theta(c.theta + s.dir * rng.range(2.3, 2.9));
                s.land(far, c.y + rng.range(1.8, 3.2), 5.4)
            }
            Self::Plume => {
                let half = 1.15;
                let at = s.along(c.theta, c.half + 1.5 + half);
                let kind = PropKind::Plume {
                    half,
                    h: 7.0,
                    lean: -s.dir * 6.0,
                    period: rng.range(4.4, 5.6),
                };
                s.b.prop(Prop::new(kind, at, c.y - 0.6));
                let to = s.along(at, half + rng.range(1.0, 1.8) + 2.0);
                s.land(to, c.y + rng.range(5.4, 6.2), 4.0)
            }
            Self::Turnkey => {
                let w = 4.6;
                let sign = s.along(c.theta, c.half * 0.3);
                // The ledge ahead comes to you if the wall goes the other way.
                let key = PropKind::Keyway { push: -s.dir };
                s.b.prop(Prop::new(key, sign, c.y + 3.3));
                let theta = s.along(c.theta, c.half + rng.range(13.0, 17.0) + w * 0.5);
                s.land(theta, c.y + rise.min(2.4), w)
            }
            Self::Vista => {
                let w = 7.4;
                let theta = s.along(c.theta, c.half + gap * 0.8 + w * 0.5);
                let end = s.land(theta, c.y + rise.min(2.4), w);
                for k in [-1.0, 1.0] {
                    let t = s.along(theta, k * 2.6);
                    s.b.torches.push((t, end.y + 2.4));
                }
                end
            }
        }
    }
}

impl Extra {
    /// Hang it around the ledge at `c`. `up` is the clear height above.
    pub fn hang(self, b: &mut Builder, c: Cursor, up: f32, rng: &mut Rng) {
        let r = b.r(c.y);
        let side = rng.sign();
        let at = |m: f32| wrap_theta(c.theta + m / r);
        match self {
            Extra::Bell if up > 5.0 => {
                let kind = PropKind::Bell {
                    arc: rng.range(PI, TAU),
                    freeze: 4.0,
                };
                b.prop(Prop::new(kind, at(side * (c.half * 0.5 + 0.4)), c.y + 3.1));
            }
            Extra::Roost => b.spawns.push(EnemySpawn {
                kind: EnemyKind::Gargoyle,
                theta: at(side * (c.half + 2.0)),
                y: c.y + rng.range(2.4, 3.6),
                asleep: Some(6.5),
            }),
            Extra::Facade if up > 9.5 && c.half > 1.7 => {
                b.facade(at(side * 0.6), c.y + 0.1, 1.7, 7.0, 5);
                b.prop(Prop::new(PropKind::Ember, at(side * 0.6), c.y + 9.4));
            }
            Extra::Ember => {
                b.prop(Prop::new(
                    PropKind::Ember,
                    at(side * (c.half + 3.0)),
                    c.y + rng.range(1.6, 2.8),
                ));
            }
            Extra::Alcove if c.half > 1.7 => {
                // A shelf below the slab keeps the fall from being a mistake.
                let t = at(side * (c.half + 1.7));
                let slab = b.slab(t, c.y, 2.4);
                b.put(Platform::new(PlatformKind::Slab, slab), false);
                let shelf = b.slab(t, c.y - 2.9, 2.4);
                b.put(Platform::new(PlatformKind::Static, shelf), false);
                b.prop(Prop::new(PropKind::Ember, t, c.y - 2.0));
            }
            _ => {}
        }
    }
}
