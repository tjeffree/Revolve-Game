//! CPU particles. Purely cosmetic: advanced with render time and seeded
//! separately from the simulation so effects never influence gameplay.

use crate::engine::frame::{FrameData, Sprite, SpriteKind};
use crate::math::rng::Rng;
use glam::Vec3;

const MAX_PARTICLES: usize = 2600;

#[derive(Debug, Clone, Copy)]
pub struct Particle {
    pub kind: SpriteKind,
    pub pos: Vec3,
    pub vel: Vec3,
    pub life: f32,
    pub max_life: f32,
    pub size: f32,
    /// Size change per second.
    pub grow: f32,
    pub color: Vec3,
    /// 0 = additive light, 1 = opaque smoke.
    pub opacity: f32,
    pub gravity: f32,
    pub drag: f32,
}

impl Default for Particle {
    fn default() -> Self {
        Self {
            kind: SpriteKind::Glow,
            pos: Vec3::ZERO,
            vel: Vec3::ZERO,
            life: 1.0,
            max_life: 1.0,
            size: 0.1,
            grow: 0.0,
            color: Vec3::ONE,
            opacity: 0.0,
            gravity: 0.0,
            drag: 0.0,
        }
    }
}

pub struct Particles {
    list: Vec<Particle>,
    pub rng: Rng,
}

impl Default for Particles {
    fn default() -> Self {
        Self {
            list: Vec::new(),
            rng: Rng::new(0xF1E1D),
        }
    }
}

impl Particles {
    pub fn push(&mut self, mut p: Particle) {
        p.max_life = p.life.max(1e-3);
        if self.list.len() >= MAX_PARTICLES {
            // Recycle the oldest slot; bursts matter more than stale dust.
            let i = self.rng.below(self.list.len());
            self.list[i] = p;
        } else {
            self.list.push(p);
        }
    }

    pub fn dir(&mut self) -> Vec3 {
        let v = Vec3::new(
            self.rng.range(-1.0, 1.0),
            self.rng.range(-1.0, 1.0),
            self.rng.range(-1.0, 1.0),
        );
        v.normalize_or(Vec3::Y)
    }

    /// Hot streaks thrown from an impact.
    pub fn sparks(&mut self, pos: Vec3, along: Vec3, count: u32, speed: f32, color: Vec3) {
        for _ in 0..count {
            let v = (along * self.rng.range(0.3, 1.2) + self.dir() * 0.75)
                * speed
                * self.rng.range(0.35, 1.0);
            let life = self.rng.range(0.16, 0.48);
            let size = self.rng.range(0.025, 0.055);
            self.push(Particle {
                kind: SpriteKind::Spark,
                pos,
                vel: v,
                life,
                size,
                color: color * 3.4,
                gravity: 22.0,
                drag: 1.6,
                ..Default::default()
            });
        }
    }

    pub fn dust(&mut self, pos: Vec3, spread: Vec3, count: u32, color: Vec3) {
        for _ in 0..count {
            let v = spread * self.rng.range(-1.0, 1.0)
                + Vec3::Y * self.rng.range(0.2, 1.1)
                + self.dir() * 0.35;
            let life = self.rng.range(0.35, 0.8);
            let size = self.rng.range(0.12, 0.26);
            self.push(Particle {
                kind: SpriteKind::Smoke,
                pos,
                vel: v,
                life,
                size,
                grow: 0.7,
                color,
                opacity: 0.34,
                drag: 3.0,
                ..Default::default()
            });
        }
    }

    pub fn flash(&mut self, pos: Vec3, size: f32, color: Vec3, life: f32) {
        self.push(Particle {
            pos,
            size,
            life,
            grow: size * 2.0,
            color,
            ..Default::default()
        });
    }

    pub fn ring(&mut self, pos: Vec3, size: f32, grow: f32, color: Vec3, life: f32) {
        self.push(Particle {
            kind: SpriteKind::Ring,
            pos,
            size,
            grow,
            color,
            life,
            ..Default::default()
        });
    }

    pub fn update(&mut self, dt: f32) {
        self.list.retain_mut(|p| {
            p.life -= dt;
            p.vel.y -= p.gravity * dt;
            p.vel *= (-p.drag * dt).exp();
            p.pos += p.vel * dt;
            p.size = (p.size + p.grow * dt).max(0.0);
            p.life > 0.0
        });
    }

    pub fn draw(&self, out: &mut FrameData) {
        out.sprites.extend(self.list.iter().map(|p| {
            let t = (p.life / p.max_life).clamp(0.0, 1.0);
            // Smoke fades in as well as out; light just decays.
            let a = if p.opacity > 0.0 {
                (t * 1.6).min(1.0) * ((1.0 - t) * 6.0).min(1.0)
            } else {
                t * t
            };
            let k = if p.opacity > 0.0 { a * p.opacity } else { a };
            let s = Sprite::new(p.kind, p.pos, p.size, (p.color * k).extend(p.opacity * a));
            if p.kind == SpriteKind::Spark {
                s.stretched(p.vel * 0.022)
            } else {
                s
            }
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn particles_expire_and_stay_bounded() {
        let mut p = Particles::default();
        for _ in 0..400 {
            p.sparks(Vec3::ZERO, Vec3::X, 20, 8.0, Vec3::ONE);
        }
        assert!(p.list.len() <= MAX_PARTICLES);
        for _ in 0..120 {
            p.update(1.0 / 60.0);
        }
        assert!(p.list.is_empty());
    }
}
