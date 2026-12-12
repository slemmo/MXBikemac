//! World drawing: sky, scenery, terrain and bikes. World units are meters, y up.

use crate::bike::BikeSetup;
use crate::physics::{rider_points, rot, BikeSim, HEAD_RADIUS};
use crate::storage::{Ghost, Rider};
use crate::track::Track;
use crate::ui::pal;
use macroquad::color::hsl_to_rgb;
use macroquad::prelude::*;

#[derive(Clone, Copy)]
pub struct View {
    pub center: Vec2,
    /// Visible width in meters.
    pub width: f32,
}

impl View {
    pub fn height(&self) -> f32 {
        self.width * screen_height() / screen_width().max(1.0)
    }
    pub fn camera(&self) -> Camera2D {
        Camera2D {
            target: self.center,
            zoom: vec2(2.0 / self.width, -2.0 / self.height()),
            ..Default::default()
        }
    }
    pub fn min(&self) -> Vec2 {
        self.center - vec2(self.width, self.height()) * 0.5
    }
    pub fn max(&self) -> Vec2 {
        self.center + vec2(self.width, self.height()) * 0.5
    }
    pub fn to_world(&self, screen: Vec2) -> Vec2 {
        self.camera().screen_to_world(screen)
    }
    pub fn to_screen(&self, world: Vec2) -> Vec2 {
        self.camera().world_to_screen(world)
    }
}

fn lerp_color(a: Color, b: Color, t: f32) -> Color {
    Color::new(
        a.r + (b.r - a.r) * t,
        a.g + (b.g - a.g) * t,
        a.b + (b.b - a.b) * t,
        a.a + (b.a - a.a) * t,
    )
}

fn with_alpha(c: Color, a: f32) -> Color {
    Color::new(c.r, c.g, c.b, c.a * a)
}

/// Sky gradient and parallax hills, drawn in screen space.
pub fn draw_backdrop(view: &View) {
    let sw = screen_width();
    let sh = screen_height();
    let top = pal::rgb(64, 148, 196);
    let bottom = pal::rgb(250, 206, 160);
    let bands = 32;
    for i in 0..bands {
        let t = i as f32 / bands as f32;
        draw_rectangle(
            0.0,
            sh * t,
            sw,
            sh / bands as f32 + 1.0,
            lerp_color(top, bottom, t),
        );
    }
    // sun
    draw_circle(
        sw * 0.78,
        sh * 0.26,
        sh * 0.07,
        pal::rgba(255, 240, 200, 200),
    );
    let ppm = sw / view.width; // pixels per meter
    let layers = [
        (0.08f32, 0.55f32, 0.20f32, pal::rgb(150, 160, 190)),
        (0.2, 0.66, 0.16, pal::rgb(110, 132, 150)),
        (0.4, 0.78, 0.12, pal::rgb(82, 112, 102)),
    ];
    for (k, (par, base, amp, col)) in layers.iter().enumerate() {
        let step = 6.0;
        let mut x = 0.0;
        let vy = (view.center.y * ppm * par * 0.25).clamp(-sh * 0.2, sh * 0.2);
        while x < sw + step {
            let wx = (view.center.x * ppm * par + x) / (sh * 0.9);
            let n = (wx * 1.3 + k as f32 * 7.0).sin() * 0.5
                + (wx * 3.1 + k as f32 * 3.0).sin() * 0.25
                + (wx * 7.7 + k as f32).sin() * 0.1;
            let y = sh * (base - amp * (0.5 + 0.5 * n)) + vy;
            draw_rectangle(x, y, step + 0.5, sh - y + 2.0, *col);
            x += step;
        }
    }
}

const DIRT_TOP: Color = pal::rgb(176, 120, 72);
const DIRT: Color = pal::rgb(122, 78, 46);
const DIRT_DEEP: Color = pal::rgb(84, 52, 32);
const EDGE: Color = pal::rgb(214, 168, 112);

pub fn draw_terrain(track: &Track, view: &View) {
    let lo = view.min();
    let hi = view.max();
    let sp = track.spacing;
    let i0 = (lo.x / sp).floor() as i64 - 1;
    let i1 = (hi.x / sp).ceil() as i64 + 1;
    let bottom = lo.y - 1.0;
    let step = (((view.width / 600.0) / sp).ceil() as i64).max(1);
    let mut i = i0;
    while i < i1 {
        let a = track.vertex(i);
        let b = track.vertex(i + step);
        let band = 0.45;
        let a2 = a - vec2(0.0, band);
        let b2 = b - vec2(0.0, band);
        if a2.y > bottom || b2.y > bottom {
            draw_triangle(a2, b2, vec2(b.x, bottom), DIRT);
            draw_triangle(a2, vec2(b.x, bottom), vec2(a.x, bottom), DIRT);
        }
        draw_triangle(a, b, b2, DIRT_TOP);
        draw_triangle(a, b2, a2, DIRT_TOP);
        // deeper strata stripe
        let d1 = a - vec2(0.0, 2.2);
        let d2 = b - vec2(0.0, 2.2);
        if d1.y > bottom {
            draw_triangle(d1, d2, vec2(b.x, bottom), DIRT_DEEP);
            draw_triangle(d1, vec2(b.x, bottom), vec2(a.x, bottom), DIRT_DEEP);
        }
        draw_line(a.x, a.y, b.x, b.y, (view.width / 400.0).max(0.07), EDGE);
        i += step;
    }
    // small rocks/pebbles for texture (deterministic by index)
    if view.width < 80.0 {
        let mut j = (lo.x / 2.0).floor() as i64;
        while (j as f32) * 2.0 < hi.x {
            let hsh = (j.wrapping_mul(2654435761) as u64 >> 7) as u32;
            let x = j as f32 * 2.0 + (hsh % 100) as f32 / 60.0;
            let depth = 0.6 + (hsh % 37) as f32 / 12.0;
            let y = track.height(x) - depth;
            draw_circle(
                x,
                y,
                0.06 + (hsh % 5) as f32 * 0.02,
                pal::rgba(60, 38, 24, 160),
            );
            j += 1;
        }
    }
}

/// Start/finish gates and distance posts.
pub fn draw_track_markers(track: &Track, view: &View) {
    let lo = view.min();
    let hi = view.max();
    let mut lines: Vec<(f32, bool)> = Vec::new();
    if track.looped {
        let l = track.length();
        let k0 = (lo.x / l).floor() as i64;
        let k1 = (hi.x / l).ceil() as i64;
        for k in k0..=k1 {
            lines.push((k as f32 * l, true));
        }
    } else {
        lines.push((0.0, false));
        lines.push((track.finish_x(), true));
    }
    for (x, checkered) in lines {
        if x < lo.x - 5.0 || x > hi.x + 5.0 {
            continue;
        }
        let g = track.height(x);
        let h = 3.4;
        draw_line(x - 2.2, g, x - 2.2, g + h, 0.12, pal::rgb(220, 220, 225));
        draw_line(x + 2.2, g, x + 2.2, g + h, 0.12, pal::rgb(220, 220, 225));
        let cells = 12;
        let cw = 4.4 / cells as f32;
        for c in 0..cells {
            for r in 0..2 {
                let dark = (c + r) % 2 == 0;
                let col = if !checkered {
                    if dark {
                        pal::ACCENT
                    } else {
                        pal::rgb(250, 250, 250)
                    }
                } else if dark {
                    pal::rgb(20, 20, 20)
                } else {
                    pal::rgb(250, 250, 250)
                };
                draw_rectangle(
                    x - 2.2 + c as f32 * cw,
                    g + h - 0.25 * (r + 1) as f32,
                    cw,
                    0.25,
                    col,
                );
            }
        }
    }
    // distance posts every 50 m
    let mut m = (lo.x / 50.0).floor() * 50.0;
    while m < hi.x {
        let along = if track.looped {
            m.rem_euclid(track.length())
        } else {
            m
        };
        if along > 1.0 && (!track.looped || track.length() - along > 10.0) {
            let g = track.height(m);
            draw_line(m, g, m, g + 1.0, 0.06, pal::rgb(240, 240, 240));
            draw_rectangle(m, g + 0.7, 0.35, 0.25, pal::TEAL);
        }
        m += 50.0;
    }
}

/// Everything needed to draw a bike.
#[derive(Clone)]
pub struct Pose {
    pub pos: Vec2,
    pub angle: f32,
    pub wheels: [Vec2; 2],
    pub wheel_angle: [f32; 2],
    pub radii: [f32; 2],
    pub rider_on: bool,
    pub rider: Option<(Vec2, f32)>,
    /// Rider lean, -1 back .. 1 forward.
    pub lean: f32,
}

impl Pose {
    pub fn from_sim(sim: &BikeSim) -> Pose {
        Pose {
            pos: sim.frame.pos,
            angle: sim.frame.angle,
            wheels: [sim.wheels[0].pos, sim.wheels[1].pos],
            wheel_angle: [sim.wheels[0].angle, sim.wheels[1].angle],
            radii: [sim.wheels[0].radius, sim.wheels[1].radius],
            rider_on: !sim.crashed,
            rider: sim.rider.as_ref().map(|r| (r.pos, r.angle)),
            lean: sim.lean,
        }
    }

    /// Blend between two physics states so motion is smooth at any frame rate.
    pub fn lerp(&self, b: &Pose, t: f32) -> Pose {
        let t = t.clamp(0.0, 1.0);
        let la = |x: f32, y: f32| {
            let mut d = y - x;
            if d > std::f32::consts::PI {
                d -= std::f32::consts::TAU;
            } else if d < -std::f32::consts::PI {
                d += std::f32::consts::TAU;
            }
            x + d * t
        };
        Pose {
            pos: self.pos.lerp(b.pos, t),
            angle: la(self.angle, b.angle),
            wheels: [
                self.wheels[0].lerp(b.wheels[0], t),
                self.wheels[1].lerp(b.wheels[1], t),
            ],
            wheel_angle: [
                self.wheel_angle[0] + (b.wheel_angle[0] - self.wheel_angle[0]) * t,
                self.wheel_angle[1] + (b.wheel_angle[1] - self.wheel_angle[1]) * t,
            ],
            radii: b.radii,
            rider_on: b.rider_on,
            lean: self.lean + (b.lean - self.lean) * t,
            rider: match (self.rider, b.rider) {
                (Some((pa, aa)), Some((pb, ab))) => Some((pa.lerp(pb, t), la(aa, ab))),
                (_, r) => r,
            },
        }
    }

    pub fn from_ghost(g: &Ghost, t: f32) -> Option<Pose> {
        if g.frames.is_empty() {
            return None;
        }
        let f = t * crate::storage::GHOST_HZ;
        let i = (f.floor() as usize).min(g.frames.len() - 1);
        let j = (i + 1).min(g.frames.len() - 1);
        let u = (f - i as f32).clamp(0.0, 1.0);
        let a = &g.frames[i];
        let b = &g.frames[j];
        let l = |k: usize| a[k] + (b[k] - a[k]) * u;
        let mut da = b[2] - a[2];
        if da > std::f32::consts::PI {
            da -= std::f32::consts::TAU;
        } else if da < -std::f32::consts::PI {
            da += std::f32::consts::TAU;
        }
        Some(Pose {
            pos: vec2(l(0), l(1)),
            angle: a[2] + da * u,
            wheels: [vec2(l(3), l(4)), vec2(l(5), l(6))],
            wheel_angle: [a[7], a[7]],
            radii: g.radii,
            rider_on: true,
            lean: 0.0,
            rider: None,
        })
    }
}

pub struct BikeStyle {
    pub body: Color,
    pub jersey: Color,
    pub helmet: Color,
    pub alpha: f32,
}

impl BikeStyle {
    pub fn new(setup: &BikeSetup, rider: &Rider) -> BikeStyle {
        BikeStyle {
            body: hsl_to_rgb(setup.color_hue, 0.85, 0.55),
            jersey: hsl_to_rgb(rider.jersey_hue, 0.65, 0.47),
            helmet: hsl_to_rgb(rider.helmet_hue, 0.8, 0.55),
            alpha: 1.0,
        }
    }
    pub fn ghost() -> BikeStyle {
        BikeStyle {
            body: pal::rgb(140, 220, 255),
            jersey: pal::rgb(140, 220, 255),
            helmet: pal::rgb(140, 220, 255),
            alpha: 0.38,
        }
    }
}

fn poly(points: &[Vec2], c: Color) {
    for k in 1..points.len() - 1 {
        draw_triangle(points[0], points[k], points[k + 1], c);
    }
}

fn thick(a: Vec2, b: Vec2, t: f32, c: Color) {
    draw_line(a.x, a.y, b.x, b.y, t, c);
    draw_circle(a.x, a.y, t * 0.5, c);
    draw_circle(b.x, b.y, t * 0.5, c);
}

fn draw_wheel(p: Vec2, r: f32, angle: f32, alpha: f32) {
    let tire = with_alpha(pal::rgb(26, 26, 28), alpha);
    let rim = with_alpha(pal::rgb(190, 196, 206), alpha);
    let inner = with_alpha(pal::rgb(48, 54, 64), alpha * 0.9);
    draw_circle(p.x, p.y, r, tire);
    // knobs show rotation
    for k in 0..18 {
        let a = angle + k as f32 * std::f32::consts::TAU / 18.0;
        let q = p + vec2(a.cos(), a.sin()) * (r - 0.005);
        draw_circle(q.x, q.y, 0.028, tire);
    }
    draw_circle(p.x, p.y, r - 0.06, rim);
    draw_circle(p.x, p.y, r - 0.08, inner);
    for k in 0..12 {
        let a = angle + k as f32 * std::f32::consts::TAU / 12.0;
        let q = p + vec2(a.cos(), a.sin()) * (r - 0.08);
        draw_line(p.x, p.y, q.x, q.y, 0.012, rim);
    }
    draw_circle(p.x, p.y, 0.05, rim);
}

pub fn draw_bike(pose: &Pose, setup: &BikeSetup, style: &BikeStyle) {
    let a = style.alpha;
    let w = |p: Vec2| pose.pos + rot(p, pose.angle);
    let rake = setup.rake_deg.to_radians();
    let axis_f = vec2(rake.sin(), -rake.cos());
    let anchor_f = vec2(setup.front_distance, -setup.front_height);
    let fork_top = anchor_f - axis_f * 0.34;
    let bar = fork_top + vec2(-0.10, 0.08);
    let metal = with_alpha(pal::rgb(70, 76, 88), a);
    let chrome = with_alpha(pal::rgb(200, 205, 214), a);
    let body = with_alpha(style.body, a);
    let dark = with_alpha(pal::rgb(32, 34, 40), a);

    // rear wheel + swingarm + shock
    draw_wheel(pose.wheels[1], pose.radii[1], pose.wheel_angle[1], a);
    let pivot = w(vec2(-0.08, -0.12));
    thick(pivot, pose.wheels[1], 0.07, metal);
    let shock_top = w(vec2(-0.30, 0.18));
    let shock_bot = pivot + (pose.wheels[1] - pivot) * 0.45;
    thick(shock_top, shock_bot, 0.05, with_alpha(pal::ACCENT, a));

    // engine and frame
    poly(
        &[
            w(vec2(-0.25, -0.24)),
            w(vec2(0.22, -0.24)),
            w(vec2(0.30, 0.04)),
            w(vec2(-0.20, 0.08)),
        ],
        metal,
    );
    thick(
        w(fork_top + axis_f * 0.08),
        w(vec2(0.18, -0.20)),
        0.05,
        metal,
    );
    thick(
        w(fork_top + axis_f * 0.08),
        w(vec2(-0.25, 0.16)),
        0.05,
        metal,
    );
    // side panel / rear fender
    let rear_tip = vec2(-setup.rear_distance - 0.22, 0.30);
    poly(
        &[
            w(vec2(-0.15, 0.16)),
            w(rear_tip),
            w(vec2(-setup.rear_distance * 0.7, 0.18)),
            w(vec2(-0.30, 0.02)),
        ],
        body,
    );
    // tank
    poly(
        &[
            w(vec2(-0.02, 0.20)),
            w(vec2(0.42, 0.34)),
            w(vec2(0.55, 0.20)),
            w(vec2(0.12, 0.05)),
        ],
        body,
    );
    // seat
    poly(
        &[
            w(vec2(-0.72, 0.24)),
            w(vec2(-0.02, 0.27)),
            w(vec2(0.0, 0.21)),
            w(vec2(-0.70, 0.18)),
        ],
        dark,
    );

    // rider
    if pose.rider_on {
        draw_rider_on_bike(&w, bar, pose.lean, style);
    }

    // front fork + wheel + fender
    draw_wheel(pose.wheels[0], pose.radii[0], pose.wheel_angle[0], a);
    let ft = w(fork_top);
    let anchor_w = w(anchor_f);
    thick(
        ft,
        anchor_w + (pose.wheels[0] - anchor_w) * 0.2,
        0.055,
        chrome,
    );
    thick(anchor_w, pose.wheels[0], 0.075, metal);
    thick(ft, w(bar), 0.04, dark);
    let fd = pose.wheels[0] - anchor_w;
    let up = if fd.length() > 1e-4 {
        -fd.normalize()
    } else {
        rot(vec2(0.0, 1.0), pose.angle)
    };
    let side = vec2(up.y, -up.x);
    let fc = pose.wheels[0] + up * (pose.radii[0] + 0.07);
    poly(
        &[
            fc - side * 0.28 - up * 0.05,
            fc + side * 0.22 - up * 0.02,
            fc + side * 0.22 + up * 0.03,
            fc - side * 0.28,
        ],
        body,
    );
    // number plate
    poly(
        &[
            w(fork_top + vec2(0.02, -0.02)),
            w(fork_top + vec2(0.16, 0.00)),
            w(fork_top + vec2(0.14, -0.22)),
            w(fork_top + vec2(0.04, -0.24)),
        ],
        with_alpha(pal::rgb(245, 245, 240), a),
    );

    if let Some((p, ang)) = pose.rider {
        draw_rider_tumbling(p, ang, style);
    }
}

fn draw_rider_on_bike(w: &dyn Fn(Vec2) -> Vec2, bar: Vec2, lean: f32, style: &BikeStyle) {
    let (hip_p, shoulder_p, head_p) = rider_points(lean);
    let a = style.alpha;
    let jersey = with_alpha(style.jersey, a);
    let pants = with_alpha(pal::rgb(40, 44, 60), a);
    let boot = with_alpha(pal::rgb(20, 20, 24), a);
    let hip = w(hip_p);
    let knee = w(vec2(0.16, 0.12));
    let foot = w(vec2(-0.06, -0.12));
    let shoulder = w(shoulder_p);
    let hand = w(bar);
    // arms bend more when the chest is over the bars
    let elbow =
        w((shoulder_p + bar) * 0.5 + vec2(0.04 - 0.04 * lean, -0.12 - 0.04 * lean.max(0.0)));
    thick(hip, knee, 0.15, pants);
    thick(knee, foot, 0.12, pants);
    thick(foot, foot + (w(vec2(0.1, -0.12)) - foot), 0.09, boot);
    thick(hip, shoulder, 0.2, jersey);
    thick(shoulder, elbow, 0.09, jersey);
    thick(elbow, hand, 0.08, jersey);
    draw_helmet(
        w(head_p),
        (w(vec2(1.0, 0.0)) - w(Vec2::ZERO)).normalize(),
        style,
    );
}

fn draw_helmet(p: Vec2, fwd: Vec2, style: &BikeStyle) {
    let a = style.alpha;
    draw_circle(p.x, p.y, HEAD_RADIUS, with_alpha(style.helmet, a));
    let up = vec2(-fwd.y, fwd.x);
    // stripe and visor
    thick(
        p - fwd * 0.10 + up * 0.08,
        p + fwd * 0.08 + up * 0.10,
        0.04,
        with_alpha(pal::rgb(245, 245, 245), a),
    );
    let v = p + fwd * 0.08 + up * 0.01;
    thick(
        v,
        v + fwd * 0.07 - up * 0.03,
        0.06,
        with_alpha(pal::rgb(30, 40, 60), a),
    );
    thick(
        p + fwd * 0.09 + up * 0.12,
        p + fwd * 0.22 + up * 0.10,
        0.035,
        with_alpha(style.helmet, a),
    );
}

fn draw_rider_tumbling(p: Vec2, ang: f32, style: &BikeStyle) {
    let a = style.alpha;
    let w = |q: Vec2| p + rot(q, ang);
    let jersey = with_alpha(style.jersey, a);
    let pants = with_alpha(pal::rgb(40, 44, 60), a);
    let hip = w(vec2(-0.1, -0.1));
    let shoulder = w(vec2(0.0, 0.35));
    thick(hip, shoulder, 0.2, jersey);
    thick(hip, w(vec2(0.25, -0.35)), 0.14, pants);
    thick(hip, w(vec2(-0.2, -0.45)), 0.14, pants);
    thick(shoulder, w(vec2(0.35, 0.3)), 0.08, jersey);
    thick(shoulder, w(vec2(-0.3, 0.15)), 0.08, jersey);
    draw_helmet(w(vec2(0.02, 0.55)), rot(vec2(1.0, 0.0), ang), style);
}
