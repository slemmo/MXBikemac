//! MX Bike: a side-view dirt bike physics game with a bike builder and a
//! mouse-drawn track editor.

mod audio;
mod bike;
mod editor;
mod physics;
mod race;
mod render;
mod storage;
mod track;
mod tune;
mod ui;

use audio::Audio;
use bike::BikeSetup;
use editor::{Editor, EditorAction};
use macroquad::prelude::*;
use physics::{autopilot, BikeSim, TICK};
use race::{fmt_time, Race, RaceAction};
use render::{BikeStyle, Pose, View};
use storage::{BikeEntry, Settings, TrackEntry};
use track::Track;
use tune::{Tune, TuneAction};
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
}

impl Demo {
    fn new(track: Track) -> Demo {
        let setup = BikeSetup::default();
        let sim = BikeSim::new(&setup, &track, 30.0);
        Demo {
            prev: Pose::from_sim(&sim),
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
            &BikeStyle::for_setup(&self.setup),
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
    screen: Screen,
    demo: Demo,
    list_scroll: f32,
    quit: bool,
}

impl App {
    fn new(audio: Audio, settings: Settings) -> App {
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
        let demo = Demo::new(tracks[0].track.clone());
        App {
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
            quit: false,
        }
    }

    fn track(&self) -> &Track {
        &self.tracks[self.track_idx].track
    }
    fn bike(&self) -> &BikeSetup {
        &self.bikes[self.bike_idx].bike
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
            Screen::Race(mut race, back) => match race.update(&mut self.ui, &mut self.audio) {
                RaceAction::None => Screen::Race(race, back),
                RaceAction::Exit => match back {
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
                        let race = Race::new(
                            t,
                            self.bike().clone(),
                            self.settings.auto_shift,
                            false,
                            true,
                        );
                        Screen::Race(Box::new(race), Back::Editor(ed))
                    }
                    EditorAction::Saved(t) => {
                        self.reload_tracks(&t.name);
                        Screen::Editor(ed)
                    }
                }
            }
            Screen::Tune(mut tu) => match tu.update(&mut self.ui) {
                TuneAction::None => Screen::Tune(tu),
                TuneAction::Exit => Screen::Menu,
                TuneAction::TestRide(b) => {
                    let race = Race::new(
                        self.track().clone(),
                        b,
                        self.settings.auto_shift,
                        false,
                        true,
                    );
                    Screen::Race(Box::new(race), Back::Tune(tu))
                }
                TuneAction::Saved(b) => {
                    self.reload_bikes(&b.name);
                    Screen::Tune(tu)
                }
            },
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
        let mut y = 230.0;
        let x = 48.0;
        let w = 370.0;
        let mut next = None;
        if ui.button(x, y, w, 56.0, "Ride") {
            let race = Race::new(
                tr.track.clone(),
                bk.bike.clone(),
                self.settings.auto_shift,
                self.settings.ghosts,
                false,
            );
            next = Some(Screen::Race(Box::new(race), Back::Menu));
        }
        y += 70.0;
        if ui.button(x, y, w, 44.0, &format!("Track: {}", tr.track.name)) {
            self.list_scroll = 0.0;
            next = Some(Screen::TrackSelect);
        }
        y += 54.0;
        if ui.button(x, y, w, 44.0, &format!("Bike: {}", bk.bike.name)) {
            self.list_scroll = 0.0;
            next = Some(Screen::BikeSelect);
        }
        y += 54.0;
        if ui.button(x, y, w, 44.0, "Bike Builder") {
            let mut b = bk.bike.clone();
            if bk.builtin {
                b.name = format!("My {}", b.name);
            }
            next = Some(Screen::Tune(Box::new(Tune::new(b, bike_names))));
        }
        y += 54.0;
        if ui.button(x, y, w, 44.0, "Track Editor") {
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
        if ui.button(x, y, 180.0, 44.0, "Options") {
            next = Some(Screen::Options);
        }
        if ui.button(x + 190.0, y, 180.0, 44.0, "Quit")
            || (is_key_pressed(KeyCode::Q) && !ui.typing())
        {
            self.quit = true;
        }
        ui.text(
            &format!(
                "Your tracks and bikes are saved in {}",
                storage::data_dir().display()
            ),
            48.0,
            VH - 24.0,
            12.0,
            pal::TEXT_DIM,
        );
        if is_key_pressed(KeyCode::Enter) {
            let race = Race::new(
                tr.track.clone(),
                bk.bike.clone(),
                self.settings.auto_shift,
                self.settings.ghosts,
                false,
            );
            next = Some(Screen::Race(Box::new(race), Back::Menu));
        }
        next.unwrap_or(Screen::Menu)
    }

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
        let row_h = 74.0;
        let top = 100.0;
        let visible = ((VH - top - 90.0) / row_h).floor() as usize;
        let max_scroll = items.len().saturating_sub(visible) as f32;
        self.list_scroll = (self.list_scroll - ui.wheel.signum()).clamp(0.0, max_scroll);
        let start = self.list_scroll as usize;
        for (k, (name, desc, builtin)) in items.iter().enumerate().skip(start).take(visible) {
            let y = top + (k - start) as f32 * row_h;
            let sel = k == selected;
            let hot = ui.hit(48.0, y, VW - 96.0, row_h - 8.0);
            ui.fill(
                48.0,
                y,
                VW - 96.0,
                row_h - 8.0,
                if sel {
                    pal::ACCENT_DIM
                } else if hot {
                    pal::BUTTON_HOT
                } else {
                    pal::BUTTON
                },
            );
            ui.text(name, 64.0, y + 28.0, 22.0, pal::TEXT);
            ui.text(desc, 64.0, y + 54.0, 15.0, pal::TEXT_DIM);
            ui.text_right(
                if *builtin { "built-in" } else { "yours" },
                VW - 64.0,
                y + 28.0,
                14.0,
                pal::TEXT_DIM,
            );
            if hot && ui.pressed {
                picked = Some(k);
            }
        }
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

    fn options(&mut self) -> Screen {
        self.demo.update_and_draw();
        let ui = &mut self.ui;
        ui.begin();
        ui.panel(VW * 0.5 - 260.0, 140.0, 520.0, 420.0);
        ui.text_centered("Options", VW * 0.5, 185.0, 34.0, pal::ACCENT);
        let x = VW * 0.5 - 220.0;
        let mut changed = false;
        changed |= ui.toggle(
            x,
            230.0,
            440.0,
            46.0,
            "Automatic transmission",
            &mut self.settings.auto_shift,
        );
        if ui.toggle(x, 290.0, 440.0, 46.0, "Sound", &mut self.settings.sound) {
            self.audio.enabled = self.settings.sound;
            changed = true;
        }
        changed |= ui.toggle(
            x,
            350.0,
            440.0,
            46.0,
            "Race your best-time ghost",
            &mut self.settings.ghosts,
        );
        ui.text_wrapped(
            "Manual gearbox: Right arrow shifts up, Left shifts down (first press from neutral selects 1st). Press T during a race to switch.",
            x,
            425.0,
            440.0,
            15.0,
            pal::TEXT_DIM,
        );
        if changed {
            storage::save_settings(&self.settings);
        }
        if ui.button(VW * 0.5 - 80.0, 490.0, 160.0, 44.0, "Back") || is_key_pressed(KeyCode::Escape)
        {
            return Screen::Menu;
        }
        Screen::Options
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
            let race = Race::new(app.track().clone(), app.bike().clone(), true, false, false);
            app.screen = Screen::Race(Box::new(race), Back::Menu);
        }
        Ok("editor") => {
            let names = app.builtin_track_names();
            app.screen = Screen::Editor(Box::new(Editor::new(app.track().clone(), 1.0, names)));
        }
        Ok("tune") => {
            let names = app.builtin_bike_names();
            app.screen = Screen::Tune(Box::new(Tune::new(app.bike().clone(), names)));
        }
        Ok("tracks") => app.screen = Screen::TrackSelect,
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
