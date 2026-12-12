//! Bike builder: tune every property of a bike, watch it settle on its
//! suspension, take a test ride and save it under a name.

use crate::bike::{params, BikeSetup, EngineSound, GEAR_MAX, GEAR_MIN, MAX_GEARS};
use crate::physics::{BikeSim, TICK};
use crate::render::{self, BikeStyle, Pose};
use crate::storage::Rider;
use crate::track::Track;
use crate::ui::{pal, Ui, VW};
use macroquad::prelude::*;

pub enum TuneAction {
    None,
    Exit,
    TestRide(BikeSetup),
    Saved(BikeSetup),
    /// Play a rev run of this engine sound.
    HearEngine(EngineSound),
}

pub struct Tune {
    pub setup: BikeSetup,
    original: BikeSetup,
    preview: BikeSim,
    prev: Pose,
    ground: Track,
    accum: f32,
    builtin_names: Vec<String>,
    status: Option<(String, f32)>,
    confirm_exit: bool,
    rider: Rider,
}

impl Tune {
    pub fn new(setup: BikeSetup, builtin_names: Vec<String>, rider: Rider) -> Tune {
        let ground = Track::flat("preview", 200.0);
        let preview = Self::drop_sim(&setup, &ground, 0.6, rider.weight);
        Tune {
            prev: Pose::from_sim(&preview),
            original: setup.clone(),
            setup,
            preview,
            ground,
            accum: 0.0,
            builtin_names,
            status: None,
            confirm_exit: false,
            rider,
        }
    }

    fn drop_sim(setup: &BikeSetup, ground: &Track, height: f32, rider_mass: f32) -> BikeSim {
        let mut s = BikeSim::with_rider(setup, ground, 100.0, rider_mass);
        s.engine_on = false;
        s.frame.pos.y += height;
        for w in &mut s.wheels {
            w.pos.y += height;
        }
        s
    }

    fn dirty(&self) -> bool {
        self.setup != self.original
    }

    fn save(&mut self) -> Option<TuneAction> {
        let name = self.setup.name.trim().to_string();
        if name.is_empty()
            || self
                .builtin_names
                .iter()
                .any(|b| b.eq_ignore_ascii_case(&name))
        {
            self.status = Some((
                "Give your bike its own name before saving (built-in bikes can't be overwritten)."
                    .into(),
                5.0,
            ));
            return None;
        }
        self.setup.name = name;
        match crate::storage::save_bike(&self.setup) {
            Ok(_) => {
                self.original = self.setup.clone();
                self.status = Some((format!("Saved \"{}\".", self.setup.name), 3.0));
                Some(TuneAction::Saved(self.setup.clone()))
            }
            Err(e) => {
                self.status = Some((format!("Could not save: {}", e), 5.0));
                None
            }
        }
    }

    pub fn update(&mut self, ui: &mut Ui) -> TuneAction {
        let dt = get_frame_time().min(0.1);
        // keep the preview bike simulating
        self.accum += dt;
        while self.accum >= TICK {
            self.prev = Pose::from_sim(&self.preview);
            self.preview.tick(&self.ground);
            self.accum -= TICK;
        }
        self.preview.events.clear();

        clear_background(pal::BG);
        ui.begin();
        let full = ui.full_rect();
        ui.fill(full.x, 0.0, full.w, 64.0, pal::PANEL);
        ui.text("Bike Builder", 20.0, 42.0, 30.0, pal::ACCENT);
        let mut action = TuneAction::None;
        let modal = self.confirm_exit;

        let mut name = self.setup.name.clone();
        ui.text("Name", 232.0, 38.0, 16.0, pal::TEXT_DIM);
        if ui.text_field("bike_name", 280.0, 12.0, 300.0, 38.0, &mut name, 32) {
            self.setup.name = name;
        }
        if ui.button(600.0, 12.0, 110.0, 38.0, "Revert") && !modal {
            self.setup = self.original.clone();
            self.preview = Self::drop_sim(&self.setup, &self.ground, 0.6, self.rider.weight);
            self.prev = Pose::from_sim(&self.preview);
        }
        if ui.button(720.0, 12.0, 130.0, 38.0, "Drop Test") && !modal {
            self.preview = Self::drop_sim(&self.setup, &self.ground, 1.5, self.rider.weight);
            self.prev = Pose::from_sim(&self.preview);
        }
        if ui.button(860.0, 12.0, 130.0, 38.0, "Test Ride") && !modal {
            action = TuneAction::TestRide(self.setup.clone());
        }
        if ui.button(1000.0, 12.0, 120.0, 38.0, "Save") && !modal {
            if let Some(a) = self.save() {
                action = a;
            }
        }
        if (ui.button(1130.0, 12.0, 130.0, 38.0, "Done")
            || (is_key_pressed(KeyCode::Escape) && !ui.typing()))
            && !modal
        {
            if self.dirty() {
                self.confirm_exit = true;
            } else {
                action = TuneAction::Exit;
            }
        }

        // --- sliders
        let mut changed = false;
        let cols = [(24.0f32, 84.0f32), (430.0, 84.0)];
        let (mut x, mut y) = cols[0];
        let w = 370.0;
        let mut last_group = "";
        for p in params() {
            if p.group != last_group {
                if p.group == "Geometry" {
                    x = cols[1].0;
                    y = cols[1].1;
                }
                ui.text(p.group, x, y + 18.0, 20.0, pal::ACCENT);
                y += 28.0;
                last_group = p.group;
            }
            let v = (p.get)(&mut self.setup);
            let txt = format!("{:.*} {}", p.decimals, *v, p.unit);
            if ui.slider(p.label, x, y, w, p.label, &txt, v, p.min, p.max) {
                changed = true;
            }
            y += 33.0;
        }
        // gearing (column 1, below power & weight)
        let (gx, mut gy) = (cols[0].0, cols[0].1 + 28.0 + 5.0 * 33.0 + 14.0);
        ui.text("Gearing", gx, gy + 18.0, 20.0, pal::ACCENT);
        ui.text(
            "km/h per 1000 rpm (higher = taller gear)",
            gx + 92.0,
            gy + 17.0,
            14.0,
            pal::TEXT_DIM,
        );
        gy += 28.0;
        let ng = self.setup.gears.len();
        for i in 0..ng {
            let top = self.setup.gear_top_speed(i);
            let label = format!("Gear {}", i + 1);
            let txt = format!("{:.1}  (top {:.0} km/h)", self.setup.gears[i], top);
            let key = format!("gear{}", i);
            if ui.slider(
                &key,
                gx,
                gy,
                w,
                &label,
                &txt,
                &mut self.setup.gears[i],
                GEAR_MIN,
                GEAR_MAX,
            ) {
                changed = true;
            }
            gy += 33.0;
        }
        if ng < MAX_GEARS && ui.button(gx, gy + 2.0, 120.0, 30.0, "+ Add gear") {
            let last = *self.setup.gears.last().unwrap_or(&8.0);
            self.setup.gears.push((last * 1.18).min(GEAR_MAX));
            changed = true;
        }
        if ng > 2 && ui.button(gx + 130.0, gy + 2.0, 140.0, 30.0, "- Remove gear") {
            self.setup.gears.pop();
            changed = true;
        }
        let hue_txt = "";
        if ui.slider(
            "hue",
            430.0,
            650.0,
            w,
            "Paint color",
            hue_txt,
            &mut self.setup.color_hue,
            0.0,
            1.0,
        ) {
            changed = true;
        }

        if changed {
            let keep = self.preview.frame.pos;
            self.preview =
                BikeSim::with_rider(&self.setup, &self.ground, keep.x, self.rider.weight);
            self.prev = Pose::from_sim(&self.preview);
            self.preview.engine_on = false;
        }

        // --- preview
        let (px, py, pw, ph) = (836.0, 84.0, 420.0, 300.0);
        ui.panel(px, py, pw, ph);
        self.draw_preview(ui, px, py, pw, ph);

        // --- stats
        let mut sy = py + ph + 28.0;
        let s = &self.setup;
        let total = s.total_mass(self.rider.weight);
        let stat = |ui: &Ui, y: f32, k: &str, v: String| {
            ui.text(k, px + 4.0, y, 16.0, pal::TEXT_DIM);
            ui.text_right(&v, px + pw - 4.0, y, 16.0, pal::TEXT);
        };
        stat(
            ui,
            sy,
            "Total weight with rider",
            format!("{:.0} kg", total),
        );
        sy += 24.0;
        stat(
            ui,
            sy,
            "Power to weight",
            format!("{:.0} hp per tonne", s.power_hp / total * 1000.0),
        );
        sy += 24.0;
        stat(
            ui,
            sy,
            "Wheelbase",
            format!("{:.2} m", s.front_distance + s.rear_distance),
        );
        sy += 24.0;
        let sag_f = self.preview.wheels[0].compression * 100.0;
        let sag_r = self.preview.wheels[1].compression * 100.0;
        stat(
            ui,
            sy,
            "Sag (front / rear)",
            format!("{:.0}% / {:.0}%", sag_f, sag_r),
        );
        sy += 24.0;
        stat(
            ui,
            sy,
            "Top speed",
            format!("{:.0} km/h", s.gear_top_speed(s.gears.len() - 1)),
        );
        sy += 30.0;
        ui.text_wrapped(
            "Tip: keep the center of gravity low, use all your suspension travel (a clank now and then is fine), and lengthen the rear distance to launch without flipping.",
            px + 4.0,
            sy,
            pw - 8.0,
            14.0,
            pal::TEXT_DIM,
        );

        // --- engine sound
        let ey = 612.0;
        ui.text("Engine sound", px + 4.0, ey, 18.0, pal::ACCENT);
        let (by, bh) = (ey + 12.0, 36.0);
        let sound = self.setup.engine_sound;
        if ui.button(px, by, 40.0, bh, "<") && !modal {
            self.setup.engine_sound = sound.step(-1);
            action = TuneAction::HearEngine(self.setup.engine_sound);
        }
        ui.text_centered(sound.label(), px + 160.0, by + bh * 0.5, 16.0, pal::TEXT);
        if ui.button(px + 280.0, by, 40.0, bh, ">") && !modal {
            self.setup.engine_sound = sound.step(1);
            action = TuneAction::HearEngine(self.setup.engine_sound);
        }
        if ui.button(px + pw - 90.0, by, 90.0, bh, "Hear it") && !modal {
            action = TuneAction::HearEngine(sound);
        }

        if let Some((msg, t)) = &mut self.status {
            ui.text_centered(msg, VW * 0.5, 700.0, 18.0, pal::TEAL);
            *t -= dt;
            if *t <= 0.0 {
                self.status = None;
            }
        }

        if self.confirm_exit {
            ui.panel(VW * 0.5 - 230.0, 240.0, 460.0, 170.0);
            ui.text_centered(
                "Save changes to this bike?",
                VW * 0.5,
                280.0,
                24.0,
                pal::TEXT,
            );
            if ui.button(VW * 0.5 - 210.0, 330.0, 130.0, 44.0, "Save") {
                self.confirm_exit = false;
                if let Some(a) = self.save() {
                    action = a;
                }
            }
            if ui.button(VW * 0.5 - 65.0, 330.0, 130.0, 44.0, "Discard") {
                action = TuneAction::Exit;
            }
            if ui.button(VW * 0.5 + 80.0, 330.0, 130.0, 44.0, "Cancel") {
                self.confirm_exit = false;
            }
        }
        action
    }

    fn draw_preview(&self, ui: &Ui, x: f32, y: f32, w: f32, h: f32) {
        let pose = self
            .prev
            .lerp(&Pose::from_sim(&self.preview), self.accum / TICK);
        draw_bike_box(
            ui,
            (x, y, w, h),
            &pose,
            &self.setup,
            &BikeStyle::new(&self.setup, &self.rider),
            Some(self.preview.frame.pos),
        );
    }
}

/// Draw a bike standing on flat ground (y = 0) inside a UI box.
pub fn draw_bike_box(
    ui: &Ui,
    rect: (f32, f32, f32, f32),
    pose: &Pose,
    setup: &BikeSetup,
    style: &BikeStyle,
    cog: Option<Vec2>,
) {
    let (x, y, w, h) = rect;
    let sx = x * ui.s + ui.ox;
    let sy = y * ui.s + ui.oy;
    let sw = w * ui.s;
    let sh = h * ui.s;
    let width_m = 3.6;
    let height_m = width_m * sh / sw;
    let center = vec2(pose.pos.x, height_m * 0.36);
    let cam = Camera2D {
        target: center,
        zoom: vec2(2.0 / width_m, -2.0 / height_m),
        viewport: Some((
            sx as i32,
            (screen_height() - sy - sh) as i32,
            sw as i32,
            sh as i32,
        )),
        ..Default::default()
    };
    set_camera(&cam);
    let x0 = center.x - width_m;
    draw_rectangle(x0, -2.0, width_m * 2.0, 2.0, pal::rgb(122, 78, 46));
    draw_line(
        x0,
        0.0,
        x0 + width_m * 2.0,
        0.0,
        0.03,
        pal::rgb(214, 168, 112),
    );
    for i in 0..8 {
        let gx = (center.x - 2.0).floor() + i as f32 * 0.5;
        draw_line(gx, 0.0, gx, -0.06, 0.01, pal::rgba(255, 255, 255, 120));
    }
    render::draw_bike(pose, setup, style);
    if let Some(c) = cog {
        draw_circle(c.x, c.y, 0.045, pal::rgb(255, 255, 255));
        draw_circle(c.x, c.y, 0.03, pal::rgb(20, 20, 20));
    }
    set_default_camera();
}
