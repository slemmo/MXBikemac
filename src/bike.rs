//! Bike setup: every tunable property of a bike, plus the built-in bikes.

use serde::{Deserialize, Serialize};

pub const MAX_GEARS: usize = 6;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct BikeSetup {
    pub name: String,
    /// Peak engine power, horsepower.
    pub power_hp: f32,
    /// Total brake torque at the wheels, N·m.
    pub brake: f32,
    /// Bike frame + engine mass (rider is added on top), kg.
    pub frame_mass: f32,
    pub front_wheel_mass: f32,
    pub rear_wheel_mass: f32,
    pub front_radius: f32,
    pub rear_radius: f32,
    /// Horizontal distance from the bike's center to the suspension mounts, m.
    pub front_distance: f32,
    pub rear_distance: f32,
    /// How far below the center the suspension mounts sit (bigger = taller bike), m.
    pub front_height: f32,
    pub rear_height: f32,
    /// Angle between the front suspension and vertical, degrees.
    pub rake_deg: f32,
    pub front_travel: f32,
    pub rear_travel: f32,
    /// Spring rates, N/m.
    pub front_spring: f32,
    pub rear_spring: f32,
    /// Damping, N·s/m.
    pub front_compression: f32,
    pub rear_compression: f32,
    pub front_rebound: f32,
    pub rear_rebound: f32,
    /// Gear ratios expressed as road speed per 1000 engine rpm (km/h).
    /// Higher means taller gearing: more top speed, less pull.
    pub gears: Vec<f32>,
    /// Hue of the bodywork (0..1).
    pub color_hue: f32,
}

impl Default for BikeSetup {
    fn default() -> Self {
        BikeSetup {
            name: "Trailblazer 250".into(),
            power_hp: 42.0,
            brake: 520.0,
            frame_mass: 95.0,
            front_wheel_mass: 7.0,
            rear_wheel_mass: 9.0,
            front_radius: 0.34,
            rear_radius: 0.33,
            front_distance: 0.72,
            rear_distance: 0.70,
            front_height: 0.10,
            rear_height: 0.12,
            rake_deg: 24.0,
            front_travel: 0.28,
            rear_travel: 0.30,
            front_spring: 11000.0,
            rear_spring: 13000.0,
            front_compression: 900.0,
            rear_compression: 1100.0,
            front_rebound: 1300.0,
            rear_rebound: 1500.0,
            gears: vec![3.8, 5.4, 7.2, 9.0, 10.8, 12.6],
            color_hue: 0.07,
        }
    }
}

/// Describes one tunable number so the bike builder can show a slider for it.
pub struct Param {
    pub group: &'static str,
    pub label: &'static str,
    pub unit: &'static str,
    pub min: f32,
    pub max: f32,
    pub decimals: usize,
    pub get: fn(&mut BikeSetup) -> &mut f32,
}

macro_rules! p {
    ($g:expr, $l:expr, $u:expr, $min:expr, $max:expr, $d:expr, $f:ident) => {
        Param {
            group: $g,
            label: $l,
            unit: $u,
            min: $min,
            max: $max,
            decimals: $d,
            get: |b: &mut BikeSetup| &mut b.$f,
        }
    };
}

pub fn params() -> Vec<Param> {
    vec![
        p!(
            "Power & Weight",
            "Engine power",
            "hp",
            10.0,
            1000.0,
            0,
            power_hp
        ),
        p!(
            "Power & Weight",
            "Brake power",
            "N·m",
            0.0,
            1200.0,
            0,
            brake
        ),
        p!(
            "Power & Weight",
            "Bike weight",
            "kg",
            50.0,
            180.0,
            0,
            frame_mass
        ),
        p!(
            "Power & Weight",
            "Front wheel weight",
            "kg",
            3.0,
            20.0,
            1,
            front_wheel_mass
        ),
        p!(
            "Power & Weight",
            "Rear wheel weight",
            "kg",
            3.0,
            20.0,
            1,
            rear_wheel_mass
        ),
        p!(
            "Geometry",
            "Front wheel radius",
            "m",
            0.20,
            0.60,
            2,
            front_radius
        ),
        p!(
            "Geometry",
            "Rear wheel radius",
            "m",
            0.20,
            0.60,
            2,
            rear_radius
        ),
        p!(
            "Geometry",
            "Front distance",
            "m",
            0.40,
            1.30,
            2,
            front_distance
        ),
        p!(
            "Geometry",
            "Rear distance",
            "m",
            0.40,
            1.30,
            2,
            rear_distance
        ),
        p!("Geometry", "Front height", "m", 0.00, 0.80, 2, front_height),
        p!("Geometry", "Rear height", "m", 0.00, 0.80, 2, rear_height),
        p!("Geometry", "Rake angle", "°", 0.0, 45.0, 0, rake_deg),
        p!(
            "Suspension",
            "Front travel",
            "m",
            0.05,
            0.50,
            2,
            front_travel
        ),
        p!("Suspension", "Rear travel", "m", 0.05, 0.50, 2, rear_travel),
        p!(
            "Suspension",
            "Front spring rate",
            "N/m",
            2000.0,
            60000.0,
            0,
            front_spring
        ),
        p!(
            "Suspension",
            "Rear spring rate",
            "N/m",
            2000.0,
            60000.0,
            0,
            rear_spring
        ),
        p!(
            "Suspension",
            "Front compression damping",
            "N·s/m",
            0.0,
            6000.0,
            0,
            front_compression
        ),
        p!(
            "Suspension",
            "Rear compression damping",
            "N·s/m",
            0.0,
            6000.0,
            0,
            rear_compression
        ),
        p!(
            "Suspension",
            "Front rebound damping",
            "N·s/m",
            0.0,
            6000.0,
            0,
            front_rebound
        ),
        p!(
            "Suspension",
            "Rear rebound damping",
            "N·s/m",
            0.0,
            6000.0,
            0,
            rear_rebound
        ),
    ]
}

pub const GEAR_MIN: f32 = 1.5;
pub const GEAR_MAX: f32 = 22.0;

impl BikeSetup {
    pub fn sanitized(mut self) -> Self {
        for p in params() {
            let v = (p.get)(&mut self);
            if !v.is_finite() {
                *v = p.min;
            }
            *v = v.clamp(p.min, p.max);
        }
        if self.gears.is_empty() {
            self.gears = BikeSetup::default().gears;
        }
        self.gears.truncate(MAX_GEARS);
        for g in &mut self.gears {
            *g = g.clamp(GEAR_MIN, GEAR_MAX);
        }
        self
    }

    pub fn presets() -> Vec<BikeSetup> {
        let base = BikeSetup::default();
        vec![
            base.clone(),
            BikeSetup {
                name: "Summit Goat".into(),
                power_hp: 55.0,
                frame_mass: 88.0,
                rear_distance: 0.95,
                front_distance: 0.70,
                front_height: 0.02,
                rear_height: 0.02,
                front_travel: 0.18,
                rear_travel: 0.18,
                front_spring: 16000.0,
                rear_spring: 19000.0,
                gears: vec![2.6, 3.8, 5.0, 6.4, 7.8, 9.2],
                color_hue: 0.33,
                ..base.clone()
            },
            BikeSetup {
                name: "Skyhook 450".into(),
                power_hp: 58.0,
                frame_mass: 102.0,
                front_travel: 0.42,
                rear_travel: 0.45,
                front_spring: 14000.0,
                rear_spring: 17000.0,
                front_compression: 1300.0,
                rear_compression: 1500.0,
                front_rebound: 1500.0,
                rear_rebound: 1700.0,
                gears: vec![4.0, 5.8, 7.8, 9.8, 11.8, 13.8],
                color_hue: 0.58,
                ..base.clone()
            },
            BikeSetup {
                name: "Drag Dart".into(),
                power_hp: 85.0,
                brake: 900.0,
                frame_mass: 60.0,
                front_wheel_mass: 4.0,
                rear_wheel_mass: 5.0,
                front_distance: 0.85,
                rear_distance: 1.20,
                front_height: 0.0,
                rear_height: 0.0,
                front_travel: 0.10,
                rear_travel: 0.10,
                front_spring: 30000.0,
                rear_spring: 34000.0,
                gears: vec![5.0, 7.5, 10.0, 13.0, 16.0, 19.0],
                color_hue: 0.92,
                ..base
            },
        ]
    }

    pub fn total_mass(&self, rider_mass: f32) -> f32 {
        self.frame_mass + rider_mass + self.front_wheel_mass + self.rear_wheel_mass
    }

    /// Top speed in a gear (km/h) at the rev limit.
    pub fn gear_top_speed(&self, gear: usize) -> f32 {
        self.gears.get(gear).copied().unwrap_or(0.0) * crate::physics::REDLINE_RPM / 1000.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_power_goes_to_1000_hp() {
        let p = params()
            .into_iter()
            .find(|p| p.label == "Engine power")
            .unwrap();
        assert_eq!((p.min, p.max), (10.0, 1000.0));
        let b = BikeSetup {
            power_hp: 1000.0,
            ..BikeSetup::default()
        }
        .sanitized();
        assert_eq!(b.power_hp, 1000.0);
    }
}
