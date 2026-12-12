//! Racing: input, timing, laps, crashes, ghosts, camera and HUD.

use crate::audio::Audio;
use crate::bike::BikeSetup;
use crate::controls::{Action, Controls};
use crate::physics::{BikeSim, Event, REDLINE_RPM, TICK};
use crate::render::{self, BikeStyle, Pose, View};
use crate::roost::Roost;
use crate::storage::{self, Ghost, Physics, Rider, Score, GHOST_HZ};
use crate::track::Track;
use crate::ui::{pal, Ui, VH, VW};
use macroquad::prelude::*;

#[derive(PartialEq)]
pub enum RaceAction {
    None,
    Exit,
}

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Countdown(f32),
    Running,
    Finished { time: f32, new_best: bool },
    Dnf,
}

pub struct Race {
    pub track: Track,
    pub setup: BikeSetup,
    pub sim: BikeSim,
    /// Pose before the latest physics tick, for smooth drawing.
    prev_pose: Pose,
    phase: Phase,
    time: f32,
    accum: f32,
    ghost: Option<Ghost>,
    record: Vec<[f32; 8]>,
    tick_count: u64,
    view: View,
    mouse_mode: bool,
    last_mouse: Vec2,
    kb_throttle: f32,
    crash_timer: f32,
    paused: bool,
    /// Test rides from the editor/builder don't save best times.
    pub test_mode: bool,
    lap_splits: Vec<f32>,
    flash: Option<(String, f32)>,
    /// Let the riding robot drive (used for automated screenshots).
    pub robot: bool,
    pub rider: Rider,
    show_ghost: bool,
    /// Camera zoom (1 = normal, bigger = closer).
    pub zoom: f32,
    /// This track's top-ten list, and where the last run placed.
    scores: Vec<Score>,
    placed: Option<usize>,
    /// Dirt thrown up by wheelspin.
    roost: Roost,
    /// Keyboard bindings.
    pub controls: Controls,
}

impl Race {
    pub fn new(
        track: Track,
        setup: BikeSetup,
        rider: Rider,
        auto_shift: bool,
        ghosts: bool,
        test_mode: bool,
    ) -> Race {
        let mut sim = BikeSim::with_rider(&setup, &track, track.start_x(), rider.weight);
        sim.auto_shift = auto_shift;
        sim.gear = 0;
        sim.hold_neutral = true;
        let ghost = if test_mode {
            None
        } else {
            storage::load_ghost(&track)
        };
        let scores = if test_mode {
            Vec::new()
        } else {
            storage::load_scores(&track)
        };
        let view = View {
            center: sim.frame.pos + vec2(4.0, 1.0),
            width: 16.0,
        };
        let (mx, my) = mouse_position();
        let prev_pose = Pose::from_sim(&sim);
        Race {
            prev_pose,
            track,
            setup,
            sim,
            phase: Phase::Countdown(3.0),
            time: 0.0,
            accum: 0.0,
            ghost,
            record: Vec::new(),
            tick_count: 0,
            view,
            mouse_mode: true,
            last_mouse: vec2(mx, my),
            kb_throttle: 0.0,
            crash_timer: 0.0,
            paused: false,
            test_mode,
            lap_splits: Vec::new(),
            flash: None,
            robot: std::env::var("MXBIKE_ROBOT").is_ok(),
            rider,
            show_ghost: ghosts,
            zoom: 1.0,
            scores,
            placed: None,
            roost: Roost::new(),
            controls: Controls::default(),
        }
    }

    pub fn best_time(&self) -> Option<f32> {
        self.ghost.as_ref().map(|g| g.time)
    }

    fn read_input(&mut self, dt: f32) -> (f32, f32) {
        let (mx, my) = mouse_position();
        let m = vec2(mx, my);
        if m.distance(self.last_mouse) > 2.0 {
            self.mouse_mode = true;
        }
        self.last_mouse = m;
        let c = &self.controls;
        let up = c.down(Action::Throttle);
        let down = c.down(Action::Brake);
        // lean works with either the keyboard or the mouse for throttle
        let lean_fwd = c.down(Action::LeanForward) as i32 as f32;
        let lean_back = c.down(Action::LeanBack) as i32 as f32;
        self.sim.lean_input = lean_fwd - lean_back;
        if up || down {
            self.mouse_mode = false;
        }
        if self.mouse_mode {
            // Throttle follows where the pointer is: top = full throttle, bottom = full brake.
            let fy = (my / screen_height()).clamp(0.0, 1.0);
            let throttle = ((0.58 - fy) / 0.48).clamp(0.0, 1.0);
            let brake = ((fy - 0.68) / 0.27).clamp(0.0, 1.0);
            (throttle, brake)
        } else {
            let target = if up { 1.0 } else { 0.0 };
            let rate = if target > self.kb_throttle { 3.0 } else { 8.0 };
            self.kb_throttle += (target - self.kb_throttle).clamp(-rate * dt, rate * dt);
            (self.kb_throttle, if down { 1.0 } else { 0.0 })
        }
    }

    pub fn update(&mut self, ui: &mut Ui, audio: &mut Audio) -> RaceAction {
        let dt = get_frame_time().min(0.1);
        let mut action = RaceAction::None;

        let c = self.controls.clone();
        if is_key_pressed(KeyCode::Escape) || c.pressed(Action::Pause) {
            match self.phase {
                Phase::Finished { .. } | Phase::Dnf => action = RaceAction::Exit,
                _ => self.paused = !self.paused,
            }
        }
        if c.pressed(Action::Restart) && !self.paused {
            self.restart();
        }
        // zoom: + / - keys or the scroll wheel
        let mut z = 0.0;
        if c.down(Action::ZoomIn) {
            z += 1.5 * dt;
        }
        if c.down(Action::ZoomOut) {
            z -= 1.5 * dt;
        }
        let wheel = mouse_wheel().1;
        if wheel.abs() > 0.0 {
            z += 0.1 * wheel.signum();
        }
        if z != 0.0 {
            self.zoom = (self.zoom * (1.0 + z)).clamp(0.4, 3.0);
        }
        if c.pressed(Action::ZoomReset) {
            self.zoom = 1.0;
        }
        if c.pressed(Action::Gearbox) {
            self.sim.auto_shift = !self.sim.auto_shift;
            self.flash = Some((
                if self.sim.auto_shift {
                    "Automatic transmission".into()
                } else {
                    format!(
                        "Manual: {} = up, {} = down",
                        c.describe(Action::ShiftUp),
                        c.describe(Action::ShiftDown)
                    )
                },
                2.0,
            ));
        }

        let (throttle, brake) = if self.robot {
            // screenshot hook: MXBIKE_LEAN=-1..1 holds a lean for the robot
            self.sim.lean_input = match std::env::var("MXBIKE_LEAN")
                .ok()
                .and_then(|v| v.parse().ok())
            {
                Some(l) => l,
                None => crate::physics::autopilot_lean(&self.sim, &self.track),
            };
            crate::physics::autopilot(&self.sim, &self.track, 0.8)
        } else {
            self.read_input(dt)
        };

        if !self.paused {
            if !self.sim.auto_shift && matches!(self.phase, Phase::Running) {
                if c.pressed(Action::ShiftUp) {
                    self.sim.shift_up();
                }
                if c.pressed(Action::ShiftDown) {
                    self.sim.shift_down();
                }
            }
            match self.phase {
                Phase::Countdown(t) => {
                    let nt = t - dt;
                    if nt.ceil() < t.ceil() && nt > 0.0 {
                        audio.beep();
                    }
                    self.sim.throttle = throttle;
                    self.sim.brake = 1.0;
                    self.step_sim(dt);
                    if nt <= 0.0 {
                        audio.go();
                        self.phase = Phase::Running;
                        self.sim.hold_neutral = false;
                        self.sim.gear = if self.sim.auto_shift { 1 } else { 0 };
                        if !self.sim.auto_shift {
                            self.flash = Some((
                                format!(
                                    "Neutral: press {} to select 1st gear",
                                    c.describe(Action::ShiftUp)
                                ),
                                2.5,
                            ));
                        }
                    } else {
                        self.phase = Phase::Countdown(nt);
                    }
                }
                Phase::Running => {
                    self.sim.throttle = throttle;
                    self.sim.brake = brake;
                    let ticks = self.step_sim(dt);
                    for _ in 0..ticks {
                        self.time += TICK;
                    }
                    self.after_ticks(audio);
                }
                Phase::Finished { .. } | Phase::Dnf => {
                    // coast to a stop behind the line
                    self.sim.throttle = 0.0;
                    self.sim.brake = 0.6;
                    self.step_sim(dt);
                }
            }
        }
        for e in self.sim.events.drain(..) {
            match e {
                Event::Clank => audio.clank(),
                Event::Crash => audio.crash(),
                _ => {}
            }
        }
        let load = if self.sim.crashed {
            0.0
        } else {
            self.sim.throttle
        };
        let on = !self.paused && self.sim.engine_on;
        audio.use_engine(self.setup.engine_sound);
        audio.engine(
            if self.sim.crashed {
                1500.0
            } else {
                self.sim.rpm
            },
            load,
            on,
        );

        self.update_camera(dt);
        self.draw();
        if let Some(a) = self.draw_hud(ui, throttle, brake) {
            action = a;
        }
        if action == RaceAction::Exit {
            audio.silence_engine();
        }
        action
    }

    fn restart(&mut self) {
        let mut fresh = Race::new(
            self.track.clone(),
            self.setup.clone(),
            self.rider.clone(),
            self.sim.auto_shift,
            self.show_ghost,
            self.test_mode,
        );
        fresh.zoom = self.zoom;
        fresh.robot = self.robot;
        fresh.controls = self.controls.clone();
        fresh.sim.modern = self.sim.modern;
        *self = fresh;
    }

    /// Run fixed physics ticks for this frame; returns the number of ticks.
    fn step_sim(&mut self, dt: f32) -> u32 {
        self.accum += dt;
        let mut n = 0;
        while self.accum >= TICK && n < 24 {
            self.prev_pose = Pose::from_sim(&self.sim);
            self.sim.tick(&self.track);
            self.roost.tick(&self.sim, &self.track, TICK);
            self.accum -= TICK;
            n += 1;
            if matches!(self.phase, Phase::Running) {
                self.tick_count += 1;
                if self.tick_count % (120.0 / GHOST_HZ) as u64 == 0 {
                    let s = &self.sim;
                    self.record.push([
                        s.frame.pos.x,
                        s.frame.pos.y,
                        s.frame.angle,
                        s.wheels[0].pos.x,
                        s.wheels[0].pos.y,
                        s.wheels[1].pos.x,
                        s.wheels[1].pos.y,
                        s.wheels[1].angle,
                    ]);
                }
            }
        }
        if n == 24 {
            self.accum = 0.0;
        }
        n
    }

    fn after_ticks(&mut self, audio: &mut Audio) {
        let x = self.sim.frame.pos.x;
        // lap splits
        let lap = self.track.lap_at(x);
        while self.lap_splits.len() + 1 < lap as usize {
            self.lap_splits.push(self.time);
            self.flash = Some((
                format!("Lap {}  {}", self.lap_splits.len() + 1, fmt_time(self.time)),
                2.0,
            ));
        }
        if self.sim.crashed {
            self.crash_timer += get_frame_time();
            if self.track.allow_remount {
                if self.crash_timer > 1.8 {
                    self.sim.remount(&self.track);
                    if !self.sim.auto_shift {
                        self.sim.gear = 0;
                    }
                    self.crash_timer = 0.0;
                }
            } else if self.crash_timer > 1.5 {
                self.phase = Phase::Dnf;
                audio.silence_engine();
            }
            return;
        }
        if x >= self.track.finish_x() {
            let time = self.time;
            let best = self.best_time();
            let new_best = best.map(|b| time < b).unwrap_or(true);
            if new_best && !self.test_mode {
                let g = Ghost {
                    time,
                    bike_name: self.setup.name.clone(),
                    radii: [self.sim.wheels[0].radius, self.sim.wheels[1].radius],
                    frames: std::mem::take(&mut self.record),
                };
                storage::save_ghost(&self.track, &g);
                self.ghost = Some(g);
            }
            if !self.test_mode {
                let score = Score {
                    rider: self.rider.name.clone(),
                    bike: self.setup.name.clone(),
                    time,
                    date: storage::today(),
                    physics: if self.sim.modern {
                        Physics::Modern
                    } else {
                        Physics::Classic
                    },
                };
                self.placed = storage::add_score(&self.track, score);
                self.scores = storage::load_scores(&self.track);
            }
            self.phase = Phase::Finished {
                time,
                new_best: new_best && !self.test_mode,
            };
        }
    }

    /// The bike as drawn: blended between the last two physics ticks.
    fn display_pose(&self) -> Pose {
        self.prev_pose
            .lerp(&Pose::from_sim(&self.sim), self.accum / TICK)
    }

    fn update_camera(&mut self, dt: f32) {
        let pose = self.display_pose();
        let s = &self.sim;
        let focus = match pose.rider {
            Some((r, _)) => (r + pose.pos) * 0.5,
            None => pose.pos,
        };
        let speed = s.frame.vel.length();
        let target = focus
            + vec2(
                s.frame.vel.x.clamp(-10.0, 40.0) * 0.28,
                0.8 + s.frame.vel.y.clamp(-10.0, 10.0) * 0.1,
            );
        let k = (dt * 4.0).min(1.0);
        self.view.center += (target - self.view.center) * k;
        let w = (16.0 + speed * 0.4).clamp(16.0, 34.0) / self.zoom;
        self.view.width += (w - self.view.width) * (dt * 1.5).min(1.0);
    }

    fn draw(&self) {
        clear_background(pal::BG);
        render::draw_backdrop(&self.view);
        set_camera(&self.view.camera());
        render::draw_track_markers(&self.track, &self.view);
        if let Some(g) = self.ghost.as_ref().filter(|_| self.show_ghost) {
            let t = match self.phase {
                Phase::Countdown(_) => 0.0,
                Phase::Running => self.time + self.accum,
                _ => self.time,
            };
            if let Some(p) = Pose::from_ghost(g, t) {
                render::draw_bike(&p, &self.setup, &BikeStyle::ghost());
            }
        }
        render::draw_terrain(&self.track, &self.view);
        self.roost.draw();
        render::draw_bike(
            &self.display_pose(),
            &self.setup,
            &BikeStyle::new(&self.setup, &self.rider),
        );
        set_default_camera();
    }

    fn draw_hud(&mut self, ui: &mut Ui, throttle: f32, brake: f32) -> Option<RaceAction> {
        ui.begin();
        let s = &self.sim;
        // timer panel
        ui.panel(16.0, 16.0, 250.0, 92.0);
        ui.text(&fmt_time(self.time), 30.0, 58.0, 40.0, pal::TEXT);
        let lap = self.track.lap_at(s.frame.pos.x).min(self.track.laps());
        let lap_txt = if self.track.looped {
            format!("Lap {}/{}", lap, self.track.laps())
        } else {
            "Single run".into()
        };
        ui.text(&lap_txt, 30.0, 92.0, 18.0, pal::TEXT_DIM);
        if let Some(b) = self.best_time() {
            ui.text_right(
                &format!("Best {}", fmt_time(b)),
                254.0,
                92.0,
                18.0,
                pal::TEAL,
            );
        }
        // track name
        ui.text_right(&self.track.name, VW - 70.0, 40.0, 24.0, pal::TEXT);
        ui.text_right(&self.setup.name, VW - 70.0, 64.0, 18.0, pal::TEXT_DIM);

        // gauges
        ui.panel(16.0, VH - 108.0, 330.0, 92.0);
        ui.text(
            &format!("{:.0}", s.speed_kmh()),
            30.0,
            VH - 52.0,
            46.0,
            pal::TEXT,
        );
        ui.text("km/h", 112.0, VH - 52.0, 18.0, pal::TEXT_DIM);
        let gear = if s.gear == 0 {
            "N".to_string()
        } else {
            s.gear.to_string()
        };
        ui.text(&gear, 190.0, VH - 50.0, 50.0, pal::ACCENT);
        ui.text(
            if s.auto_shift { "AUTO" } else { "MAN" },
            228.0,
            VH - 76.0,
            16.0,
            pal::TEXT_DIM,
        );
        let rpm_t = (s.rpm / REDLINE_RPM).clamp(0.0, 1.05);
        ui.fill(30.0, VH - 40.0, 300.0, 12.0, pal::BUTTON);
        ui.fill(
            30.0,
            VH - 40.0,
            300.0 * rpm_t.min(1.0),
            12.0,
            if rpm_t > 0.9 { pal::RED } else { pal::TEAL },
        );
        ui.text("rpm", 30.0, VH - 44.0, 14.0, pal::TEXT_DIM);
        if s.airtime > 0.4 {
            ui.text(
                &format!("AIR {:.1}s", s.airtime),
                240.0,
                VH - 76.0 + 26.0,
                18.0,
                pal::TEAL,
            );
        }

        // throttle gauge on the right edge
        let gx = VW - 44.0;
        let gy = 90.0;
        let gh = VH - 180.0;
        ui.fill(gx, gy, 20.0, gh, pal::rgba(20, 24, 32, 180));
        ui.fill(
            gx,
            gy + gh * (1.0 - throttle) * 0.55,
            20.0,
            gh * 0.55 * throttle,
            pal::GREEN,
        );
        ui.fill(gx, gy + gh * 0.68, 20.0, gh * 0.32 * brake, pal::RED);
        ui.stroke(gx, gy, 20.0, gh, 1.0, pal::PANEL_EDGE);
        ui.text_centered("GAS", gx + 10.0, gy - 12.0, 14.0, pal::TEXT_DIM);
        ui.text_centered("BRAKE", gx + 10.0, gy + gh + 14.0, 14.0, pal::TEXT_DIM);
        if self.mouse_mode {
            let my = ((ui.mouse.y - ui.oy / ui.s).max(0.0) / VH).clamp(0.0, 1.0);
            ui.fill(gx - 8.0, gy + gh * my - 1.5, 36.0, 3.0, pal::TEXT);
        }

        if let Some((msg, t)) = &mut self.flash {
            *t -= get_frame_time();
            ui.text_centered(msg, VW * 0.5, 150.0, 26.0, pal::TEXT);
            if *t <= 0.0 {
                self.flash = None;
            }
        }

        let mut action = None;
        match self.phase {
            Phase::Countdown(t) => {
                ui.text_centered(
                    &format!("{}", t.ceil() as i32),
                    VW * 0.5,
                    VH * 0.36,
                    110.0,
                    pal::ACCENT,
                );
                let c = &self.controls;
                ui.text_centered(
                    &format!(
                        "Pointer high = gas, low = brake.  Or keys: {} gas, {} brake.  Esc: pause",
                        c.describe(Action::Throttle),
                        c.describe(Action::Brake)
                    ),
                    VW * 0.5,
                    VH * 0.5,
                    18.0,
                    pal::TEXT,
                );
                let lean = if self.sim.modern {
                    format!(
                        "Modern physics: {} lean forward, {} lean back.  Change keys in Options.",
                        c.describe(Action::LeanForward),
                        c.describe(Action::LeanBack)
                    )
                } else {
                    "Classic physics (no rider lean).  Change physics and keys in Options.".into()
                };
                ui.text_centered(&lean, VW * 0.5, VH * 0.5 + 28.0, 16.0, pal::TEXT_DIM);
            }
            Phase::Running => {
                if self.sim.crashed {
                    let msg = if self.track.allow_remount {
                        "Crashed! Getting back on..."
                    } else {
                        "Crashed!"
                    };
                    ui.text_centered(msg, VW * 0.5, VH * 0.32, 40.0, pal::RED);
                }
            }
            Phase::Finished { time, new_best } => {
                let cx = VW * 0.5 - 240.0;
                ui.panel(cx - 220.0, 170.0, 440.0, 300.0);
                ui.text_centered("Finished", cx, 210.0, 36.0, pal::ACCENT);
                ui.text_centered(&fmt_time(time), cx, 270.0, 56.0, pal::TEXT);
                let line = if self.test_mode {
                    ("Test ride: times are not saved.".to_string(), pal::TEXT_DIM)
                } else if new_best {
                    (
                        "New track record! Your ghost will race you next time.".to_string(),
                        pal::TEAL,
                    )
                } else if let Some(p) = self.placed {
                    (format!("#{} in the top ten", p), pal::TEAL)
                } else {
                    (
                        "Not fast enough for the top ten this time.".to_string(),
                        pal::TEXT_DIM,
                    )
                };
                ui.text_centered(&line.0, cx, 320.0, 18.0, line.1);
                if ui.button(cx - 200.0, 400.0, 190.0, 46.0, "Race again") {
                    self.restart();
                }
                if ui.button(cx + 10.0, 400.0, 190.0, 46.0, "Done") {
                    action = Some(RaceAction::Exit);
                }
                if !self.test_mode {
                    draw_top_ten(
                        ui,
                        VW * 0.5 + 30.0,
                        170.0,
                        440.0,
                        &self.track.name,
                        &self.scores,
                        self.placed,
                    );
                }
            }
            Phase::Dnf => {
                ui.panel(VW * 0.5 - 220.0, 190.0, 440.0, 220.0);
                ui.text_centered("Did not finish", VW * 0.5, 240.0, 36.0, pal::RED);
                ui.text_centered(
                    "No getting back on for this track.",
                    VW * 0.5,
                    290.0,
                    18.0,
                    pal::TEXT_DIM,
                );
                if ui.button(VW * 0.5 - 200.0, 340.0, 190.0, 46.0, "Try again") {
                    self.restart();
                }
                if ui.button(VW * 0.5 + 10.0, 340.0, 190.0, 46.0, "Done") {
                    action = Some(RaceAction::Exit);
                }
            }
        }
        if self.paused {
            ui.panel(VW * 0.5 - 170.0, 200.0, 340.0, 280.0);
            ui.text_centered("Paused", VW * 0.5, 240.0, 36.0, pal::TEXT);
            if ui.button(VW * 0.5 - 140.0, 280.0, 280.0, 46.0, "Resume") {
                self.paused = false;
            }
            if ui.button(VW * 0.5 - 140.0, 336.0, 280.0, 46.0, "Restart") {
                self.restart();
            }
            if ui.button(VW * 0.5 - 140.0, 392.0, 280.0, 46.0, "Quit race") {
                action = Some(RaceAction::Exit);
            }
        }
        action
    }
}

pub fn fmt_time(t: f32) -> String {
    let m = (t / 60.0).floor() as i32;
    let s = t - m as f32 * 60.0;
    format!("{}:{:05.2}", m, s)
}

/// A track's top-ten list in a panel; `highlight` is a 1-based place to mark.
pub fn draw_top_ten(
    ui: &mut Ui,
    x: f32,
    y: f32,
    w: f32,
    track_name: &str,
    scores: &[Score],
    highlight: Option<usize>,
) {
    let h = 64.0 + 10.0 * 30.0;
    ui.panel(x, y, w, h);
    ui.text(
        &format!("Top ten: {}", track_name),
        x + 18.0,
        y + 34.0,
        20.0,
        pal::ACCENT,
    );
    if scores.is_empty() {
        ui.text(
            "No times yet. Be the first!",
            x + 18.0,
            y + 74.0,
            16.0,
            pal::TEXT_DIM,
        );
    }
    for (i, sc) in scores.iter().enumerate().take(10) {
        let ry = y + 56.0 + i as f32 * 30.0;
        if highlight == Some(i + 1) {
            ui.fill(x + 6.0, ry, w - 12.0, 28.0, pal::ACCENT_DIM);
        }
        let c = if i == 0 { pal::ACCENT } else { pal::TEXT };
        ui.text(
            &format!("{:>2}.", i + 1),
            x + 16.0,
            ry + 20.0,
            16.0,
            pal::TEXT_DIM,
        );
        ui.text(&sc.rider, x + 52.0, ry + 20.0, 16.0, c);
        ui.text(&sc.bike, x + 200.0, ry + 20.0, 13.0, pal::TEXT_DIM);
        ui.text_right(&fmt_time(sc.time), x + w - 52.0, ry + 20.0, 16.0, c);
        // how the time was set: (Cl) Classic or (M) Modern physics
        ui.text_right(
            sc.physics.tag(),
            x + w - 14.0,
            ry + 20.0,
            14.0,
            pal::TEXT_DIM,
        );
    }
}
