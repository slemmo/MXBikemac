//! Built-in content and the player's saved tracks, bikes, best times and ghosts.
//!
//! Saved files live in the platform data folder, e.g. on macOS
//! `~/Library/Application Support/Ridgeline MX/`.

use crate::bike::BikeSetup;
use crate::track::{sanitize, Track};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

const BUILTIN_TRACKS: &[&str] = &[
    include_str!("../assets/tracks/01_meadow_loop.json"),
    include_str!("../assets/tracks/02_tabletop_valley.json"),
    include_str!("../assets/tracks/03_whoop_alley.json"),
    include_str!("../assets/tracks/04_cliffhanger.json"),
    include_str!("../assets/tracks/05_quarry_climb.json"),
    include_str!("../assets/tracks/06_quarter_mile.json"),
];

#[derive(Clone)]
pub struct TrackEntry {
    pub track: Track,
    pub builtin: bool,
}

#[derive(Clone)]
pub struct BikeEntry {
    pub bike: BikeSetup,
    pub builtin: bool,
}

pub fn builtin_tracks() -> Vec<Track> {
    BUILTIN_TRACKS
        .iter()
        .map(|s| serde_json::from_str(s).expect("built-in track"))
        .collect()
}

pub fn data_dir() -> PathBuf {
    let base = dirs::data_dir().unwrap_or_else(|| PathBuf::from("."));
    base.join("Ridgeline MX")
}

fn sub(name: &str) -> PathBuf {
    let d = data_dir().join(name);
    let _ = fs::create_dir_all(&d);
    d
}

fn load_dir<T: for<'de> Deserialize<'de>>(dir: &str) -> Vec<T> {
    let mut out = Vec::new();
    if let Ok(rd) = fs::read_dir(sub(dir)) {
        let mut paths: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|e| e.path())).collect();
        paths.sort();
        for p in paths {
            if p.extension().map(|e| e == "json").unwrap_or(false) {
                if let Ok(s) = fs::read_to_string(&p) {
                    if let Ok(v) = serde_json::from_str(&s) {
                        out.push(v);
                    }
                }
            }
        }
    }
    out
}

pub fn all_tracks() -> Vec<TrackEntry> {
    let mut v: Vec<TrackEntry> = builtin_tracks()
        .into_iter()
        .map(|track| TrackEntry {
            track,
            builtin: true,
        })
        .collect();
    for t in load_dir::<Track>("tracks") {
        if t.heights.len() >= 8 {
            v.push(TrackEntry {
                track: t,
                builtin: false,
            });
        }
    }
    v
}

pub fn all_bikes() -> Vec<BikeEntry> {
    let mut v: Vec<BikeEntry> = BikeSetup::presets()
        .into_iter()
        .map(|bike| BikeEntry {
            bike,
            builtin: true,
        })
        .collect();
    for b in load_dir::<BikeSetup>("bikes") {
        v.push(BikeEntry {
            bike: b.sanitized(),
            builtin: false,
        });
    }
    v
}

pub fn save_track(t: &Track) -> Result<PathBuf, String> {
    let p = sub("tracks").join(format!("{}.json", sanitize(&t.name)));
    let s = serde_json::to_string(t).map_err(|e| e.to_string())?;
    fs::write(&p, s).map_err(|e| e.to_string())?;
    Ok(p)
}

pub fn save_bike(b: &BikeSetup) -> Result<PathBuf, String> {
    let p = sub("bikes").join(format!("{}.json", sanitize(&b.name)));
    let s = serde_json::to_string_pretty(b).map_err(|e| e.to_string())?;
    fs::write(&p, s).map_err(|e| e.to_string())?;
    Ok(p)
}

/// A recorded run used as a ghost opponent.
#[derive(Clone, Serialize, Deserialize, Default)]
pub struct Ghost {
    pub time: f32,
    pub bike_name: String,
    pub radii: [f32; 2],
    /// 30 Hz samples: frame x, y, angle, front x, front y, rear x, rear y, wheel angle.
    pub frames: Vec<[f32; 8]>,
}

pub const GHOST_HZ: f32 = 30.0;

pub fn load_ghost(track: &Track) -> Option<Ghost> {
    let p = sub("ghosts").join(format!("{}.json", track.key()));
    let s = fs::read_to_string(p).ok()?;
    serde_json::from_str(&s).ok()
}

pub fn save_ghost(track: &Track, g: &Ghost) {
    let p = sub("ghosts").join(format!("{}.json", track.key()));
    if let Ok(s) = serde_json::to_string(g) {
        let _ = fs::write(p, s);
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub track: String,
    pub bike: String,
    pub auto_shift: bool,
    pub sound: bool,
    pub ghosts: bool,
    /// Track editor drawing speed (how fast the red line follows the mouse).
    pub edit_speed: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            track: "Meadow Loop".into(),
            bike: "Trailblazer 250".into(),
            auto_shift: true,
            sound: true,
            ghosts: true,
            edit_speed: 1.0,
        }
    }
}

pub fn load_settings() -> Settings {
    fs::read_to_string(data_dir().join("settings.json"))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_settings(s: &Settings) {
    let _ = fs::create_dir_all(data_dir());
    if let Ok(j) = serde_json::to_string_pretty(s) {
        let _ = fs::write(data_dir().join("settings.json"), j);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::physics::{autopilot, BikeSim, TICK};

    #[test]
    fn builtin_tracks_parse() {
        let t = builtin_tracks();
        assert_eq!(t.len(), 6);
        for tr in t {
            assert!(tr.heights.len() > 100, "{}", tr.name);
        }
    }

    /// The riding robot should be able to finish every built-in track with the
    /// default bike, which shows the tracks are rideable.
    #[test]
    fn autopilot_finishes_builtin_tracks() {
        for track in builtin_tracks() {
            let mut sim = BikeSim::new(&BikeSetup::default(), &track, track.start_x());
            let mut t = 0.0;
            let mut crashes = 0;
            let mut crash_timer = 0.0;
            while sim.frame.pos.x < track.finish_x() && t < 400.0 {
                let (th, br) = autopilot(&sim, &track, 0.85);
                sim.throttle = th;
                sim.brake = br;
                sim.tick(&track);
                t += TICK;
                if sim.crashed {
                    crash_timer += TICK;
                    if crash_timer > 1.0 {
                        println!(
                            "  crash at x={:.0} pitch={:.2} slope={:.2}",
                            sim.frame.pos.x % track.length(),
                            sim.frame.angle,
                            track.slope_angle(sim.frame.pos.x)
                        );
                        crashes += 1;
                        crash_timer = 0.0;
                        sim.remount(&track);
                    }
                }
            }
            println!("{}: {:.1}s, {} crashes", track.name, t, crashes);
            assert!(t < 400.0, "{} not finished", track.name);
            if !track.allow_remount {
                assert_eq!(crashes, 0, "{} needs a clean run", track.name);
            }
        }
    }
}
