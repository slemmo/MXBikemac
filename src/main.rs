//! MX Bike: a side-view dirt bike physics game with a bike builder and a
//! mouse-drawn track editor.

mod audio;
mod bike;
mod controls;
mod editor;
mod grip;
mod physics;
mod race;
mod render;
mod roost;
mod storage;
mod track;
mod tune;
mod ui;

use audio::Audio;
use bike::BikeSetup;
use controls::{Action, ACTIONS, SLOTS};
use editor::{Editor, EditorAction};
use macroquad::color::hsl_to_rgb;
use macroquad::prelude::*;
use physics::{autopilot, BikeSim, TICK};
use race::{draw_top_ten, fmt_time, Race, RaceAction};
use render::{BikeStyle, Pose, View};
use storage::{BikeEntry, Physics, Rider, Settings, TrackEntry};
use track::Track;
use tune::{draw_bike_box, Tune, TuneAction};
use ui::{pal, Ui, VH, VW};

const TITLE: &str = "MX Bike";

fn window_conf() -> Conf {
    Conf {
        window_title: TITLE.to_string(),
        window_width: 1280,
        window_height: 720,
        high_dpi: true,
        sample_count: 4,
        window_resizable: true,
        ..Default::default()
    }
}

/// Where to go when a race ends.
enum Back {
    Menu,
    Editor(Box<Editor>),
    Tune(Box<Tune>),
}

enum Screen {
    Menu,
    TrackSelect,
    BikeSelect,
    Options,
    Controls,
    Riders,
    TopTen,
    Race(Box<Race>, Back),
    Editor(Box<Editor>),
    Tune(Box<Tune>),
}

struct Demo {
    track: Track,
    sim: BikeSim,
    setup: BikeSetup,
    accum: f32,
    view: View,
    prev: Pose,
    pub rider: Rider,
}

impl Demo {
    fn new(track: Track) -> Demo {
        let setup = BikeSetup::default();
        let sim = BikeSim::new(&setup, &track, 30.0);
        Demo {
            prev: Pose::from_sim(&sim),
            rider: Rider::default(),
            view: View {
                center: sim.frame.pos,
                width: 30.0,
            },
            track,
            sim,
            setup,
            accum: 0.0,
        }
    }

    fn update_and_draw(&mut self) {
        let dt = get_frame_time().min(0.1);
        self.accum += dt;
        while self.accum >= TICK {
            let (t, b) = autopilot(&self.sim, &self.track, 0.75);
            self.sim.lean_input = physics::autopilot_lean(&self.sim, &self.track);
            self.sim.throttle = t;
            self.sim.brake = b;
            self.prev = Pose::from_sim(&self.sim);
            self.sim.tick(&self.track);
            if self.sim.crashed
                && self
                    .sim
                    .rider
                    .as_ref()
                    .map(|r| r.vel.length() < 0.5)
                    .unwrap_or(true)
            {
                self.sim.remount(&self.track);
            }
            self.accum -= TICK;
        }
        self.sim.events.clear();
        let target = self.sim.frame.pos + vec2(6.0, 1.0);
        self.view.center += (target - self.view.center) * (dt * 3.0).min(1.0);
        clear_background(pal::BG);
        render::draw_backdrop(&self.view);
        set_camera(&self.view.camera());
        render::draw_track_markers(&self.track, &self.view);
        render::draw_terrain(&self.track, &self.view);
        render::draw_bike(
            &self
                .prev
                .lerp(&Pose::from_sim(&self.sim), self.accum / TICK),
            &self.setup,
            &BikeStyle::new(&self.setup, &self.rider),
        );
        set_default_camera();
    }
}

struct App {
    ui: Ui,
    audio: Audio,
    settings: Settings,
    tracks: Vec<TrackEntry>,
    bikes: Vec<BikeEntry>,
    track_idx: usize,
    bike_idx: usize,
    riders: Vec<Rider>,
    rider_idx: usize,
    rider_edit: Rider,
    top_ten_idx: usize,
    status: Option<(String, f32)>,
    screen: Screen,
    demo: Demo,
    list_scroll: f32,
    /// Track/bike list: the row the arrow keys have highlighted.
    list_cursor: usize,
    /// Track/bike list: set when the list opens, so it scrolls to the
    /// current pick on its first frame.
    list_reveal: bool,
    /// Track/bike list: grab offset while the scrollbar thumb is dragged.
    list_drag: Option<f32>,
    /// Keyboard controls screen: the slot waiting for a key press.
    capture: Option<(Action, usize)>,
    controls_msg: Option<String>,
    quit: bool,
}

impl App {
    fn new(audio: Audio, settings: Settings) -> App {
        storage::set_data_dir(settings.data_folder.as_ref().map(std::path::PathBuf::from));
        let riders = storage::all_riders();
        let rider_idx = riders
            .iter()
            .position(|r| r.name == settings.rider)
            .unwrap_or(0);
        let tracks = storage::all_tracks();
        let bikes = storage::all_bikes();
        let track_idx = tracks
            .iter()
            .position(|t| t.track.name == settings.track)
            .unwrap_or(0);
        let bike_idx = bikes
            .iter()
            .position(|b| b.bike.name == settings.bike)
            .unwrap_or(0);
        let mut demo = Demo::new(tracks[0].track.clone());
        demo.rider = riders[rider_idx].clone();
        demo.sim.modern = settings.physics.is_modern();
        App {
            rider_edit: riders[rider_idx].clone(),
            riders,
            rider_idx,
            top_ten_idx: track_idx,
            status: None,
            ui: Ui::new(),
            audio,
            settings,
            tracks,
            bikes,
            track_idx,
            bike_idx,
            screen: Screen::Menu,
            demo,
            list_scroll: 0.0,
            list_cursor: 0,
            list_reveal: true,
            list_drag: None,
            capture: None,
            controls_msg: None,
            quit: false,
        }
    }

    fn track(&self) -> &Track {
        &self.tracks[self.track_idx].track
    }
    fn bike(&self) -> &BikeSetup {
        &self.bikes[self.bike_idx].bike
    }
    fn rider(&self) -> &Rider {
        &self.riders[self.rider_idx]
    }

    fn new_race(&self, track: Track, bike: BikeSetup, ghosts: bool, test: bool) -> Race {
        let mut r = Race::new(
            track,
            bike,
            self.rider().clone(),
            self.settings.auto_shift,
            ghosts,
            test,
        );
        r.zoom = self.settings.race_zoom.clamp(0.4, 3.0);
        r.sim.modern = self.settings.physics.is_modern();
        r.controls = self.settings.controls.clone();
        r
    }

    fn reload_all(&mut self) {
        let (t, b, r) = (
            self.track().name.clone(),
            self.bike().name.clone(),
            self.rider().name.clone(),
        );
        self.reload_tracks(&t);
        self.reload_bikes(&b);
        self.reload_riders(&r);
    }

    fn reload_riders(&mut self, select: &str) {
        self.riders = storage::all_riders();
        self.rider_idx = self
            .riders
            .iter()
            .position(|r| r.name == select)
            .unwrap_or(0);
        self.rider_edit = self.rider().clone();
        self.demo.rider = self.rider().clone();
        self.remember();
    }

    fn builtin_track_names(&self) -> Vec<String> {
        self.tracks
            .iter()
            .filter(|t| t.builtin)
            .map(|t| t.track.name.clone())
            .collect()
    }
    fn builtin_bike_names(&self) -> Vec<String> {
        self.bikes
            .iter()
            .filter(|b| b.builtin)
            .map(|b| b.bike.name.clone())
            .collect()
    }

    fn remember(&mut self) {
        self.settings.track = self.track().name.clone();
        self.settings.bike = self.bike().name.clone();
        self.settings.rider = self.rider().name.clone();
        storage::save_settings(&self.settings);
    }

    fn reload_tracks(&mut self, select: &str) {
        self.tracks = storage::all_tracks();
        self.track_idx = self
            .tracks
            .iter()
            .rposition(|t| t.track.name == select)
            .unwrap_or(0);
        self.remember();
    }

    fn reload_bikes(&mut self, select: &str) {
        self.bikes = storage::all_bikes();
        self.bike_idx = self
            .bikes
            .iter()
            .rposition(|b| b.bike.name == select)
            .unwrap_or(0);
        self.remember();
    }

    fn frame(&mut self) {
        let screen = std::mem::replace(&mut self.screen, Screen::Menu);
        self.screen = match screen {
            Screen::Menu => self.menu(),
            Screen::TrackSelect => self.track_select(),
            Screen::BikeSelect => self.bike_select(),
            Screen::Options => self.options(),
            Screen::Controls => self.controls_screen(),
            Screen::Riders => self.riders_screen(),
            Screen::TopTen => self.top_ten_screen(),
            Screen::Race(mut race, back) => match race.update(&mut self.ui, &mut self.audio) {
                RaceAction::None => {
                    self.settings.race_zoom = race.zoom;
                    Screen::Race(race, back)
                }
                RaceAction::Exit => match {
                    storage::save_settings(&self.settings);
                    back
                } {
                    Back::Menu => Screen::Menu,
                    Back::Editor(e) => Screen::Editor(e),
                    Back::Tune(t) => Screen::Tune(t),
                },
            },
            Screen::Editor(mut ed) => {
                self.settings.edit_speed = ed.edit_speed;
                match ed.update(&mut self.ui) {
                    EditorAction::None => Screen::Editor(ed),
                    EditorAction::Exit => {
                        storage::save_settings(&self.settings);
                        Screen::Menu
                    }
                    EditorAction::TestRide(t) => {
                        let race = self.new_race(t, self.bike().clone(), false, true);
                        Screen::Race(Box::new(race), Back::Editor(ed))
                    }
                    EditorAction::Saved(t) => {
                        self.reload_tracks(&t.name);
                        Screen::Editor(ed)
                    }
                }
            }
            Screen::Tune(mut tu) => {
                self.audio.update_preview();
                let action = tu.update(&mut self.ui);
                if matches!(action, TuneAction::Exit | TuneAction::TestRide(_)) {
                    self.audio.stop_preview();
                }
                match action {
                    TuneAction::None => Screen::Tune(tu),
                    TuneAction::Exit => Screen::Menu,
                    TuneAction::TestRide(b) => {
                        let race = self.new_race(self.track().clone(), b, false, true);
                        Screen::Race(Box::new(race), Back::Tune(tu))
                    }
                    TuneAction::Saved(b) => {
                        self.reload_bikes(&b.name);
                        Screen::Tune(tu)
                    }
                    TuneAction::HearEngine(kind) => {
                        self.audio.preview(kind);
                        Screen::Tune(tu)
                    }
                }
            }
        };
    }

    fn menu(&mut self) -> Screen {
        self.demo.update_and_draw();
        let bike_names = self.builtin_bike_names();
        let track_names = self.builtin_track_names();
        let ui = &mut self.ui;
        ui.begin();
        let full = ui.full_rect();
        ui.fill(
            full.x,
            full.y,
            470.0 - full.x,
            full.h,
            pal::rgba(16, 20, 28, 215),
        );
        ui.text("MX", 48.0, 150.0, 80.0, pal::ACCENT);
        ui.text(
            "BIKE",
            48.0 + ui.text_width("MX ", 80.0),
            150.0,
            80.0,
            pal::TEXT,
        );
        ui.text(
            "dirt bike physics, builder & track editor",
            50.0,
            192.0,
            16.0,
            pal::TEXT_DIM,
        );

        let tr = &self.tracks[self.track_idx];
        let bk = &self.bikes[self.bike_idx];
        let rider_name = self.riders[self.rider_idx].name.clone();
        let mut y = 222.0;
        let x = 48.0;
        let w = 370.0;
        let mut next = None;
        let mut go_race = false;
        let mut go_tune = None;
        if ui.button(x, y, w, 56.0, "Ride") {
            go_race = true;
        }
        y += 68.0;
        if ui.button(x, y, w, 44.0, &format!("Track: {}", tr.track.name)) {
            self.list_cursor = self.track_idx;
            self.list_reveal = true;
            self.list_drag = None;
            next = Some(Screen::TrackSelect);
        }
        y += 54.0;
        if ui.button(x, y, w, 44.0, &format!("Bike: {}", bk.bike.name)) {
            self.list_cursor = self.bike_idx;
            self.list_reveal = true;
            self.list_drag = None;
            next = Some(Screen::BikeSelect);
        }
        y += 54.0;
        if ui.button(x, y, w, 44.0, &format!("Rider: {}", rider_name)) {
            next = Some(Screen::Riders);
        }
        y += 54.0;
        if ui.button(x, y, 180.0, 44.0, "Bike Builder") {
            let mut b = bk.bike.clone();
            if bk.builtin {
                b.name = format!("My {}", b.name);
            }
            go_tune = Some(b);
        }
        if ui.button(x + 190.0, y, 180.0, 44.0, "Track Editor") {
            let mut t = tr.track.clone();
            if tr.builtin {
                t.name = format!("My {}", t.name);
            }
            next = Some(Screen::Editor(Box::new(Editor::new(
                t,
                self.settings.edit_speed,
                track_names,
            ))));
        }
        y += 54.0;
        if ui.button(x, y, 180.0, 44.0, "Top Ten") {
            self.top_ten_idx = self.track_idx;
            next = Some(Screen::TopTen);
        }
        if ui.button(x + 190.0, y, 180.0, 44.0, "Options") {
            next = Some(Screen::Options);
        }
        y += 54.0;
        if ui.button(x, y, w, 44.0, "Quit") || (is_key_pressed(KeyCode::Q) && !ui.typing()) {
            self.quit = true;
        }
        ui.text(
            &format!("Game files: {}", storage::data_dir().display()),
            48.0,
            VH - 24.0,
            12.0,
            pal::TEXT_DIM,
        );
        if is_key_pressed(KeyCode::Enter) {
            go_race = true;
        }
        if go_race {
            let race = self.new_race(
                self.track().clone(),
                self.bike().clone(),
                self.settings.ghosts,
                false,
            );
            next = Some(Screen::Race(Box::new(race), Back::Menu));
        }
        if let Some(b) = go_tune {
            next = Some(Screen::Tune(Box::new(Tune::new(
                b,
                bike_names,
                self.rider().clone(),
            ))));
        }
        next.unwrap_or(Screen::Menu)
    }

    /// A scrollable list of tracks or bikes. Scroll with the mouse wheel or
    /// trackpad, the scrollbar, or the keys (Up/Down, Page Up/Down,
    /// Home/End); Enter picks the highlighted row.
    fn list_screen(
        &mut self,
        title: &str,
        items: Vec<(String, String, bool)>,
        selected: usize,
    ) -> (Option<usize>, bool) {
        clear_background(pal::BG);
        let ui = &mut self.ui;
        ui.begin();
        ui.text(title, 48.0, 70.0, 40.0, pal::ACCENT);
        let mut picked = None;
        let n = items.len();
        let row_h = 74.0;
        let top = 100.0;
        let list_h = VH - top - 90.0;
        let visible = ((list_h / row_h).floor() as usize).max(1);
        let max_scroll = n.saturating_sub(visible) as f32;
        let scrollable = max_scroll > 0.0;
        let bar_w = if scrollable { 22.0 } else { 0.0 };
        let row_w = VW - 96.0 - if scrollable { bar_w + 12.0 } else { 0.0 };
        let bar_x = 48.0 + row_w + 12.0;
        let bar_h = visible as f32 * row_h - 8.0;
        let mut cursor = self.list_cursor.min(n.saturating_sub(1));
        let mut reveal = std::mem::take(&mut self.list_reveal);

        // keyboard: move the highlight, keep it in view
        let page = visible.saturating_sub(1).max(1);
        if n > 0 && !ui.typing() {
            let old = cursor;
            if is_key_pressed(KeyCode::Down) {
                cursor = (cursor + 1).min(n - 1);
            }
            if is_key_pressed(KeyCode::Up) {
                cursor = cursor.saturating_sub(1);
            }
            if is_key_pressed(KeyCode::PageDown) {
                cursor = (cursor + page).min(n - 1);
            }
            if is_key_pressed(KeyCode::PageUp) {
                cursor = cursor.saturating_sub(page);
            }
            if is_key_pressed(KeyCode::Home) {
                cursor = 0;
            }
            if is_key_pressed(KeyCode::End) {
                cursor = n - 1;
            }
            if cursor != old {
                reveal = true;
            }
            if is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::KpEnter) {
                picked = Some(cursor);
            }
        }

        // mouse wheel / trackpad: one row per notch, smooth on trackpads
        let mut scroll = self.list_scroll;
        scroll -= ui.wheel_notches();
        if reveal && n > 0 {
            let c = cursor as f32;
            if c < scroll {
                scroll = c;
            } else if c > scroll + visible as f32 - 1.0 {
                scroll = c - visible as f32 + 1.0;
            }
        }

        // scrollbar: drag the thumb, or click the track to page
        if scrollable {
            let thumb_h = (bar_h * visible as f32 / n as f32).max(40.0);
            let travel = bar_h - thumb_h;
            let thumb_y = top + travel * (scroll.clamp(0.0, max_scroll) / max_scroll);
            let over_thumb = ui.hit(bar_x, thumb_y, bar_w, thumb_h);
            let over_bar = ui.hit(bar_x, top, bar_w, bar_h);
            if ui.pressed && over_thumb {
                self.list_drag = Some(ui.mouse.y - thumb_y);
            } else if ui.pressed && over_bar {
                scroll += if ui.mouse.y < thumb_y {
                    -(page as f32)
                } else {
                    page as f32
                };
            }
            if !ui.down {
                self.list_drag = None;
            }
            if let Some(grab) = self.list_drag {
                let t = ((ui.mouse.y - grab - top) / travel.max(1.0)).clamp(0.0, 1.0);
                scroll = t * max_scroll;
            }
            let scroll_c = scroll.clamp(0.0, max_scroll);
            let thumb_y = top + travel * (scroll_c / max_scroll);
            ui.fill(bar_x, top, bar_w, bar_h, pal::BUTTON);
            ui.fill(
                bar_x + 3.0,
                thumb_y + 3.0,
                bar_w - 6.0,
                thumb_h - 6.0,
                if self.list_drag.is_some() || over_thumb {
                    pal::ACCENT
                } else {
                    pal::ACCENT_DIM
                },
            );
        } else {
            self.list_drag = None;
        }
        scroll = scroll.clamp(0.0, max_scroll);
        self.list_scroll = scroll;

        // rows; a fractional scroll (trackpad, scrollbar drag) shifts them
        // smoothly, so draw one extra and clip what spills past the list
        let start = scroll.floor() as usize;
        let frac = scroll - scroll.floor();
        let clip_bot = top + visible as f32 * row_h - 8.0;
        ui.clip(0.0, top, VW, clip_bot - top);
        for (k, (name, desc, builtin)) in items.iter().enumerate().skip(start).take(visible + 1) {
            let y = top + ((k - start) as f32 - frac) * row_h;
            let rh = row_h - 8.0;
            let sel = k == selected;
            let in_list = ui.mouse.y >= top && ui.mouse.y < clip_bot;
            let hot = self.list_drag.is_none() && in_list && ui.hit(48.0, y, row_w, rh);
            ui.fill(
                48.0,
                y,
                row_w,
                rh,
                if sel {
                    pal::ACCENT_DIM
                } else if hot {
                    pal::BUTTON_HOT
                } else {
                    pal::BUTTON
                },
            );
            if k == cursor {
                ui.stroke(48.0, y, row_w, rh, 2.0, pal::ACCENT);
            }
            ui.text(name, 64.0, y + 28.0, 22.0, pal::TEXT);
            ui.text(desc, 64.0, y + 54.0, 15.0, pal::TEXT_DIM);
            ui.text_right(
                if *builtin { "built-in" } else { "yours" },
                48.0 + row_w - 16.0,
                y + 28.0,
                14.0,
                pal::TEXT_DIM,
            );
            if hot && ui.pressed {
                picked = Some(k);
            }
            if hot && ui.mouse_moved() {
                cursor = k;
            }
        }
        ui.unclip();
        if scrollable {
            ui.text(
                &format!(
                    "{}-{} of {}   ·   scroll wheel, scrollbar or arrow keys, Enter to pick",
                    start + 1,
                    (start + visible).min(n),
                    n
                ),
                240.0,
                VH - 42.0,
                15.0,
                pal::TEXT_DIM,
            );
        }
        self.list_cursor = cursor;
        let back =
            ui.button(48.0, VH - 70.0, 160.0, 44.0, "Back") || is_key_pressed(KeyCode::Escape);
        (picked, back)
    }

    fn track_select(&mut self) -> Screen {
        let items: Vec<(String, String, bool)> = self
            .tracks
            .iter()
            .map(|t| {
                let tr = &t.track;
                let best = storage::load_ghost(tr)
                    .map(|g| format!("  ·  best {}", fmt_time(g.time)))
                    .unwrap_or_default();
                let kind = if tr.looped {
                    format!("{} laps", tr.laps())
                } else {
                    "single run".into()
                };
                (
                    tr.name.clone(),
                    format!(
                        "{:.0} m, {}{}{}  ·  {}",
                        tr.length(),
                        kind,
                        if tr.allow_remount { "" } else { ", no remount" },
                        best,
                        tr.description
                    ),
                    t.builtin,
                )
            })
            .collect();
        let (picked, back) = self.list_screen("Choose a track", items, self.track_idx);
        if let Some(k) = picked {
            self.track_idx = k;
            self.remember();
            self.demo = Demo::new(self.track().clone());
            return Screen::Menu;
        }
        if back {
            Screen::Menu
        } else {
            Screen::TrackSelect
        }
    }

    fn bike_select(&mut self) -> Screen {
        let items: Vec<(String, String, bool)> = self
            .bikes
            .iter()
            .map(|b| {
                let s = &b.bike;
                (
                    s.name.clone(),
                    format!(
                        "{:.0} hp, {:.0} kg, travel {:.0}/{:.0} cm, {} gears, top {:.0} km/h",
                        s.power_hp,
                        s.frame_mass,
                        s.front_travel * 100.0,
                        s.rear_travel * 100.0,
                        s.gears.len(),
                        s.gear_top_speed(s.gears.len() - 1)
                    ),
                    b.builtin,
                )
            })
            .collect();
        let (picked, back) = self.list_screen("Choose a bike", items, self.bike_idx);
        if let Some(k) = picked {
            self.bike_idx = k;
            self.remember();
            return Screen::Menu;
        }
        if back {
            Screen::Menu
        } else {
            Screen::BikeSelect
        }
    }

    fn riders_screen(&mut self) -> Screen {
        clear_background(pal::BG);
        let ui = &mut self.ui;
        ui.begin();
        ui.text("Riders", 48.0, 70.0, 40.0, pal::ACCENT);
        // list
        let mut pick = None;
        for (k, r) in self.riders.iter().enumerate().take(10) {
            let y = 100.0 + k as f32 * 52.0;
            if ui.button_sel(48.0, y, 340.0, 44.0, &r.name, k == self.rider_idx) {
                pick = Some(k);
            }
        }
        let mut new_rider = false;
        let ly = 100.0 + self.riders.len().min(10) as f32 * 52.0 + 8.0;
        if self.riders.len() < 10 && ui.button(48.0, ly, 340.0, 40.0, "+ New rider") {
            new_rider = true;
        }
        // editor
        let (px, py) = (430.0, 100.0);
        ui.panel(px, py, 800.0, 520.0);
        let e = &mut self.rider_edit;
        ui.text("Name", px + 24.0, py + 36.0, 16.0, pal::TEXT_DIM);
        ui.text_field(
            "rider_name",
            px + 24.0,
            py + 46.0,
            360.0,
            38.0,
            &mut e.name,
            24,
        );
        let wt = format!("{:.0} kg", e.weight);
        ui.slider(
            "rider_weight",
            px + 24.0,
            py + 110.0,
            360.0,
            "Weight",
            &wt,
            &mut e.weight,
            40.0,
            150.0,
        );
        ui.slider(
            "rider_jersey",
            px + 24.0,
            py + 160.0,
            360.0,
            "Jersey colour",
            "",
            &mut e.jersey_hue,
            0.0,
            1.0,
        );
        ui.slider(
            "rider_helmet",
            px + 24.0,
            py + 210.0,
            360.0,
            "Helmet colour",
            "",
            &mut e.helmet_hue,
            0.0,
            1.0,
        );
        ui.fill(
            px + 24.0,
            py + 252.0,
            170.0,
            26.0,
            hsl_to_rgb(e.jersey_hue, 0.65, 0.47),
        );
        ui.fill(
            px + 214.0,
            py + 252.0,
            170.0,
            26.0,
            hsl_to_rgb(e.helmet_hue, 0.8, 0.55),
        );
        ui.text_wrapped(
            "A heavier rider makes the bike harder to lift and slower to accelerate, but more planted. Riders are saved in the game files folder, so they follow you between computers.",
            px + 24.0,
            py + 310.0,
            360.0,
            14.0,
            pal::TEXT_DIM,
        );
        let mut save = ui.button(px + 24.0, py + 450.0, 170.0, 46.0, "Save rider");
        let back = ui.button(px + 214.0, py + 450.0, 170.0, 46.0, "Done")
            || (is_key_pressed(KeyCode::Escape) && !ui.typing());
        if ui.typing() && is_key_pressed(KeyCode::Enter) {
            save = true;
        }
        let msg = self.status.as_ref().map(|(m, _)| m.clone());
        if let Some(m) = msg {
            ui.text(&m, px + 24.0, py + 430.0, 15.0, pal::TEAL);
        }
        // preview
        let bike = self.bikes[self.bike_idx].bike.clone();
        let track = Track::flat("preview", 50.0);
        let mut sim = BikeSim::with_rider(&bike, &track, 10.0, self.rider_edit.weight);
        for _ in 0..120 {
            sim.tick(&track);
        }
        let style = BikeStyle::new(&bike, &self.rider_edit);
        draw_bike_box(
            &self.ui,
            (px + 410.0, py + 24.0, 366.0, 300.0),
            &Pose::from_sim(&sim),
            &bike,
            &style,
            None,
        );

        if let Some((_, t)) = &mut self.status {
            *t -= get_frame_time();
            if *t <= 0.0 {
                self.status = None;
            }
        }
        if let Some(k) = pick {
            self.rider_idx = k;
            self.rider_edit = self.riders[k].clone();
            self.demo.rider = self.rider_edit.clone();
            self.remember();
        }
        if new_rider {
            let n = self.riders.len() + 1;
            self.rider_edit = Rider {
                name: format!("Rider {}", n),
                ..Rider::default()
            };
            self.status = Some(("Pick a name and colours, then Save rider.".into(), 4.0));
        }
        if save {
            let mut r = self.rider_edit.clone();
            r.name = r.name.trim().to_string();
            if r.name.is_empty() {
                self.status = Some(("Give the rider a name first.".into(), 3.0));
            } else {
                match storage::save_rider(&r) {
                    Ok(_) => {
                        self.reload_riders(&r.name);
                        self.status = Some((format!("Saved {}.", r.name), 3.0));
                    }
                    Err(e) => self.status = Some((format!("Could not save: {}", e), 5.0)),
                }
            }
        }
        if back {
            return Screen::Menu;
        }
        Screen::Riders
    }

    fn top_ten_screen(&mut self) -> Screen {
        self.demo.update_and_draw();
        let n = self.tracks.len();
        let idx = self.top_ten_idx.min(n - 1);
        let track = self.tracks[idx].track.clone();
        let scores = storage::load_scores(&track);
        let ui = &mut self.ui;
        ui.begin();
        draw_top_ten(
            ui,
            VW * 0.5 - 260.0,
            110.0,
            520.0,
            &track.name,
            &scores,
            None,
        );
        let by = 110.0 + 64.0 + 300.0 + 20.0;
        if ui.button(VW * 0.5 - 260.0, by, 120.0, 44.0, "< Prev") || is_key_pressed(KeyCode::Left) {
            self.top_ten_idx = (idx + n - 1) % n;
        }
        if ui.button(VW * 0.5 + 140.0, by, 120.0, 44.0, "Next >") || is_key_pressed(KeyCode::Right)
        {
            self.top_ten_idx = (idx + 1) % n;
        }
        if ui.button(VW * 0.5 - 80.0, by, 160.0, 44.0, "Back") || is_key_pressed(KeyCode::Escape) {
            return Screen::Menu;
        }
        Screen::TopTen
    }

    /// Move the game files folder, bringing existing files along.
    fn set_game_folder(&mut self, folder: Option<std::path::PathBuf>) {
        let old = storage::data_dir();
        storage::set_data_dir(folder.clone());
        let new = storage::data_dir();
        if std::fs::create_dir_all(&new).is_err() {
            storage::set_data_dir(Some(old));
            self.status = Some(("Can't write to that folder.".into(), 5.0));
            return;
        }
        let copied = if old != new {
            storage::copy_game_files(&old, &new)
        } else {
            0
        };
        self.settings.data_folder = folder.map(|p| p.to_string_lossy().to_string());
        self.reload_all();
        self.status = Some((
            format!("Using {} ({} files copied there).", new.display(), copied),
            6.0,
        ));
    }

    fn options(&mut self) -> Screen {
        self.demo.update_and_draw();
        let ui = &mut self.ui;
        ui.begin();
        ui.panel(VW * 0.5 - 300.0, 60.0, 600.0, 620.0);
        ui.text_centered("Options", VW * 0.5, 100.0, 34.0, pal::ACCENT);
        let x = VW * 0.5 - 260.0;
        let mut changed = false;
        let mut physics = self.settings.physics;
        if ui.button_sel(
            x,
            124.0,
            255.0,
            40.0,
            "Classic physics",
            physics == Physics::Classic,
        ) {
            physics = Physics::Classic;
        }
        if ui.button_sel(
            x + 265.0,
            124.0,
            255.0,
            40.0,
            "Modern physics",
            physics == Physics::Modern,
        ) {
            physics = Physics::Modern;
        }
        if physics != self.settings.physics {
            self.settings.physics = physics;
            self.demo.sim.modern = physics.is_modern();
            changed = true;
        }
        ui.text_centered(
            if physics.is_modern() {
                "Modern: the rear wheel can spin and throw dirt, and the rider leans."
            } else {
                "Classic: the original steady grip. No wheelspin, no rider lean."
            },
            VW * 0.5,
            178.0,
            14.0,
            pal::TEXT_DIM,
        );
        changed |= ui.toggle(
            x,
            192.0,
            520.0,
            40.0,
            "Automatic transmission",
            &mut self.settings.auto_shift,
        );
        if ui.toggle(x, 238.0, 520.0, 40.0, "Sound", &mut self.settings.sound) {
            self.audio.enabled = self.settings.sound;
            changed = true;
        }
        changed |= ui.toggle(
            x,
            284.0,
            520.0,
            40.0,
            "Race your best-time ghost",
            &mut self.settings.ghosts,
        );
        let zt = format!("{:.1}x", self.settings.race_zoom);
        changed |= ui.slider(
            "race_zoom",
            x,
            330.0,
            520.0,
            "Race camera zoom (also +/- or scroll wheel while racing)",
            &zt,
            &mut self.settings.race_zoom,
            0.4,
            3.0,
        );
        let to_controls = ui.button(x, 374.0, 520.0, 40.0, "Keyboard controls...");

        ui.text("Game files folder", x, 440.0, 20.0, pal::ACCENT);
        ui.text_wrapped(
            "Tracks, bikes, riders, top-ten lists and ghosts. Point the Mac and Windows versions at the same synced folder (for example OneDrive) to share them.",
            x,
            460.0,
            520.0,
            14.0,
            pal::TEXT_DIM,
        );
        ui.text_wrapped(
            &storage::data_dir().display().to_string(),
            x,
            502.0,
            520.0,
            15.0,
            pal::TEXT,
        );
        let mut choose = None;
        if cfg!(any(target_os = "macos", target_os = "windows"))
            && ui.button(x, 530.0, 250.0, 40.0, "Choose folder...")
        {
            if let Some(p) = storage::pick_folder() {
                choose = Some(Some(p));
            }
        }
        if ui.button(x + 270.0, 530.0, 250.0, 40.0, "Use default") {
            choose = Some(None);
        }
        let msg = self.status.as_ref().map(|(m, _)| m.clone());
        if let Some(m) = msg {
            ui.text_wrapped(&m, x, 590.0, 520.0, 14.0, pal::TEAL);
        }
        let back = ui.button(VW * 0.5 - 80.0, 622.0, 160.0, 44.0, "Back")
            || is_key_pressed(KeyCode::Escape);
        if let Some((_, t)) = &mut self.status {
            *t -= get_frame_time();
            if *t <= 0.0 {
                self.status = None;
            }
        }
        if let Some(f) = choose {
            self.set_game_folder(f);
            changed = true;
        }
        if changed {
            storage::save_settings(&self.settings);
        }
        if back {
            return Screen::Menu;
        }
        if to_controls {
            self.capture = None;
            self.controls_msg = None;
            return Screen::Controls;
        }
        Screen::Options
    }

    /// Options > Keyboard controls: two key slots per action.
    fn controls_screen(&mut self) -> Screen {
        self.demo.update_and_draw();
        let ui = &mut self.ui;
        ui.begin();
        let pw = 820.0;
        let px = VW * 0.5 - pw * 0.5;
        ui.panel(px, 40.0, pw, 660.0);
        ui.text_centered("Keyboard controls", VW * 0.5, 76.0, 30.0, pal::ACCENT);
        ui.text_centered(
            "Click a key box, then press the key you want. Right-click a box to clear it. Esc cancels.",
            VW * 0.5,
            106.0,
            14.0,
            pal::TEXT_DIM,
        );
        let key = get_last_key_pressed();
        let mut escape_used = false;
        let mut changed = false;
        if let (Some((a, slot)), Some(k)) = (self.capture, key) {
            if k == KeyCode::Escape {
                escape_used = true;
                self.capture = None;
            } else if controls::bindable(k) {
                let c = &mut self.settings.controls;
                self.controls_msg = match c.action_of(k) {
                    Some(other) if other != a => Some(format!(
                        "{} was moved from \"{}\" to \"{}\".",
                        controls::key_label(k),
                        other.label(),
                        a.label()
                    )),
                    _ => None,
                };
                c.set(a, slot, Some(k));
                self.capture = None;
                changed = true;
            }
        }
        let lx = px + 30.0;
        let bw = 200.0;
        let bx = px + pw - 30.0 - 2.0 * bw - 10.0;
        let right_click = is_mouse_button_pressed(MouseButton::Right);
        for (i, a) in ACTIONS.iter().enumerate() {
            let y = 124.0 + i as f32 * 40.0;
            let dim = !self.settings.physics.is_modern()
                && matches!(a, Action::LeanForward | Action::LeanBack);
            ui.text(
                a.label(),
                lx,
                y + 24.0,
                17.0,
                if dim { pal::TEXT_DIM } else { pal::TEXT },
            );
            let keys = self.settings.controls.get(*a);
            for slot in 0..SLOTS {
                let x = bx + slot as f32 * (bw + 10.0);
                let waiting = self.capture == Some((*a, slot));
                let label = if waiting {
                    "Press a key...".to_string()
                } else {
                    keys[slot]
                        .map(|k| controls::key_label(k).to_string())
                        .unwrap_or_else(|| "(empty)".into())
                };
                if ui.button_sel(x, y, bw, 34.0, &label, waiting) {
                    self.capture = Some((*a, slot));
                    self.controls_msg = None;
                }
                if right_click && ui.hit(x, y, bw, 34.0) {
                    self.settings.controls.set(*a, slot, None);
                    self.capture = None;
                    changed = true;
                }
            }
        }
        if let Some(m) = &self.controls_msg {
            ui.text_centered(m, VW * 0.5, 616.0, 15.0, pal::TEAL);
        }
        if ui.button(VW * 0.5 - 250.0, 640.0, 240.0, 44.0, "Reset to defaults") {
            self.settings.controls = controls::Controls::default();
            self.capture = None;
            self.controls_msg = Some("All keys are back to the defaults.".into());
            changed = true;
        }
        let back = ui.button(VW * 0.5 + 10.0, 640.0, 240.0, 44.0, "Back")
            || (is_key_pressed(KeyCode::Escape) && self.capture.is_none() && !escape_used);
        if changed {
            storage::save_settings(&self.settings);
        }
        if back {
            self.capture = None;
            return Screen::Options;
        }
        Screen::Controls
    }
}

#[macroquad::main(window_conf)]
async fn main() {
    let settings = storage::load_settings();
    let mute = std::env::args().any(|a| a == "--mute") || std::env::var("MXBIKE_MUTE").is_ok();
    let audio = if mute {
        Audio::disabled()
    } else {
        Audio::new(settings.sound).await
    };
    let mut app = App::new(audio, settings);
    // Developer hook for automated screenshots: start on a given screen.
    match std::env::var("MXBIKE_START").as_deref() {
        Ok("race") => {
            let race = app.new_race(app.track().clone(), app.bike().clone(), false, false);
            app.screen = Screen::Race(Box::new(race), Back::Menu);
        }
        Ok("editor") => {
            let names = app.builtin_track_names();
            app.screen = Screen::Editor(Box::new(Editor::new(app.track().clone(), 1.0, names)));
        }
        Ok("tune") => {
            let names = app.builtin_bike_names();
            app.screen = Screen::Tune(Box::new(Tune::new(
                app.bike().clone(),
                names,
                app.rider().clone(),
            )));
        }
        Ok("tracks") => app.screen = Screen::TrackSelect,
        Ok("riders") => app.screen = Screen::Riders,
        Ok("topten") => app.screen = Screen::TopTen,
        Ok("options") => app.screen = Screen::Options,
        Ok("controls") => app.screen = Screen::Controls,
        _ => {}
    }
    let shot_frame: u32 = std::env::var("MXBIKE_SHOT_FRAME")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(240);
    let shot = std::env::var("MXBIKE_SCREENSHOT").ok();
    let mut frames = 0u32;
    loop {
        app.frame();
        if app.quit {
            break;
        }
        frames += 1;
        if let Some(path) = &shot {
            if frames == shot_frame {
                get_screen_data().export_png(path);
                break;
            }
        }
        next_frame().await;
    }
}
