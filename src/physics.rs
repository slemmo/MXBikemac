//! Bike physics.
//!
//! The bike is a rigid frame (bike + rider) with two wheels. Each wheel is a
//! point mass that can slide along its suspension axis (a spring with separate
//! compression and rebound damping, and hard stops at both ends of travel).
//! Wheels touch the ground through a stiff tire spring and a friction impulse
//! that limits slip. The engine spins the rear wheel and pushes back on the
//! frame, so changing the wheel's speed in the air rotates the bike
//! ("gyration"): more throttle lifts the nose, less throttle drops it.
//!
//! Tire grip follows a slip curve (see `grip.rs`): when the engine pushes the
//! rear wheel harder than the ground can take, the wheel breaks loose, spins
//! up, and the lower sliding grip gives less drive until the rider eases off.

use crate::bike::BikeSetup;
use crate::grip::{self, Tire};
use crate::track::Track;
use macroquad::math::{vec2, Vec2};
use std::f32::consts::PI;

pub const RIDER_MASS: f32 = 70.0;
pub const GRAVITY: f32 = 9.81;
pub const TICK: f32 = 1.0 / 120.0;
pub const SUBSTEPS: usize = 8;
pub const IDLE_RPM: f32 = 1600.0;
pub const LAUNCH_RPM: f32 = 5200.0;
pub const PEAK_POWER_RPM: f32 = 8800.0;
pub const REDLINE_RPM: f32 = 11500.0;

/// Tire grip in Classic physics: one friction coefficient, no slip curve.
const CLASSIC_MU: f32 = 1.15;
/// Modern physics grip multiplier on the surface/tire grip curve (user ask
/// 2026-12-12: 50% more grip than the base curve).
pub const MODERN_GRIP_SCALE: f32 = 1.5;
/// How far (m) the rider's weight moves at full lean.
const LEAN_SHIFT: f32 = 0.22;
/// How fast the rider moves between neutral and full lean (per second).
const LEAN_RATE: f32 = 5.0;
const TIRE_K: f32 = 110_000.0;
const TIRE_C: f32 = 900.0;
const BODY_K: f32 = 60_000.0;
const BODY_C: f32 = 2_500.0;
const BODY_MU: f32 = 0.6;
const ITERATIONS: usize = 8;
const BAUMGARTE: f32 = 0.15;

/// Rider points, in frame coordinates (x forward, y up).
pub const RIDER_HIP: Vec2 = Vec2::new(-0.24, 0.34);
pub const RIDER_SHOULDER: Vec2 = Vec2::new(0.02, 0.80);
pub const RIDER_HEAD: Vec2 = Vec2::new(0.12, 1.00);
pub const HEAD_RADIUS: f32 = 0.14;

/// Rider hip, shoulder and head (frame coordinates) at a lean from -1 (full
/// back) to 1 (full forward). Forward tucks the chest over the bars; back
/// pulls the body over the rear fender.
pub fn rider_points(lean: f32) -> (Vec2, Vec2, Vec2) {
    let fwd = lean.max(0.0);
    let back = (-lean).max(0.0);
    let hip = RIDER_HIP + vec2(lean * 0.10, -0.03 * fwd - 0.02 * back);
    let shoulder = RIDER_SHOULDER + vec2(lean * 0.22, -0.10 * fwd - 0.05 * back);
    let head = RIDER_HEAD + vec2(lean * 0.25, -0.12 * fwd - 0.06 * back);
    (hip, shoulder, head)
}

#[inline]
fn cross(a: Vec2, b: Vec2) -> f32 {
    a.x * b.y - a.y * b.x
}
/// w × r for a scalar angular velocity w.
#[inline]
fn wxr(w: f32, r: Vec2) -> Vec2 {
    vec2(-w * r.y, w * r.x)
}
#[inline]
pub fn rot(v: Vec2, a: f32) -> Vec2 {
    let (s, c) = a.sin_cos();
    vec2(c * v.x - s * v.y, s * v.x + c * v.y)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    Clank,
    Crash,
    Land(f32),
    Shift,
}

#[derive(Clone, Debug)]
pub struct Frame {
    pub pos: Vec2,
    pub vel: Vec2,
    pub angle: f32,
    pub omega: f32,
    pub mass: f32,
    pub inertia: f32,
}

#[derive(Clone, Debug)]
pub struct Wheel {
    pub pos: Vec2,
    pub vel: Vec2,
    /// Angular velocity, CCW positive (rolling forward is negative).
    pub spin: f32,
    pub angle: f32,
    pub mass: f32,
    pub inertia: f32,
    pub radius: f32,
    pub anchor: Vec2,
    pub axis: Vec2,
    pub travel: f32,
    pub spring: f32,
    pub compression_damping: f32,
    pub rebound_damping: f32,
    /// Ground contact this step.
    pub contact: Option<(Vec2, f32)>,
    /// 0 = fully extended, 1 = bottomed out.
    pub compression: f32,
    pub tire: Tire,
    /// Contact patch slip speed (m/s): positive when the wheel spins faster
    /// than the ground goes by (wheelspin), negative when it drags (braking).
    pub slip: f32,
    /// Slip as a ratio, 0 = rolling cleanly, 1 = spinning in place / locked.
    pub slip_ratio: f32,
}

#[derive(Clone, Debug)]
pub struct RiderBody {
    pub pos: Vec2,
    pub vel: Vec2,
    pub angle: f32,
    pub omega: f32,
}

#[derive(Clone, Debug)]
pub struct BikeSim {
    pub setup: BikeSetup,
    pub frame: Frame,
    /// 0 = front, 1 = rear.
    pub wheels: [Wheel; 2],
    /// 0 = neutral, 1..=n gears.
    pub gear: usize,
    pub auto_shift: bool,
    /// Keep the gearbox in neutral (used before the start so the automatic
    /// gearbox can't engage first gear and creep over the line).
    pub hold_neutral: bool,
    pub engine_on: bool,
    pub rpm: f32,
    pub throttle: f32,
    pub brake: f32,
    pub crashed: bool,
    pub rider: Option<RiderBody>,
    /// Modern physics (slip-based tire grip, wheelspin, rider lean). When
    /// false the bike uses Classic physics: constant grip and no lean.
    pub modern: bool,
    /// Lean the rider is asked for: -1 back, 0 neutral, 1 forward.
    pub lean_input: f32,
    /// Where the rider actually is (moves toward `lean_input`).
    pub lean: f32,
    rider_mass: f32,
    pub events: Vec<Event>,
    pub airtime: f32,
    shift_timer: f32,
    since_shift: f32,
    clank_cooldown: f32,
    peak_torque: f32,
    free_rpm: f32,
}

fn torque_shape(rpm: f32) -> f32 {
    let x = (rpm - 7200.0) / 6500.0;
    (1.0 - 0.55 * x * x).max(0.3)
}

impl BikeSim {
    pub fn new(setup: &BikeSetup, track: &Track, x: f32) -> BikeSim {
        Self::with_rider(setup, track, x, RIDER_MASS)
    }

    /// Build a bike carrying a rider of the given weight (kg).
    pub fn with_rider(setup: &BikeSetup, track: &Track, x: f32, rider_mass: f32) -> BikeSim {
        let s = setup.clone().sanitized();
        let rider_mass = rider_mass.clamp(30.0, 200.0);
        let mass = s.frame_mass + rider_mass;
        let wb = 0.5 * (s.front_distance + s.rear_distance);
        let inertia = mass * (0.11 + 0.32 * wb * wb + 0.15 * (s.front_height + s.rear_height));
        let rake = s.rake_deg.to_radians();
        let mk = |front: bool| -> Wheel {
            let (m, r, anchor, axis, travel, k, cc, cr) = if front {
                (
                    s.front_wheel_mass,
                    s.front_radius,
                    vec2(s.front_distance, -s.front_height),
                    vec2(rake.sin(), -rake.cos()),
                    s.front_travel,
                    s.front_spring,
                    s.front_compression,
                    s.front_rebound,
                )
            } else {
                (
                    s.rear_wheel_mass,
                    s.rear_radius,
                    vec2(-s.rear_distance, -s.rear_height),
                    vec2(0.0, -1.0),
                    s.rear_travel,
                    s.rear_spring,
                    s.rear_compression,
                    s.rear_rebound,
                )
            };
            Wheel {
                pos: Vec2::ZERO,
                vel: Vec2::ZERO,
                spin: 0.0,
                angle: 0.0,
                mass: m,
                inertia: 0.75 * m * r * r,
                radius: r,
                anchor,
                axis,
                travel,
                spring: k,
                compression_damping: cc,
                rebound_damping: cr,
                contact: None,
                compression: 0.0,
                tire: Tire::Knobby,
                slip: 0.0,
                slip_ratio: 0.0,
            }
        };
        let peak_torque =
            s.power_hp * 745.7 / (torque_shape(PEAK_POWER_RPM) * PEAK_POWER_RPM * 2.0 * PI / 60.0);
        let mut sim = BikeSim {
            frame: Frame {
                pos: Vec2::ZERO,
                vel: Vec2::ZERO,
                angle: 0.0,
                omega: 0.0,
                mass,
                inertia,
            },
            wheels: [mk(true), mk(false)],
            setup: s,
            gear: 1,
            auto_shift: true,
            hold_neutral: false,
            engine_on: true,
            rpm: IDLE_RPM,
            throttle: 0.0,
            brake: 0.0,
            crashed: false,
            rider: None,
            modern: true,
            lean_input: 0.0,
            lean: 0.0,
            rider_mass,
            events: Vec::new(),
            airtime: 0.0,
            shift_timer: 0.0,
            since_shift: 0.0,
            clank_cooldown: 0.0,
            peak_torque,
            free_rpm: IDLE_RPM,
        };
        sim.place(track, x);
        sim
    }

    /// Put the bike upright on the track at distance x, at rest.
    pub fn place(&mut self, track: &Track, x: f32) {
        let angle = track.slope_angle(x);
        self.frame.angle = angle;
        self.frame.vel = Vec2::ZERO;
        self.frame.omega = 0.0;
        self.frame.pos = vec2(x, 0.0);
        let mut lift = f32::MIN;
        for w in &mut self.wheels {
            let local = w.anchor + w.axis * w.travel;
            let p = rot(local, angle) + vec2(x, 0.0);
            lift = lift.max(track.height(p.x) + w.radius - p.y);
            // also make sure no part of the wheel dips into a bump
            for k in -4..=4 {
                let dx = k as f32 * w.radius / 4.0;
                let dy = (w.radius * w.radius - dx * dx).max(0.0).sqrt();
                lift = lift.max(track.height(p.x + dx) + dy - p.y);
            }
        }
        self.frame.pos.y = lift + 0.02;
        for w in &mut self.wheels {
            w.pos = self.frame.pos + rot(w.anchor + w.axis * w.travel, angle);
            w.vel = Vec2::ZERO;
            w.spin = 0.0;
            w.contact = None;
            w.slip = 0.0;
            w.slip_ratio = 0.0;
        }
        self.crashed = false;
        self.rider = None;
        self.lean = 0.0;
        self.airtime = 0.0;
        self.gear = if self.auto_shift { 1 } else { self.gear.min(1) };
    }

    pub fn num_gears(&self) -> usize {
        self.setup.gears.len()
    }

    pub fn speed_kmh(&self) -> f32 {
        self.frame.vel.length() * 3.6
    }

    pub fn shift_up(&mut self) {
        if self.gear < self.num_gears() {
            self.gear += 1;
            self.shift_timer = 0.12;
            self.since_shift = 0.0;
            self.events.push(Event::Shift);
        }
    }

    pub fn shift_down(&mut self) {
        if self.gear > 0 {
            self.gear -= 1;
            self.shift_timer = 0.12;
            self.since_shift = 0.0;
            self.events.push(Event::Shift);
        }
    }

    /// Engine-to-wheel ratio for a gear (1-based).
    fn ratio(&self, gear: usize) -> f32 {
        let kmh = self.setup.gears[gear - 1];
        (2.0 * PI / 60.0) * 1000.0 * 3.6 * self.wheels[1].radius / kmh
    }

    /// How hard the rear wheel is spinning on the ground (m/s of slip, 0 when
    /// it grips or is in the air). Used for roost particles and sound.
    pub fn wheelspin(&self) -> f32 {
        let w = &self.wheels[1];
        if self.modern && w.contact.is_some() {
            w.slip.max(0.0)
        } else {
            0.0
        }
    }

    pub fn airborne(&self) -> bool {
        self.wheels.iter().all(|w| w.contact.is_none())
    }

    /// Advance one tick (1/120 s).
    pub fn tick(&mut self, track: &Track) {
        if self.crashed {
            self.throttle = 0.0;
            self.brake = 0.4;
        }
        self.throttle = self.throttle.clamp(0.0, 1.0);
        self.brake = self.brake.clamp(0.0, 1.0);
        let lean_target = if self.modern && !self.crashed {
            self.lean_input.clamp(-1.0, 1.0)
        } else {
            0.0
        };
        self.lean += (lean_target - self.lean).clamp(-LEAN_RATE * TICK, LEAN_RATE * TICK);
        let was_air = self.airborne();
        let h = TICK / SUBSTEPS as f32;
        for _ in 0..SUBSTEPS {
            self.substep(track, h);
        }
        self.shift_timer = (self.shift_timer - TICK).max(0.0);
        self.since_shift += TICK;
        self.clank_cooldown = (self.clank_cooldown - TICK).max(0.0);
        let air = self.airborne();
        if air {
            self.airtime += TICK;
        } else {
            if was_air && self.airtime > 0.25 {
                self.events.push(Event::Land(self.airtime));
            }
            self.airtime = 0.0;
        }
        if self.frame.angle > PI {
            self.frame.angle -= 2.0 * PI;
        } else if self.frame.angle < -PI {
            self.frame.angle += 2.0 * PI;
        }
        self.update_engine_rpm();
        if self.auto_shift && !self.crashed && self.engine_on {
            self.auto_shift_logic();
        }
        if let Some(r) = &mut self.rider {
            step_rider(r, track, TICK);
        }
    }

    fn rear_rel_spin(&self) -> f32 {
        -(self.wheels[1].spin - self.frame.omega)
    }

    fn update_engine_rpm(&mut self) {
        let target_free = IDLE_RPM + self.throttle * (REDLINE_RPM - IDLE_RPM);
        self.free_rpm += (target_free - self.free_rpm) * (TICK * 6.0).min(1.0);
        let rpm = if !self.engine_on {
            0.0
        } else if self.gear == 0 || self.crashed {
            self.free_rpm
        } else {
            let wheel_rpm =
                self.rear_rel_spin().max(0.0) * self.ratio(self.gear) * 60.0 / (2.0 * PI);
            let clutch = IDLE_RPM + (LAUNCH_RPM - IDLE_RPM) * self.throttle;
            wheel_rpm.max(clutch)
        };
        let rpm = rpm.min(REDLINE_RPM * 1.04);
        self.rpm += (rpm - self.rpm) * (TICK * 20.0).min(1.0);
    }

    /// Engine rpm the bike's ground speed would give in a gear.
    fn ground_rpm(&self, gear: usize) -> f32 {
        let dir = rot(vec2(1.0, 0.0), self.frame.angle);
        let v = self.frame.vel.dot(dir).max(0.0);
        v / self.wheels[1].radius * self.ratio(gear) * 60.0 / (2.0 * PI)
    }

    fn auto_shift_logic(&mut self) {
        if self.gear == 0 {
            if !self.hold_neutral {
                self.gear = 1;
            }
            return;
        }
        if self.shift_timer > 0.0 || self.since_shift < 0.5 {
            return;
        }
        let on_ground = self.wheels[1].contact.is_some();
        if on_ground
            && self.gear < self.num_gears()
            && self.ground_rpm(self.gear) > REDLINE_RPM * 0.92
        {
            self.shift_up();
        } else if self.gear > 1 && self.ground_rpm(self.gear - 1) < REDLINE_RPM * 0.68 {
            self.shift_down();
        }
    }

    fn substep(&mut self, track: &Track, h: f32) {
        let g = vec2(0.0, -GRAVITY);
        let (fpos, fang) = (self.frame.pos, self.frame.angle);
        let mut f_force = g * self.frame.mass;
        let mut f_torque = 0.0;
        let mut normal_force = [0.0f32; 2];
        let mut tangent = [Vec2::ZERO; 2];
        let mut mu = [0.0f32; 2];

        // --- suspension springs/dampers and tire normal forces
        for i in 0..2 {
            let fv = self.frame.vel;
            let fw = self.frame.omega;
            let w = &mut self.wheels[i];
            let a_w = fpos + rot(w.anchor, fang);
            let d_w = rot(w.axis, fang);
            let r_a = a_w - fpos;
            let s = (w.pos - a_w).dot(d_w);
            let v_a = fv + wxr(fw, r_a);
            let vs = (w.vel - v_a).dot(d_w);
            let c = if vs < 0.0 {
                w.compression_damping
            } else {
                w.rebound_damping
            };
            let force = w.spring * (w.travel - s) - c * vs;
            let fvec = d_w * force;
            let mut w_force = g * w.mass + fvec;
            f_force -= fvec;
            f_torque += cross(r_a, -fvec);
            w.compression = (1.0 - s / w.travel).clamp(0.0, 1.0);

            w.contact = None;
            if let Some(ct) = track.circle_contact(w.pos, w.radius) {
                let vn = w.vel.dot(ct.normal);
                let n = (TIRE_K * ct.depth - TIRE_C * vn).max(0.0);
                if n > 0.0 {
                    w_force += ct.normal * n;
                    normal_force[i] = n;
                    let t = vec2(ct.normal.y, -ct.normal.x);
                    tangent[i] = t;
                    w.contact = Some((ct.normal, n));
                    // grip from how much the tire is slipping right now
                    let ground = w.vel.dot(t);
                    let surface = -w.spin * w.radius;
                    w.slip = surface - ground;
                    w.slip_ratio = grip::slip_ratio(w.slip, ground, surface);
                    mu[i] = if self.modern {
                        grip::grip(track.surface_at(w.pos.x), w.tire).mu(w.slip_ratio)
                            * MODERN_GRIP_SCALE
                    } else {
                        CLASSIC_MU
                    };
                }
            }
            if w.contact.is_none() {
                w.slip = 0.0;
                w.slip_ratio = 0.0;
            }
            // a little rolling resistance
            w.spin -= w.spin * 0.02 * h;
            w.vel += w_force / w.mass * h;
        }

        // --- frame body points touching the ground (skid plate, fenders, rider)
        let mut body_points: Vec<Vec2> = vec![
            vec2(0.05, -0.26),
            vec2(-self.setup.rear_distance - 0.12, 0.18),
            vec2(self.setup.front_distance * 0.85, 0.45),
            vec2(-0.6 * self.setup.rear_distance, 0.28),
        ];
        if self.crashed {
            body_points.extend([RIDER_SHOULDER * 0.6, RIDER_HIP]);
        }
        let (_, rider_shoulder, rider_head) = rider_points(self.lean);
        for lp in body_points {
            let r = rot(lp, fang);
            let p = fpos + r;
            let depth = track.point_depth(p);
            if depth > 0.0 {
                let a = track.slope_angle(p.x);
                let n = vec2(-a.sin(), a.cos());
                let t = vec2(n.y, -n.x);
                let v = self.frame.vel + wxr(self.frame.omega, r);
                let vn = v.dot(n);
                let fn_ = (BODY_K * depth - BODY_C * vn).max(0.0);
                let vt = v.dot(t);
                let ft = (-vt * 4000.0).clamp(-BODY_MU * fn_, BODY_MU * fn_);
                let force = n * fn_ + t * ft;
                f_force += force;
                f_torque += cross(r, force);
            }
        }

        // --- crash check: rider's head or shoulders hit the ground
        if !self.crashed {
            let head = fpos + rot(rider_head, fang);
            let shoulder = fpos + rot(rider_shoulder, fang);
            if track.point_depth(head) > -HEAD_RADIUS || track.point_depth(shoulder) > 0.0 {
                self.crash();
            }
        }

        // --- rider lean: moving the rider's weight forward or back shifts the
        // load between the wheels on the ground and tips the bike in the air
        // (forward = nose down, back = nose up).
        if self.lean != 0.0 && !self.crashed {
            let shift = rot(vec2(self.lean * LEAN_SHIFT, 0.0), fang);
            f_torque += cross(shift, g * self.rider_mass);
        }

        // --- aerodynamic drag
        let v = self.frame.vel;
        f_force -= v * v.length() * 0.38;

        // --- engine drive torque on the rear wheel, reaction on the frame
        let mut rear_brake_limit = self.brake * self.setup.brake * 0.45;
        let front_brake_limit = self.brake * self.setup.brake * 0.55;
        if self.engine_on && self.gear > 0 && !self.crashed && self.shift_timer <= 0.0 {
            let n = self.ratio(self.gear);
            let rel = self.rear_rel_spin();
            let wheel_rpm = rel.max(0.0) * n * 60.0 / (2.0 * PI);
            let clutch = IDLE_RPM + (LAUNCH_RPM - IDLE_RPM) * self.throttle;
            let eff = wheel_rpm.max(clutch);
            if wheel_rpm < REDLINE_RPM && self.throttle > 0.0 {
                let tau = self.throttle * torque_shape(eff) * self.peak_torque * n * 0.92;
                self.wheels[1].spin -= tau / self.wheels[1].inertia * h;
                f_torque += tau;
            }
            if self.throttle < 0.2 && wheel_rpm > IDLE_RPM * 1.2 {
                // engine braking
                let eb = 0.22
                    * self.peak_torque
                    * n
                    * (wheel_rpm / REDLINE_RPM)
                    * (1.0 - self.throttle / 0.2);
                rear_brake_limit += eb;
            }
        }

        self.frame.vel += f_force / self.frame.mass * h;
        self.frame.omega += f_torque / self.frame.inertia * h;

        // --- impulse solver: friction, brakes, suspension constraints
        let mut acc_fric = [0.0f32; 2];
        let mut acc_brake = [0.0f32; 2];
        let mut acc_lim = [0.0f32; 2];
        let brake_lim = [front_brake_limit * h, rear_brake_limit * h];
        // precompute geometry
        let mut geo = [(Vec2::ZERO, Vec2::ZERO, 0.0f32); 2];
        for i in 0..2 {
            let w = &self.wheels[i];
            let a_w = fpos + rot(w.anchor, fang);
            let d_w = rot(w.axis, fang);
            let s = (w.pos - a_w).dot(d_w);
            geo[i] = (a_w, d_w, s);
        }
        for _ in 0..ITERATIONS {
            for i in 0..2 {
                let (a_w, d_w, s) = geo[i];
                let fm = self.frame.mass;
                let fi = self.frame.inertia;
                // brake: resist wheel spin relative to frame
                {
                    let w = &mut self.wheels[i];
                    let rel = w.spin - self.frame.omega;
                    let k = 1.0 / (1.0 / w.inertia + 1.0 / fi);
                    let lam = -rel * k;
                    let new = (acc_brake[i] + lam).clamp(-brake_lim[i], brake_lim[i]);
                    let lam = new - acc_brake[i];
                    acc_brake[i] = new;
                    w.spin += lam / w.inertia;
                    self.frame.omega -= lam / fi;
                }
                // tire friction
                if normal_force[i] > 0.0 {
                    let w = &mut self.wheels[i];
                    let t = tangent[i];
                    let vs = w.vel.dot(t) + w.spin * w.radius;
                    let k = 1.0 / (1.0 / w.mass + w.radius * w.radius / w.inertia);
                    let lim = mu[i] * normal_force[i] * h;
                    let lam = -vs * k;
                    let new = (acc_fric[i] + lam).clamp(-lim, lim);
                    let lam = new - acc_fric[i];
                    acc_fric[i] = new;
                    w.vel += t * (lam / w.mass);
                    w.spin += lam * w.radius / w.inertia;
                }
                // keep wheel on its suspension axis
                let w = &mut self.wheels[i];
                let n = vec2(-d_w.y, d_w.x);
                let r = w.pos - fpos;
                let c = (w.pos - a_w).dot(n);
                let rn = cross(r, n);
                let k = 1.0 / w.mass + 1.0 / fm + rn * rn / fi;
                let vrel = (w.vel - (self.frame.vel + wxr(self.frame.omega, r))).dot(n);
                let lam = -(vrel + BAUMGARTE * c / h) / k;
                w.vel += n * (lam / w.mass);
                self.frame.vel -= n * (lam / fm);
                self.frame.omega -= rn * lam / fi;
                // travel limits
                let rd = cross(r, d_w);
                let k = 1.0 / w.mass + 1.0 / fm + rd * rd / fi;
                let vrel = (w.vel - (self.frame.vel + wxr(self.frame.omega, r))).dot(d_w);
                if s < 0.0 {
                    // bottomed out: wheel may only move away (+d)
                    if vrel < -1.2 && self.clank_cooldown <= 0.0 {
                        self.events.push(Event::Clank);
                        self.clank_cooldown = 0.35;
                    }
                    let lam = -(vrel + BAUMGARTE * s / h) / k;
                    let new = (acc_lim[i] + lam).max(0.0);
                    let lam = new - acc_lim[i];
                    acc_lim[i] = new;
                    w.vel += d_w * (lam / w.mass);
                    self.frame.vel -= d_w * (lam / fm);
                    self.frame.omega -= rd * lam / fi;
                } else if s > w.travel {
                    let lam = -(vrel + BAUMGARTE * (s - w.travel) / h) / k;
                    let new = (acc_lim[i] + lam).min(0.0);
                    let lam = new - acc_lim[i];
                    acc_lim[i] = new;
                    w.vel += d_w * (lam / w.mass);
                    self.frame.vel -= d_w * (lam / fm);
                    self.frame.omega -= rd * lam / fi;
                }
            }
        }

        // --- integrate positions
        self.frame.pos += self.frame.vel * h;
        self.frame.angle += self.frame.omega * h;
        for w in &mut self.wheels {
            w.pos += w.vel * h;
            w.angle += w.spin * h;
            // hard safety: never let a wheel sink more than half into the ground
            let ground = track.height(w.pos.x);
            if w.pos.y < ground {
                w.pos.y = ground;
                if w.vel.y < 0.0 {
                    w.vel.y = 0.0;
                }
            }
        }
    }

    pub fn crash(&mut self) {
        if self.crashed {
            return;
        }
        self.crashed = true;
        self.events.push(Event::Crash);
        let r = rot(vec2(-0.05, 0.6), self.frame.angle);
        self.rider = Some(RiderBody {
            pos: self.frame.pos + r,
            vel: self.frame.vel + wxr(self.frame.omega, r) * 0.6,
            angle: self.frame.angle,
            omega: self.frame.omega * 0.7 - self.frame.vel.x * 0.8,
        });
    }

    /// Mount up again where the bike lies.
    pub fn remount(&mut self, track: &Track) {
        let x = self.frame.pos.x;
        let gear = self.gear;
        self.place(track, x);
        self.gear = if self.auto_shift { 1 } else { gear.min(1) };
    }
}

fn step_rider(r: &mut RiderBody, track: &Track, dt: f32) {
    let steps = 4;
    let h = dt / steps as f32;
    let rad = 0.32;
    for _ in 0..steps {
        r.vel.y -= GRAVITY * h;
        if let Some(c) = track.circle_contact(r.pos, rad) {
            let vn = r.vel.dot(c.normal);
            let t = vec2(c.normal.y, -c.normal.x);
            if vn < 0.0 {
                r.vel -= c.normal * vn * 1.35;
            }
            r.pos += c.normal * c.depth;
            let vt = r.vel.dot(t);
            r.vel -= t * vt * (6.0 * h).min(1.0);
            r.omega += (-vt / rad - r.omega) * (8.0 * h).min(1.0);
        }
        r.omega *= 1.0 - 0.3 * h;
        r.pos += r.vel * h;
        r.angle += r.omega * h;
    }
}

/// A simple riding robot used for the menu demo, tests and CPU riders.
pub fn autopilot(sim: &BikeSim, track: &Track, aggression: f32) -> (f32, f32) {
    let x = sim.frame.pos.x;
    let slope = track.slope_angle(x);
    let pitch = sim.frame.angle - slope;
    let pitch = (pitch + PI).rem_euclid(2.0 * PI) - PI;
    let speed = sim.frame.vel.x;
    if sim.airborne() {
        // line up with the ground where we expect to land, using gyration
        let target = track.slope_angle(x + speed.max(0.0) * 0.4) + 0.08;
        let err = sim.frame.angle - target;
        let rate = sim.frame.omega;
        let u = -(err * 2.5 + rate * 0.6);
        return if u >= 0.0 {
            (u.min(1.0), 0.0)
        } else {
            (0.0, (-u).min(1.0))
        };
    }
    let mut throttle = aggression;
    if pitch > 0.30 {
        throttle = 0.0;
    } else if pitch > 0.18 {
        throttle *= 0.35;
    }
    if sim.frame.omega > 1.2 {
        throttle *= 0.3;
    }
    (throttle * traction_feather(sim), 0.0)
}

/// How the riding robot leans (Modern physics): forward to keep the front
/// down when the nose lifts, back when it dives, and in the air toward the
/// landing angle.
pub fn autopilot_lean(sim: &BikeSim, track: &Track) -> f32 {
    let x = sim.frame.pos.x;
    if sim.airborne() {
        let target = track.slope_angle(x + sim.frame.vel.x.max(0.0) * 0.4) + 0.08;
        let err = sim.frame.angle - target;
        return (err * 2.0 + sim.frame.omega * 0.5).clamp(-1.0, 1.0);
    }
    let pitch = sim.frame.angle - track.slope_angle(x);
    let pitch = (pitch + PI).rem_euclid(2.0 * PI) - PI;
    if pitch > 0.08 {
        ((pitch - 0.08) * 6.0 + sim.frame.omega.max(0.0) * 0.5).min(1.0)
    } else if pitch < -0.15 {
        ((pitch + 0.15) * 4.0).max(-1.0)
    } else {
        0.0
    }
}

/// Throttle factor a skilled rider uses to keep the rear tire hooked up:
/// 1 while it grips, less as it breaks loose and spins.
pub fn traction_feather(sim: &BikeSim) -> f32 {
    let w = &sim.wheels[1];
    if sim.modern && w.contact.is_some() && w.slip > 0.0 && w.slip_ratio > 0.25 {
        (1.0 - (w.slip_ratio - 0.25) * 3.0).clamp(0.2, 1.0)
    } else {
        1.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat() -> Track {
        Track::flat("flat", 600.0)
    }

    #[test]
    fn settles_on_flat_ground() {
        let t = flat();
        let mut sim = BikeSim::new(&BikeSetup::default(), &t, 10.0);
        for _ in 0..600 {
            sim.tick(&t);
        }
        assert!(!sim.crashed);
        assert!(sim.frame.angle.abs() < 0.05, "angle {}", sim.frame.angle);
        assert!(sim.frame.vel.length() < 0.05, "vel {}", sim.frame.vel);
        for w in &sim.wheels {
            assert!(w.contact.is_some());
            assert!(
                w.compression > 0.05 && w.compression < 0.8,
                "sag {}",
                w.compression
            );
        }
    }

    #[test]
    fn accelerates_and_shifts() {
        let t = flat();
        let mut sim = BikeSim::new(&BikeSetup::default(), &t, 10.0);
        for _ in 0..(120 * 10) {
            let (th, br) = autopilot(&sim, &t, 1.0);
            sim.throttle = th;
            sim.brake = br;
            sim.tick(&t);
        }
        assert!(!sim.crashed);
        assert!(sim.speed_kmh() > 80.0, "speed {}", sim.speed_kmh());
        assert!(sim.gear >= 4, "gear {}", sim.gear);
    }

    fn ramp(deg: f32) -> Track {
        let mut t = Track::flat("ramp", 600.0);
        t.looped = false;
        let k = deg.to_radians().tan();
        for i in 0..t.heights.len() {
            let x = i as f32 * t.spacing;
            t.heights[i] = (x - 12.0).max(0.0) * k;
        }
        t
    }

    #[test]
    fn full_throttle_launch_spins_rear_wheel() {
        // Dumping the clutch at full throttle on dirt breaks the rear loose.
        let t = flat();
        let mut sim = BikeSim::new(&BikeSetup::default(), &t, 10.0);
        sim.auto_shift = false;
        sim.gear = 1;
        // lean forward so the extra Modern grip doesn't just loop the bike
        sim.lean_input = 1.0;
        let mut max_slip: f32 = 0.0;
        let mut max_spin: f32 = 0.0;
        for _ in 0..120 {
            sim.throttle = 1.0;
            sim.tick(&t);
            max_slip = max_slip.max(sim.wheels[1].slip_ratio);
            max_spin = max_spin.max(sim.wheelspin());
        }
        assert!(max_slip > 0.5, "slip {}", max_slip);
        assert!(max_spin > 1.0, "wheelspin {}", max_spin);
    }

    #[test]
    fn classic_full_throttle_launch_flips_backwards() {
        // Classic physics keeps the old constant grip: pinning it from a
        // standstill in first gear loops the bike.
        let t = flat();
        let mut sim = BikeSim::new(&BikeSetup::default(), &t, 10.0);
        sim.modern = false;
        sim.auto_shift = false;
        sim.gear = 1;
        let mut max_pitch: f32 = 0.0;
        for _ in 0..(120 * 4) {
            sim.throttle = 1.0;
            sim.tick(&t);
            max_pitch = max_pitch.max(sim.frame.angle);
            assert_eq!(sim.wheelspin(), 0.0);
        }
        assert!(max_pitch > 0.4, "pitch {}", max_pitch);
    }

    /// Hold a lean in the air from a level start and return the pitch rate.
    fn air_spin(modern: bool, lean: f32) -> f32 {
        let t = flat();
        let mut sim = BikeSim::new(&BikeSetup::default(), &t, 10.0);
        sim.modern = modern;
        sim.frame.pos.y += 20.0;
        for w in sim.wheels.iter_mut() {
            w.pos.y += 20.0;
        }
        sim.lean_input = lean;
        for _ in 0..60 {
            sim.tick(&t);
        }
        assert!(sim.airborne());
        sim.frame.omega
    }

    #[test]
    fn lean_tips_the_bike_in_the_air() {
        let back = air_spin(true, -1.0);
        let fwd = air_spin(true, 1.0);
        let none = air_spin(true, 0.0);
        assert!(back > none + 0.3, "back {} none {}", back, none);
        assert!(fwd < none - 0.3, "fwd {} none {}", fwd, none);
        // Classic physics has no lean
        assert!((air_spin(false, -1.0) - air_spin(false, 0.0)).abs() < 1e-4);
    }

    #[test]
    fn leaning_forward_keeps_the_front_down_on_a_climb() {
        let max_pitch = |lean: f32| {
            let t = ramp(20.0);
            let mut sim = BikeSim::new(&BikeSetup::default(), &t, 10.0);
            sim.auto_shift = false;
            sim.gear = 1;
            sim.lean_input = lean;
            let mut m: f32 = -9.0;
            for _ in 0..(120 * 3) {
                sim.throttle = 1.0;
                sim.tick(&t);
                m = m.max(sim.frame.angle - t.slope_angle(sim.frame.pos.x));
            }
            m
        };
        let fwd = max_pitch(1.0);
        let back = max_pitch(-1.0);
        assert!(fwd < back, "forward {} back {}", fwd, back);
    }

    #[test]
    fn pinned_on_a_climb_lifts_the_nose() {
        // Wheelies and flips are still possible when the tire hooks up.
        let t = ramp(20.0);
        let mut sim = BikeSim::new(&BikeSetup::default(), &t, 10.0);
        sim.auto_shift = false;
        sim.gear = 1;
        let mut max_pitch: f32 = 0.0;
        for _ in 0..(120 * 4) {
            sim.throttle = 1.0;
            sim.tick(&t);
            max_pitch = max_pitch.max(sim.frame.angle - t.slope_angle(sim.frame.pos.x));
        }
        assert!(max_pitch > 0.4, "pitch {}", max_pitch);
    }

    /// Ride with the robot for `secs`, with or without easing off when the
    /// rear spins, and return the distance covered.
    fn climb(deg: f32, feather: bool, secs: f32) -> f32 {
        let t = ramp(deg);
        let mut sim = BikeSim::new(&BikeSetup::default(), &t, 10.0);
        for _ in 0..(120.0 * secs) as usize {
            let (th, br) = autopilot(&sim, &t, 1.0);
            sim.lean_input = autopilot_lean(&sim, &t);
            sim.throttle = if feather {
                th
            } else {
                th / traction_feather(&sim)
            };
            sim.brake = br;
            sim.tick(&t);
            assert!(!sim.crashed);
        }
        sim.frame.pos.x - 10.0
    }

    #[test]
    fn feathering_never_hurts_on_climbs() {
        // With Modern grip at 1.5x the base curve the tire hooks up most of
        // the time, so easing off when it spins gains little, but it should
        // never cost distance.
        for (deg, secs) in [(20.0, 5.0), (32.0, 5.0), (38.0, 5.0)] {
            let pinned = climb(deg, false, secs);
            let feathered = climb(deg, true, secs);
            assert!(
                feathered > pinned * 0.98,
                "{} deg: feathered {} pinned {}",
                deg,
                feathered,
                pinned
            );
        }
    }

    #[test]
    fn throttle_rotates_bike_in_air() {
        let t = flat();
        let mut a = BikeSim::new(&BikeSetup::default(), &t, 10.0);
        a.frame.pos.y += 30.0;
        for w in &mut a.wheels {
            w.pos.y += 30.0;
        }
        let mut b = a.clone();
        a.gear = 5;
        b.gear = 5;
        a.auto_shift = false;
        b.auto_shift = false;
        for _ in 0..60 {
            a.throttle = 1.0;
            b.throttle = 0.0;
            a.tick(&t);
            b.tick(&t);
        }
        // more throttle -> nose up (CCW, positive)
        assert!(
            a.frame.angle > b.frame.angle + 0.05,
            "{} vs {}",
            a.frame.angle,
            b.frame.angle
        );
    }

    #[test]
    fn no_creeping_before_the_start() {
        // Countdown: automatic gearbox, neutral held, brakes on, full throttle.
        let t = flat();
        let setup = BikeSetup {
            power_hp: 1000.0,
            ..BikeSetup::default()
        };
        let mut sim = BikeSim::new(&setup, &t, 10.0);
        sim.auto_shift = true;
        sim.gear = 0;
        sim.hold_neutral = true;
        let x0 = sim.frame.pos.x;
        for _ in 0..(120 * 3) {
            sim.throttle = 1.0;
            sim.brake = 1.0;
            sim.tick(&t);
        }
        assert_eq!(sim.gear, 0);
        assert!(
            (sim.frame.pos.x - x0).abs() < 0.05,
            "moved {}",
            sim.frame.pos.x - x0
        );
        assert!(
            sim.rpm > 8000.0,
            "engine should still rev in neutral: {}",
            sim.rpm
        );
        // After GO the automatic gearbox engages first gear.
        sim.hold_neutral = false;
        sim.brake = 0.0;
        sim.tick(&t);
        assert_eq!(sim.gear, 1);
    }

    #[test]
    fn crash_when_upside_down() {
        let t = flat();
        let mut sim = BikeSim::new(&BikeSetup::default(), &t, 10.0);
        sim.frame.angle = PI;
        sim.frame.pos.y = 1.2;
        for _ in 0..120 {
            sim.tick(&t);
        }
        assert!(sim.crashed);
    }
}

#[cfg(test)]
mod diag {
    use super::*;
    #[test]
    #[ignore]
    fn print_diag() {
        let t = Track::flat("flat", 2000.0);
        for setup in BikeSetup::presets() {
            let mut sim = BikeSim::new(&setup, &t, 10.0);
            for _ in 0..240 {
                sim.tick(&t);
            }
            println!(
                "{}: sag f {:.2} r {:.2} y {:.2}",
                setup.name, sim.wheels[0].compression, sim.wheels[1].compression, sim.frame.pos.y
            );
            let mut t100 = None;
            let mut maxp: f32 = 0.0;
            for i in 0..(120 * 25) {
                let (th, br) = autopilot(&sim, &t, 1.0);
                sim.throttle = th;
                sim.brake = br;
                sim.tick(&t);
                maxp = maxp.max(sim.frame.angle);
                if t100.is_none() && sim.speed_kmh() > 100.0 {
                    t100 = Some(i as f32 * TICK);
                }
                if i % 240 == 0 {
                    println!(
                        "  t={:.0} v={:.0} gear={} rpm={:.0} ang={:.2} crashed={}",
                        i as f32 * TICK,
                        sim.speed_kmh(),
                        sim.gear,
                        sim.rpm,
                        sim.frame.angle,
                        sim.crashed
                    );
                }
            }
            println!("  0-100 {:?} maxpitch {:.2}", t100, maxp);
        }
    }
}

#[cfg(test)]
mod big_power {
    use super::*;

    /// A 1000 hp bike must stay numerically stable (it will wheelie and spin).
    #[test]
    fn thousand_hp_is_stable() {
        let t = Track::flat("flat", 3000.0);
        let setup = BikeSetup {
            power_hp: 1000.0,
            ..BikeSetup::default()
        };
        let mut sim = BikeSim::new(&setup, &t, 10.0);
        for _ in 0..(120 * 20) {
            let (th, br) = autopilot(&sim, &t, 1.0);
            sim.throttle = th;
            sim.brake = br;
            sim.tick(&t);
            assert!(
                sim.frame.pos.is_finite() && sim.frame.vel.length() < 200.0,
                "blew up: {:?}",
                sim.frame
            );
            if sim.crashed {
                sim.remount(&t);
            }
        }
        assert!(sim.frame.pos.x > 100.0);
    }
}

#[cfg(test)]
mod spin_diag {
    use super::*;

    fn ramp(deg: f32) -> Track {
        let mut t = Track::flat("ramp", 600.0);
        t.looped = false;
        let k = deg.to_radians().tan();
        for i in 0..t.heights.len() {
            let x = i as f32 * t.spacing;
            t.heights[i] = (x - 12.0).max(0.0) * k;
        }
        t
    }

    #[test]
    #[ignore]
    fn print_spin() {
        for deg in [0.0f32, 20.0, 30.0, 38.0] {
            let t = ramp(deg);
            for th in [0.3f32, 0.45, 0.6, 0.8, 1.0, -1.0] {
                let mut sim = BikeSim::new(&BikeSetup::default(), &t, 10.0);
                sim.auto_shift = false;
                sim.gear = 1;
                let mut maxp: f32 = -9.0;
                let mut slip_s = 0.0;
                let mut x2 = 0.0;
                for k in 0..(120 * 4) {
                    if k == 240 {
                        x2 = sim.frame.pos.x - 10.0;
                    }
                    sim.throttle = if th < 0.0 {
                        // feather: back off when the rear breaks loose
                        let r = sim.wheels[1].slip_ratio;
                        if sim.wheels[1].contact.is_some() && r > 0.25 {
                            (1.0 - (r - 0.25) * 3.0).clamp(0.2, 1.0)
                        } else {
                            1.0
                        }
                    } else {
                        th
                    };
                    sim.tick(&t);
                    maxp = maxp.max(sim.frame.angle - t.slope_angle(sim.frame.pos.x));
                    slip_s += sim.wheelspin() * TICK;
                    if sim.crashed {
                        break;
                    }
                }
                println!(
                    "deg {:>2} th {:.2}: x2 {:5.1} x {:6.1} v {:5.1} maxpitch {:.2} avgslip {:.2} crashed {}",
                    deg,
                    th,
                    x2,
                    sim.frame.pos.x - 10.0,
                    sim.speed_kmh(),
                    maxp,
                    slip_s / 4.0,
                    sim.crashed
                );
            }
        }
    }
}
