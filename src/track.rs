//! Track model: a height field sampled at a fixed spacing.
//!
//! Looped tracks wrap around (the end joins the start) and are raced for a
//! number of laps. Open tracks (hill climbs, drag strips) are raced once,
//! from start to the finish near the far end.

use crate::grip::Surface;
use macroquad::math::{vec2, Vec2};
use serde::{Deserialize, Serialize};

pub const DEFAULT_SPACING: f32 = 0.5;
pub const MIN_LENGTH: f32 = 100.0;
pub const MAX_LENGTH: f32 = 3000.0;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Track {
    pub name: String,
    pub description: String,
    pub laps: u32,
    /// May the rider get back on after a crash?
    pub allow_remount: bool,
    /// Looped tracks join end to start; open tracks are raced once.
    pub looped: bool,
    /// Meters between height samples.
    pub spacing: f32,
    /// Surface height in meters at each sample.
    pub heights: Vec<f32>,
}

impl Default for Track {
    fn default() -> Self {
        Track::flat("New Track", 400.0)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Contact {
    /// Unit normal pointing out of the ground, toward the circle center.
    pub normal: Vec2,
    /// How far the circle overlaps the ground.
    pub depth: f32,
}

impl Track {
    pub fn flat(name: &str, length: f32) -> Track {
        let n = (length / DEFAULT_SPACING).round().max(8.0) as usize;
        Track {
            name: name.to_string(),
            description: String::new(),
            laps: 2,
            allow_remount: true,
            looped: true,
            spacing: DEFAULT_SPACING,
            heights: vec![0.0; n],
        }
    }

    pub fn length(&self) -> f32 {
        self.spacing * self.heights.len() as f32
    }

    pub fn laps(&self) -> u32 {
        if self.looped {
            self.laps.max(1)
        } else {
            1
        }
    }

    pub fn sample(&self, i: i64) -> f32 {
        let n = self.heights.len() as i64;
        if n == 0 {
            return 0.0;
        }
        if self.looped {
            self.heights[i.rem_euclid(n) as usize]
        } else {
            self.heights[i.clamp(0, n - 1) as usize]
        }
    }

    pub fn vertex(&self, i: i64) -> Vec2 {
        vec2(i as f32 * self.spacing, self.sample(i))
    }

    pub fn height(&self, x: f32) -> f32 {
        let f = x / self.spacing;
        let i0 = f.floor();
        let t = f - i0;
        let i = i0 as i64;
        let a = self.sample(i);
        let b = self.sample(i + 1);
        a + (b - a) * t
    }

    /// Ground material at distance x. Every track is dirt for now; this is
    /// where per-section surfaces (mud, sand, rock...) would be looked up.
    pub fn surface_at(&self, _x: f32) -> Surface {
        Surface::Dirt
    }

    pub fn slope_angle(&self, x: f32) -> f32 {
        let d = 0.75;
        ((self.height(x + d) - self.height(x - d)) / (2.0 * d)).atan()
    }

    /// Depth of a point below the surface (positive means underground).
    pub fn point_depth(&self, p: Vec2) -> f32 {
        self.height(p.x) - p.y
    }

    /// Circle-vs-surface contact.
    pub fn circle_contact(&self, c: Vec2, r: f32) -> Option<Contact> {
        let i0 = ((c.x - r) / self.spacing).floor() as i64 - 1;
        let i1 = ((c.x + r) / self.spacing).ceil() as i64 + 1;
        let mut best_d = f32::MAX;
        let mut best_p = c;
        for i in i0..i1 {
            let a = self.vertex(i);
            let b = self.vertex(i + 1);
            let ab = b - a;
            let t = ((c - a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0);
            let p = a + ab * t;
            let d = c.distance(p);
            if d < best_d {
                best_d = d;
                best_p = p;
            }
        }
        let below = c.y < self.height(c.x);
        if below {
            let normal = if best_d > 1e-5 {
                (best_p - c) / best_d
            } else {
                let a = self.slope_angle(c.x);
                vec2(-a.sin(), a.cos())
            };
            Some(Contact {
                normal,
                depth: r + best_d,
            })
        } else if best_d < r {
            let normal = if best_d > 1e-5 {
                (c - best_p) / best_d
            } else {
                vec2(0.0, 1.0)
            };
            Some(Contact {
                normal,
                depth: r - best_d,
            })
        } else {
            None
        }
    }

    /// Where the bike is placed before the start.
    pub fn start_x(&self) -> f32 {
        if self.looped {
            -2.5
        } else {
            3.0
        }
    }

    /// Distance at which the race is over.
    pub fn finish_x(&self) -> f32 {
        if self.looped {
            self.length() * self.laps() as f32
        } else {
            self.length() - 5.0
        }
    }

    /// Current lap (1-based) at distance x.
    pub fn lap_at(&self, x: f32) -> u32 {
        if !self.looped {
            return 1;
        }
        ((x / self.length()).floor().max(0.0) as u32 + 1).min(self.laps())
    }

    /// Blend the last `blend_m` meters of the track so its end meets the start.
    pub fn close_loop(&mut self, blend_m: f32) {
        let n = self.heights.len();
        if n < 4 || !self.looped {
            return;
        }
        let k = ((blend_m / self.spacing) as usize).clamp(2, n - 1);
        let offset = self.heights[0] - self.heights[n - 1];
        for j in 0..k {
            let i = n - k + j;
            let t = (j + 1) as f32 / k as f32;
            let s = t * t * (3.0 - 2.0 * t);
            self.heights[i] += offset * s;
        }
    }

    /// Change overall length. New ground continues at the last height; looped
    /// tracks are then blended back into the start.
    pub fn set_length(&mut self, meters: f32) {
        let meters = meters.clamp(MIN_LENGTH, MAX_LENGTH);
        let n = (meters / self.spacing).round() as usize;
        let last = *self.heights.last().unwrap_or(&0.0);
        self.heights.resize(n, last);
        self.close_loop(15.0);
    }

    /// A key identifying this exact track layout, used for best times/ghosts.
    pub fn key(&self) -> String {
        let mut h: u64 = 0xcbf29ce484222325;
        let mut feed = |v: u32| {
            for b in v.to_le_bytes() {
                h ^= b as u64;
                h = h.wrapping_mul(0x100000001b3);
            }
        };
        feed(self.laps);
        feed(self.looped as u32);
        feed(self.spacing.to_bits());
        for v in &self.heights {
            feed(((v * 100.0).round() as i32) as u32);
        }
        format!("{}-{:016x}", sanitize(&self.name), h)
    }
}

fn is_reserved_windows_name(s: &str) -> bool {
    matches!(s, "con" | "prn" | "aux" | "nul")
        || ((s.starts_with("com") || s.starts_with("lpt"))
            && s.len() == 4
            && matches!(s.as_bytes()[3], b'1'..=b'9'))
}

pub fn sanitize(s: &str) -> String {
    let out: String = s
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    let out = out.trim_matches('_').to_string();
    if out.is_empty() {
        "untitled".into()
    } else if is_reserved_windows_name(&out) {
        // Windows can't create files called con.json, nul.json and so on.
        format!("{out}_")
    } else {
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flat_contact() {
        let t = Track::flat("t", 200.0);
        let c = t.circle_contact(vec2(10.0, 0.3), 0.35).unwrap();
        assert!((c.depth - 0.05).abs() < 1e-4);
        assert!((c.normal.y - 1.0).abs() < 1e-4);
        assert!(t.circle_contact(vec2(10.0, 0.5), 0.35).is_none());
    }

    #[test]
    fn reserved_windows_names_get_suffix() {
        assert_eq!(sanitize("CON"), "con_");
        assert_eq!(sanitize("Com1"), "com1_");
        assert_eq!(sanitize("lpt9"), "lpt9_");
        assert_eq!(sanitize("com10"), "com10");
        assert_eq!(sanitize("Console"), "console");
        assert_eq!(sanitize("My Track!"), "my_track");
    }

    #[test]
    fn close_loop_meets_start() {
        let mut t = Track::flat("t", 200.0);
        let n = t.heights.len();
        for i in 0..n {
            t.heights[i] = i as f32 * 0.01;
        }
        t.close_loop(20.0);
        assert!((t.heights[n - 1] - t.heights[0]).abs() < 1e-4);
    }
}
