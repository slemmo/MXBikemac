//! Track editor.
//!
//! Workflow:
//! * Start from an existing track, edit it, save it under a new name.
//! * Draw the surface: press on the track surface and drag. The red pen line
//!   follows the mouse (how quickly is the "edit speed").
//! * Press above or below the surface and drag to scroll; the farther you drag,
//!   the faster it scrolls. Shift-drag moves the whole track up or down.
//! * When the pen reaches the end of a looped track, the end is joined to the
//!   start automatically.
//! * Track Info sets the name, description, length, laps and whether riders
//!   may get back on after a crash.

use crate::render::{self, View};
use crate::track::{Track, MAX_LENGTH, MIN_LENGTH};
use crate::ui::{pal, Ui, VH, VW};
use macroquad::prelude::*;

pub enum EditorAction {
    None,
    Exit,
    TestRide(Track),
    Saved(Track),
}

#[derive(Clone, Copy, PartialEq)]
enum Tool {
    Draw,
    Smooth,
}

#[derive(Clone, Copy, PartialEq)]
enum Drag {
    None,
    Draw,
    Smooth,
    Scroll { start: Vec2 },
    Grab { last: Vec2 },
    Shift { last_y: f32 },
    Minimap,
}

pub struct Editor {
    pub track: Track,
    view: View,
    undo: Vec<Vec<f32>>,
    tool: Tool,
    drag: Drag,
    pen: Vec2,
    info_open: bool,
    confirm_exit: bool,
    status: Option<(String, f32)>,
    pub edit_speed: f32,
    dirty: bool,
    builtin_names: Vec<String>,
}

const TOP: f32 = 64.0;
const BOTTOM: f32 = VH - 104.0;

impl Editor {
    pub fn new(track: Track, edit_speed: f32, builtin_names: Vec<String>) -> Editor {
        let y = track.height(20.0);
        Editor {
            view: View {
                center: vec2(20.0, y + 3.0),
                width: 70.0,
            },
            track,
            undo: Vec::new(),
            tool: Tool::Draw,
            drag: Drag::None,
            pen: Vec2::ZERO,
            info_open: false,
            confirm_exit: false,
            status: Some((
                "Press on the track surface and drag to draw. Drag above/below it to scroll."
                    .into(),
                6.0,
            )),
            edit_speed,
            dirty: false,
            builtin_names,
        }
    }

    fn push_undo(&mut self) {
        self.undo.push(self.track.heights.clone());
        if self.undo.len() > 60 {
            self.undo.remove(0);
        }
        self.dirty = true;
    }

    fn say(&mut self, s: &str) {
        self.status = Some((s.to_string(), 4.0));
    }

    fn index(&self, i: i64) -> Option<usize> {
        let n = self.track.heights.len() as i64;
        if self.track.looped {
            Some(i.rem_euclid(n) as usize)
        } else if i >= 0 && i < n {
            Some(i as usize)
        } else {
            None
        }
    }

    /// Lay the pen line from a to b into the height field.
    fn stroke(&mut self, a: Vec2, b: Vec2) {
        let sp = self.track.spacing;
        let (lo, hi) = if a.x <= b.x { (a, b) } else { (b, a) };
        let i0 = (lo.x / sp).ceil() as i64;
        let i1 = (hi.x / sp).floor() as i64;
        for i in i0..=i1 {
            let x = i as f32 * sp;
            let t = if (hi.x - lo.x).abs() < 1e-5 {
                1.0
            } else {
                (x - lo.x) / (hi.x - lo.x)
            };
            let y = lo.y + (hi.y - lo.y) * t;
            if let Some(k) = self.index(i) {
                self.track.heights[k] = y.clamp(-200.0, 400.0);
            }
        }
    }

    /// When the pen lifts, ease the new line back into the old surface ahead of it.
    fn blend_after_pen(&mut self, meters: f32) {
        let sp = self.track.spacing;
        let i0 = (self.pen.x / sp).ceil() as i64;
        let n = (meters / sp) as i64;
        for j in 0..n {
            let i = i0 + j;
            let t = (j + 1) as f32 / (n + 1) as f32;
            let s = t * t * (3.0 - 2.0 * t);
            if let Some(k) = self.index(i) {
                let old = self.track.heights[k];
                self.track.heights[k] = self.pen.y + (old - self.pen.y) * s;
            }
        }
    }

    fn smooth_at(&mut self, x: f32, radius: f32, dt: f32) {
        let sp = self.track.spacing;
        let c = (x / sp).round() as i64;
        let r = (radius / sp) as i64;
        let old: Vec<(i64, f32)> = ((c - r - 2)..=(c + r + 2))
            .map(|i| (i, self.track.sample(i)))
            .collect();
        let get = |i: i64| {
            old.iter()
                .find(|(k, _)| *k == i)
                .map(|(_, v)| *v)
                .unwrap_or(0.0)
        };
        for i in (c - r)..=(c + r) {
            let avg =
                (get(i - 2) + get(i - 1) * 2.0 + get(i) * 2.0 + get(i + 1) * 2.0 + get(i + 2))
                    / 8.0;
            let w = 1.0 - ((i - c) as f32 / (r as f32 + 1.0)).abs();
            let k = (dt * 12.0 * w).min(1.0);
            if let Some(idx) = self.index(i) {
                self.track.heights[idx] += (avg - self.track.heights[idx]) * k;
            }
        }
    }

    pub fn update(&mut self, ui: &mut Ui) -> EditorAction {
        let dt = get_frame_time().min(0.1);
        let (mx, my) = mouse_position();
        let mouse_s = vec2(mx, my);
        let mouse_w = self.view.to_world(mouse_s);

        // --- draw world
        clear_background(pal::BG);
        render::draw_backdrop(&self.view);
        set_camera(&self.view.camera());
        self.draw_grid();
        render::draw_track_markers(&self.track, &self.view);
        render::draw_terrain(&self.track, &self.view);
        self.draw_red_line();
        if self.drag == Drag::Draw {
            draw_circle(self.pen.x, self.pen.y, self.view.width / 180.0, pal::RED);
            draw_line(
                self.pen.x,
                self.pen.y,
                mouse_w.x,
                mouse_w.y,
                self.view.width / 600.0,
                pal::rgba(255, 255, 255, 120),
            );
        }
        set_default_camera();

        // --- UI
        ui.begin();
        let mut action = EditorAction::None;
        let modal = self.info_open || self.confirm_exit;
        let in_world = !modal && ui.mouse.y > TOP && ui.mouse.y < BOTTOM;

        self.draw_height_labels(ui);
        ui.fill(
            ui.full_rect().x,
            0.0,
            ui.full_rect().w,
            TOP - 6.0,
            pal::PANEL,
        );
        let mut x = 12.0;
        let mut btn = |ui: &mut Ui, w: f32, label: &str, sel: bool| -> bool {
            let r = ui.button_sel(x, 10.0, w, 38.0, label, sel);
            x += w + 8.0;
            r
        };
        if btn(ui, 120.0, "Track Info", self.info_open) && !modal {
            self.info_open = true;
        }
        if btn(ui, 80.0, "Draw", self.tool == Tool::Draw) {
            self.tool = Tool::Draw;
        }
        if btn(ui, 90.0, "Smooth", self.tool == Tool::Smooth) {
            self.tool = Tool::Smooth;
        }
        if btn(ui, 110.0, "Join Ends", false) && !modal {
            if self.track.looped {
                self.push_undo();
                self.track.close_loop(20.0);
                self.say("Blended the end of the track into the start.");
            } else {
                self.say("Open tracks don't loop: turn on Looped in Track Info first.");
            }
        }
        if btn(ui, 80.0, "Undo", false) && !modal {
            self.do_undo();
        }
        // edit speed preference
        let sx = x + 6.0;
        let spd = format!("{:.1}x", self.edit_speed);
        ui.slider(
            "edit_speed",
            sx,
            10.0,
            150.0,
            "Edit speed",
            &spd,
            &mut self.edit_speed,
            0.2,
            3.0,
        );
        x = sx + 170.0;
        let mut btn2 = |ui: &mut Ui, w: f32, label: &str| -> bool {
            let r = ui.button(x, 10.0, w, 38.0, label);
            x += w + 8.0;
            r
        };
        if btn2(ui, 120.0, "Test Ride") && !modal {
            action = EditorAction::TestRide(self.track.clone());
        }
        if btn2(ui, 80.0, "Save") && !modal {
            if let Some(a) = self.save() {
                action = a;
            }
        }
        if btn2(ui, 80.0, "Done") && !modal {
            if self.dirty {
                self.confirm_exit = true;
            } else {
                action = EditorAction::Exit;
            }
        }

        // bottom: minimap + status
        self.draw_minimap(ui, in_world || self.drag == Drag::Minimap);
        let status = self
            .status
            .as_ref()
            .map(|(s, _)| s.clone())
            .unwrap_or_else(|| {
                format!(
                    "{}  ·  {:.0} m  ·  {} lap{}  ·  x {:.1} m, height {:.1} m   (wheel: zoom, right-drag: pan, Shift-drag: move all, Cmd/Ctrl+Z: undo)",
                    self.track.name,
                    self.track.length(),
                    self.track.laps(),
                    if self.track.laps() == 1 { "" } else { "s" },
                    mouse_w.x,
                    mouse_w.y
                )
            });
        ui.text(&status, 16.0, BOTTOM - 10.0, 16.0, pal::TEXT);
        if let Some((_, t)) = &mut self.status {
            *t -= dt;
            if *t <= 0.0 {
                self.status = None;
            }
        }

        // --- world interaction
        if !modal && !ui.typing() {
            self.handle_world_input(ui, in_world, mouse_s, mouse_w, dt);
            let undo_key = is_key_down(KeyCode::LeftControl)
                || is_key_down(KeyCode::RightControl)
                || is_key_down(KeyCode::LeftSuper)
                || is_key_down(KeyCode::RightSuper);
            if undo_key && is_key_pressed(KeyCode::Z) {
                self.do_undo();
            }
            if is_key_pressed(KeyCode::Escape) {
                if self.dirty {
                    self.confirm_exit = true;
                } else {
                    action = EditorAction::Exit;
                }
            }
        }

        if self.info_open {
            self.info_dialog(ui);
        }
        if self.confirm_exit {
            ui.panel(VW * 0.5 - 230.0, 240.0, 460.0, 170.0);
            ui.text_centered(
                "Save changes to this track?",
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
                action = EditorAction::Exit;
            }
            if ui.button(VW * 0.5 + 80.0, 330.0, 130.0, 44.0, "Cancel") {
                self.confirm_exit = false;
            }
        }
        action
    }

    fn do_undo(&mut self) {
        if let Some(h) = self.undo.pop() {
            self.track.heights = h;
            self.say("Undone.");
        }
    }

    fn save(&mut self) -> Option<EditorAction> {
        let name = self.track.name.trim().to_string();
        if name.is_empty()
            || self
                .builtin_names
                .iter()
                .any(|b| b.eq_ignore_ascii_case(&name))
        {
            self.info_open = true;
            self.say("Give your track its own name before saving.");
            return None;
        }
        self.track.name = name;
        match crate::storage::save_track(&self.track) {
            Ok(p) => {
                self.dirty = false;
                self.say(&format!("Saved to {}", p.display()));
                Some(EditorAction::Saved(self.track.clone()))
            }
            Err(e) => {
                self.say(&format!("Could not save: {}", e));
                None
            }
        }
    }

    fn handle_world_input(
        &mut self,
        ui: &mut Ui,
        in_world: bool,
        mouse_s: Vec2,
        mouse_w: Vec2,
        dt: f32,
    ) {
        // zoom with wheel around the pointer
        if in_world && ui.wheel.abs() > 0.0 {
            let f = if ui.wheel > 0.0 { 0.85 } else { 1.0 / 0.85 };
            let before = mouse_w;
            self.view.width = (self.view.width * f).clamp(12.0, 600.0);
            let after = self.view.to_world(mouse_s);
            self.view.center += before - after;
        }
        // keyboard pan
        let pan = self.view.width * 0.8 * dt;
        if is_key_down(KeyCode::Left) {
            self.view.center.x -= pan;
        }
        if is_key_down(KeyCode::Right) {
            self.view.center.x += pan;
        }
        if is_key_down(KeyCode::Up) {
            self.view.center.y += pan;
        }
        if is_key_down(KeyCode::Down) {
            self.view.center.y -= pan;
        }
        let shift = is_key_down(KeyCode::LeftShift) || is_key_down(KeyCode::RightShift);

        if in_world && !ui.over_widget && is_mouse_button_pressed(MouseButton::Left) {
            let surface = self.track.height(mouse_w.x);
            let near = (mouse_w.y - surface).abs() < (self.view.width / 45.0).max(0.8);
            if shift {
                self.push_undo();
                self.drag = Drag::Shift { last_y: mouse_w.y };
            } else if self.tool == Tool::Smooth {
                self.push_undo();
                self.drag = Drag::Smooth;
            } else if near {
                self.push_undo();
                self.pen = vec2(mouse_w.x, surface);
                self.drag = Drag::Draw;
            } else {
                self.drag = Drag::Scroll { start: mouse_s };
            }
        }
        if in_world
            && (is_mouse_button_pressed(MouseButton::Right)
                || is_mouse_button_pressed(MouseButton::Middle))
        {
            self.drag = Drag::Grab { last: mouse_s };
        }
        let any_down = is_mouse_button_down(MouseButton::Left)
            || is_mouse_button_down(MouseButton::Right)
            || is_mouse_button_down(MouseButton::Middle);
        if !any_down {
            if self.drag == Drag::Draw {
                self.blend_after_pen(3.0);
            }
            self.drag = Drag::None;
            return;
        }
        match self.drag {
            Drag::Draw => {
                // the pen chases the pointer at the edit speed
                let rate = 6.0 * self.edit_speed;
                let k = (rate * dt).min(1.0);
                let old = self.pen;
                let mut new = old + (mouse_w - old) * k;
                // limit how far the pen can move per frame so the line stays smooth
                let max_step = self.view.width * 0.02 * self.edit_speed.max(0.5);
                let d = new - old;
                if d.length() > max_step {
                    new = old + d.normalize() * max_step;
                }
                let len = self.track.length();
                if self.track.looped && (new.x >= len && old.x < len || new.x < 0.0 && old.x >= 0.0)
                {
                    // reached the end: join it to the start
                    let edge = if new.x >= len { len - 0.01 } else { 0.0 };
                    let t = (edge - old.x) / (new.x - old.x);
                    self.stroke(old, old + (new - old) * t);
                    self.track.close_loop(15.0);
                    self.drag = Drag::None;
                    self.say("Reached the end of the track: joined it to the start.");
                    return;
                }
                if !self.track.looped {
                    new.x = new.x.clamp(0.0, len - self.track.spacing);
                }
                self.stroke(old, new);
                self.pen = new;
                // keep the pen on screen
                let edge = self.view.width * 0.35;
                if self.pen.x > self.view.center.x + edge {
                    self.view.center.x +=
                        (self.pen.x - self.view.center.x - edge) * (dt * 4.0).min(1.0);
                } else if self.pen.x < self.view.center.x - edge {
                    self.view.center.x +=
                        (self.pen.x - self.view.center.x + edge) * (dt * 4.0).min(1.0);
                }
            }
            Drag::Smooth => {
                let r = (self.view.width / 40.0).max(1.5);
                self.smooth_at(mouse_w.x, r, dt);
            }
            Drag::Scroll { start } => {
                // farther drag = faster scroll
                let d = mouse_s - start;
                let ppm = screen_width() / self.view.width;
                self.view.center += vec2(d.x, -d.y) / ppm * dt * 3.0;
            }
            Drag::Grab { last } => {
                let ppm = screen_width() / self.view.width;
                let d = mouse_s - last;
                self.view.center -= vec2(d.x, -d.y) / ppm;
                self.drag = Drag::Grab { last: mouse_s };
            }
            Drag::Shift { last_y } => {
                let dy = mouse_w.y - last_y;
                for h in &mut self.track.heights {
                    *h += dy;
                }
                self.drag = Drag::Shift { last_y: mouse_w.y };
            }
            Drag::Minimap | Drag::None => {}
        }
    }

    fn draw_grid(&self) {
        let lo = self.view.min();
        let hi = self.view.max();
        let step = if self.view.width > 300.0 {
            50.0
        } else if self.view.width > 100.0 {
            10.0
        } else {
            5.0
        };
        let t = self.view.width / 900.0;
        let mut x = (lo.x / step).floor() * step;
        while x < hi.x {
            draw_line(x, lo.y, x, hi.y, t, pal::rgba(255, 255, 255, 40));
            x += step;
        }
        let mut y = (lo.y / step).floor() * step;
        while y < hi.y {
            draw_line(
                lo.x,
                y,
                hi.x,
                y,
                t,
                pal::rgba(255, 255, 255, if y == 0.0 { 90 } else { 30 }),
            );
            y += step;
        }
        // shade beyond the ends of an open track
        if !self.track.looped {
            let len = self.track.length();
            if lo.x < 0.0 {
                draw_rectangle(lo.x, lo.y, -lo.x, hi.y - lo.y, pal::rgba(0, 0, 0, 70));
            }
            if hi.x > len {
                draw_rectangle(len, lo.y, hi.x - len, hi.y - lo.y, pal::rgba(0, 0, 0, 70));
            }
        }
    }

    fn draw_red_line(&self) {
        let lo = self.view.min();
        let hi = self.view.max();
        let sp = self.track.spacing;
        let i0 = (lo.x / sp).floor() as i64 - 1;
        let i1 = (hi.x / sp).ceil() as i64 + 1;
        let step = (((self.view.width / 900.0) / sp).ceil() as i64).max(1);
        let t = (self.view.width / 320.0).max(0.06);
        let mut i = i0;
        while i < i1 {
            let a = self.track.vertex(i);
            let b = self.track.vertex(i + step);
            draw_line(a.x, a.y, b.x, b.y, t, pal::RED);
            i += step;
        }
    }

    fn draw_height_labels(&self, ui: &Ui) {
        let lo = self.view.min();
        let hi = self.view.max();
        let step = if self.view.width > 300.0 {
            50.0
        } else if self.view.width > 100.0 {
            10.0
        } else {
            5.0
        };
        let mut x = (lo.x / step).floor() * step;
        while x < hi.x {
            let p = self.view.to_screen(vec2(x, lo.y));
            let vx = (p.x - ui.ox) / ui.s;
            ui.text(
                &format!("{:.0} m", x),
                vx + 3.0,
                BOTTOM - 30.0,
                13.0,
                pal::rgba(255, 255, 255, 160),
            );
            x += step;
        }
    }

    fn draw_minimap(&mut self, ui: &mut Ui, allow: bool) {
        let (x, y, w, h) = (16.0, VH - 92.0, VW - 32.0, 78.0);
        ui.panel(x, y, w, h);
        let n = self.track.heights.len();
        let (mut mn, mut mx) = (f32::MAX, f32::MIN);
        for v in &self.track.heights {
            mn = mn.min(*v);
            mx = mx.max(*v);
        }
        let range = (mx - mn).max(4.0);
        let len = self.track.length();
        let to = |i: usize, v: f32| -> Vec2 {
            vec2(
                x + 8.0 + (w - 16.0) * i as f32 / n as f32,
                y + h - 8.0 - (h - 16.0) * (v - mn) / range,
            )
        };
        let step = (n / 600).max(1);
        let mut i = 0;
        while i + step < n {
            let a = to(i, self.track.heights[i]);
            let b = to(i + step, self.track.heights[i + step]);
            ui.line(a.x, a.y, b.x, b.y, 2.0, pal::ACCENT);
            i += step;
        }
        // view window
        let half = self.view.width * 0.5;
        let c = if self.track.looped {
            self.view.center.x.rem_euclid(len)
        } else {
            self.view.center.x
        };
        let a = ((c - half) / len).clamp(0.0, 1.0);
        let b = ((c + half) / len).clamp(0.0, 1.0);
        let vx0 = x + 8.0 + (w - 16.0) * a;
        let vw = ((b - a) * (w - 16.0)).max(4.0);
        ui.stroke(vx0, y + 4.0, vw, h - 8.0, 2.0, pal::TEXT);
        if allow && ui.hit(x, y, w, h) && ui.pressed {
            self.drag = Drag::Minimap;
        }
        if self.drag == Drag::Minimap && ui.down {
            let t = ((ui.mouse.x - x - 8.0) / (w - 16.0)).clamp(0.0, 1.0);
            self.view.center.x = t * len;
            self.view.center.y = self.track.height(self.view.center.x) + self.view.height() * 0.15;
        }
    }

    fn info_dialog(&mut self, ui: &mut Ui) {
        let (x, y, w, h) = (VW * 0.5 - 300.0, 110.0, 600.0, 470.0);
        ui.panel(x, y, w, h);
        ui.text("Track Info", x + 24.0, y + 40.0, 28.0, pal::ACCENT);
        ui.text("Name", x + 24.0, y + 80.0, 16.0, pal::TEXT_DIM);
        let mut name = self.track.name.clone();
        if ui.text_field("ti_name", x + 24.0, y + 88.0, w - 48.0, 36.0, &mut name, 40) {
            self.track.name = name;
            self.dirty = true;
        }
        ui.text(
            "Description riders see when they pick the track",
            x + 24.0,
            y + 148.0,
            16.0,
            pal::TEXT_DIM,
        );
        let mut desc = self.track.description.clone();
        if ui.text_field(
            "ti_desc",
            x + 24.0,
            y + 156.0,
            w - 48.0,
            36.0,
            &mut desc,
            160,
        ) {
            self.track.description = desc;
            self.dirty = true;
        }
        // length
        let ly = y + 220.0;
        ui.text(
            &format!("Length: {:.0} m", self.track.length()),
            x + 24.0,
            ly + 26.0,
            20.0,
            pal::TEXT,
        );
        if ui.button(x + 300.0, ly, 60.0, 36.0, "-50") {
            self.push_undo();
            let l = (self.track.length() - 50.0).max(MIN_LENGTH);
            self.track.set_length(l);
        }
        if ui.button(x + 370.0, ly, 60.0, 36.0, "+50") {
            self.push_undo();
            let l = (self.track.length() + 50.0).min(MAX_LENGTH);
            self.track.set_length(l);
        }
        // laps
        let ly = y + 270.0;
        ui.text(
            &format!("Laps: {}", self.track.laps()),
            x + 24.0,
            ly + 26.0,
            20.0,
            pal::TEXT,
        );
        if ui.button(x + 300.0, ly, 60.0, 36.0, "-") && self.track.laps > 1 {
            self.track.laps -= 1;
            self.dirty = true;
        }
        if ui.button(x + 370.0, ly, 60.0, 36.0, "+") && self.track.laps < 20 {
            self.track.laps += 1;
            self.dirty = true;
        }
        let ly = y + 320.0;
        if ui.toggle(
            x + 24.0,
            ly,
            270.0,
            38.0,
            "Get back on after crash",
            &mut self.track.allow_remount,
        ) {
            self.dirty = true;
        }
        if ui.toggle(
            x + 306.0,
            ly,
            270.0,
            38.0,
            "Looped (laps)",
            &mut self.track.looped,
        ) {
            self.dirty = true;
        }
        ui.text_wrapped(
            "Hill climbs and trials usually don't allow getting back on. Open (non-looped) tracks are ridden once, start to finish.",
            x + 24.0,
            y + 390.0,
            w - 48.0,
            15.0,
            pal::TEXT_DIM,
        );
        if ui.button(x + w - 144.0, y + h - 54.0, 120.0, 40.0, "Close") {
            self.info_open = false;
        }
    }
}
