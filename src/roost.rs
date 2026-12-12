//! Roost: dirt thrown up behind a spinning rear wheel.

use crate::grip;
use crate::physics::BikeSim;
use crate::track::Track;
use macroquad::prelude::*;

const MAX_PARTICLES: usize = 500;

struct Particle {
    pos: Vec2,
    vel: Vec2,
    life: f32,
    max_life: f32,
    size: f32,
    color: Color,
}

pub struct Roost {
    parts: Vec<Particle>,
    rng: u32,
    carry: f32,
}

impl Roost {
    pub fn new() -> Roost {
        Roost {
            parts: Vec::new(),
            rng: 0x9e37_79b9,
            carry: 0.0,
        }
    }

    fn rand(&mut self) -> f32 {
        // xorshift32: cheap and good enough for dirt clods
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        (x >> 8) as f32 / (1u32 << 24) as f32
    }

    /// Throw dirt for one physics tick of `dt` seconds, then move it.
    pub fn tick(&mut self, sim: &BikeSim, track: &Track, dt: f32) {
        let w = &sim.wheels[1];
        let spin = sim.wheelspin();
        if let (Some((normal, _)), true) = (w.contact, spin > 0.8) {
            let curve = grip::grip(track.surface_at(w.pos.x), w.tire);
            let [r, g, b] = curve.roost_color;
            // particles per second, growing with how hard the wheel spins
            let rate = curve.roost * ((spin - 0.8) / 5.0).min(1.0) * 220.0;
            self.carry += rate * dt;
            let fwd = vec2(normal.y, -normal.x);
            let patch = w.pos - normal * w.radius * 0.92;
            let throw = spin.min(14.0);
            while self.carry >= 1.0 {
                self.carry -= 1.0;
                if self.parts.len() >= MAX_PARTICLES {
                    continue;
                }
                let back = throw * (0.35 + 0.5 * self.rand());
                let up = 1.0 + 3.5 * self.rand() + throw * 0.15;
                let life = 0.45 + 0.7 * self.rand();
                let shade = 0.75 + 0.4 * self.rand();
                let size = 0.025 + 0.05 * self.rand();
                let jitter = (self.rand() - 0.5) * 0.15;
                self.parts.push(Particle {
                    pos: patch - fwd * 0.05 + fwd * jitter,
                    vel: -fwd * back + normal * up,
                    life,
                    max_life: life,
                    size,
                    color: Color::new(
                        (r as f32 / 255.0 * shade).min(1.0),
                        (g as f32 / 255.0 * shade).min(1.0),
                        (b as f32 / 255.0 * shade).min(1.0),
                        1.0,
                    ),
                });
            }
        } else {
            self.carry = 0.0;
        }
        for p in &mut self.parts {
            p.vel.y -= 9.81 * dt;
            p.vel *= 1.0 - 0.6 * dt;
            p.pos += p.vel * dt;
            p.life -= dt;
            let ground = track.height(p.pos.x);
            if p.pos.y < ground {
                // landed: stop and fade out quickly
                p.pos.y = ground;
                p.vel = Vec2::ZERO;
                p.life = p.life.min(0.15);
            }
        }
        self.parts.retain(|p| p.life > 0.0);
    }

    /// Draw in world coordinates (call with the race camera set).
    pub fn draw(&self) {
        for p in &self.parts {
            let mut c = p.color;
            c.a = (p.life / p.max_life * 1.6).min(1.0);
            draw_circle(p.pos.x, p.pos.y, p.size, c);
        }
    }
}
