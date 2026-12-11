//! Tire grip: how much the ground can push on a tire before it slips.
//!
//! Grip depends on both the surface the wheel rolls on and the tire fitted.
//! Each pair has a grip curve: friction rises to a peak at a small amount of
//! slip, then falls toward a lower "sliding" value as the wheel spins (or
//! locks) harder. That falling tail is what makes a pinned throttle spin the
//! rear wheel and lose drive, while a rider who feathers the throttle just
//! under the peak gets more forward push.
//!
//! Only dirt and a knobby motocross tire exist for now. To add more, add an
//! enum value and a row in [`grip`].

/// What the ground is made of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Surface {
    #[default]
    Dirt,
}

/// The tire fitted to a wheel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tire {
    /// Typical knobby motocross tire.
    #[default]
    Knobby,
}

/// A grip curve for one surface and tire pair.
#[derive(Clone, Copy, Debug)]
pub struct GripCurve {
    /// Friction coefficient at the best amount of slip.
    pub mu_peak: f32,
    /// Slip ratio up to which the tire keeps peak grip.
    pub slip_peak: f32,
    /// Friction coefficient when the wheel is spinning (or sliding) freely.
    pub mu_slide: f32,
    /// How quickly grip falls from peak to sliding as slip grows.
    pub falloff: f32,
    /// How much loose material a spinning wheel throws up (0 = none).
    pub roost: f32,
    /// Color of the thrown material (sRGB 0..255).
    pub roost_color: [u8; 3],
}

/// Below this ground speed (m/s), slip is measured against this speed
/// instead, so a wheel spinning from a standstill counts as slipping.
pub const SLIP_SPEED_FLOOR: f32 = 1.5;

pub fn grip(surface: Surface, tire: Tire) -> GripCurve {
    match (surface, tire) {
        // Hard-packed dirt with a fresh knobby: strong peak grip, but once
        // the knobs break loose they plough and the tire roosts.
        (Surface::Dirt, Tire::Knobby) => GripCurve {
            mu_peak: 1.2,
            slip_peak: 0.15,
            mu_slide: 0.65,
            falloff: 0.3,
            roost: 1.0,
            roost_color: [150, 100, 60],
        },
    }
}

impl GripCurve {
    /// Friction coefficient at a slip ratio (0 = rolling, 1 = spinning in place).
    pub fn mu(&self, slip_ratio: f32) -> f32 {
        let s = slip_ratio.abs();
        if s <= self.slip_peak {
            self.mu_peak
        } else {
            let k = (-(s - self.slip_peak) / self.falloff.max(1e-3)).exp();
            self.mu_slide + (self.mu_peak - self.mu_slide) * k
        }
    }
}

/// Slip ratio of a wheel: contact patch slip speed over the larger of the
/// ground speed and the wheel's surface speed.
pub fn slip_ratio(slip_speed: f32, ground_speed: f32, wheel_surface_speed: f32) -> f32 {
    let base = ground_speed
        .abs()
        .max(wheel_surface_speed.abs())
        .max(SLIP_SPEED_FLOOR);
    (slip_speed.abs() / base).min(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dirt_knobby_curve_peaks_then_falls() {
        let g = grip(Surface::Dirt, Tire::Knobby);
        assert_eq!(g.mu(0.0), g.mu_peak);
        assert_eq!(g.mu(g.slip_peak), g.mu_peak);
        assert!(g.mu(0.4) < g.mu_peak);
        assert!(g.mu(1.0) < g.mu(0.4));
        assert!(g.mu(1.0) >= g.mu_slide);
    }

    #[test]
    fn standstill_spin_is_full_slip() {
        assert_eq!(slip_ratio(5.0, 0.0, 5.0), 1.0);
        assert!(slip_ratio(0.2, 0.0, 0.2) < 0.2);
        assert!(slip_ratio(1.0, 20.0, 21.0) < 0.06);
    }
}
