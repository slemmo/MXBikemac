//! Built-in content and the player's saved tracks, bikes, best times and ghosts.
//!
//! Settings live in the platform data folder (on macOS
//! `~/Library/Application Support/MX Bike/`). Game files (tracks, bikes,
//! riders, top-ten lists and ghosts) live in the "game files folder", which
//! defaults to the same place but can be moved, for example to OneDrive, so the
//! Mac and Windows versions share them. Every file is plain UTF-8 JSON with
//! portable names, so the same folder works on both systems.

use crate::bike::BikeSetup;
use crate::controls::Controls;
use crate::track::{sanitize, Track};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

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

/// Where settings are kept (always local to this computer).
pub fn config_dir() -> PathBuf {
    let base = dirs::data_dir().unwrap_or_else(|| PathBuf::from("."));
    base.join("MX Bike")
}

static DATA_DIR: Mutex<Option<PathBuf>> = Mutex::new(None);

/// The game files folder.
pub fn data_dir() -> PathBuf {
    DATA_DIR
        .lock()
        .ok()
        .and_then(|d| d.clone())
        .unwrap_or_else(config_dir)
}

pub fn set_data_dir(p: Option<PathBuf>) {
    if let Ok(mut d) = DATA_DIR.lock() {
        *d = p;
    }
}

pub const GAME_DIRS: [&str; 5] = ["tracks", "bikes", "riders", "scores", "ghosts"];

/// Copy game files from one folder to another without overwriting anything
/// already there. Returns how many files were copied.
pub fn copy_game_files(from: &Path, to: &Path) -> usize {
    let mut n = 0;
    for d in GAME_DIRS {
        let src = from.join(d);
        let dst = to.join(d);
        if let Ok(rd) = fs::read_dir(&src) {
            let _ = fs::create_dir_all(&dst);
            for e in rd.flatten() {
                let target = dst.join(e.file_name());
                if e.path().is_file() && !target.exists() && fs::copy(e.path(), &target).is_ok() {
                    n += 1;
                }
            }
        }
    }
    n
}

/// Ask the user for a folder with the system's folder picker.
pub fn pick_folder() -> Option<PathBuf> {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        rfd::FileDialog::new()
            .set_title("Choose where MX Bike keeps tracks, bikes and riders")
            .pick_folder()
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        None
    }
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
    /// Current rider's name.
    pub rider: String,
    /// Camera zoom while racing (1 = normal, bigger = closer).
    pub race_zoom: f32,
    /// Game files folder chosen by the player (None = default).
    pub data_folder: Option<String>,
    /// Classic or Modern (wheelspin, rider lean) physics.
    pub physics: Physics,
    /// Keyboard bindings.
    pub controls: Controls,
}

/// Which physics model races use.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Physics {
    /// The original model: constant tire grip, no rider lean.
    Classic,
    /// Slip-based tire grip with wheelspin and roost, plus rider lean.
    Modern,
}

impl Physics {
    pub fn is_modern(self) -> bool {
        self == Physics::Modern
    }

    /// Tag shown next to a result: (Cl) Classic, (M) Modern.
    pub fn tag(self) -> &'static str {
        match self {
            Physics::Classic => "(Cl)",
            Physics::Modern => "(M)",
        }
    }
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
            rider: "Rider".into(),
            race_zoom: 1.0,
            data_folder: None,
            physics: Physics::Modern,
            controls: Controls::default(),
        }
    }
}

pub fn load_settings() -> Settings {
    fs::read_to_string(config_dir().join("settings.json"))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_settings(s: &Settings) {
    let _ = fs::create_dir_all(config_dir());
    if let Ok(j) = serde_json::to_string_pretty(s) {
        let _ = fs::write(config_dir().join("settings.json"), j);
    }
}

/// A rider profile.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Rider {
    pub name: String,
    /// Jersey colour hue (0..1).
    pub jersey_hue: f32,
    /// Helmet colour hue (0..1).
    pub helmet_hue: f32,
    /// Race number shown on the bike.
    pub number: u32,
    /// Rider weight in kg (affects the physics).
    pub weight: f32,
}

impl Default for Rider {
    fn default() -> Self {
        Rider {
            name: "Rider".into(),
            jersey_hue: 0.58,
            helmet_hue: 0.07,
            number: 7,
            weight: 70.0,
        }
    }
}

pub fn all_riders() -> Vec<Rider> {
    let mut v: Vec<Rider> = load_dir::<Rider>("riders")
        .into_iter()
        .filter(|r| !r.name.trim().is_empty())
        .collect();
    if v.is_empty() {
        v.push(Rider::default());
    }
    v
}

pub fn save_rider(r: &Rider) -> Result<PathBuf, String> {
    let p = sub("riders").join(format!("{}.json", sanitize(&r.name)));
    let s = serde_json::to_string_pretty(r).map_err(|e| e.to_string())?;
    fs::write(&p, s).map_err(|e| e.to_string())?;
    Ok(p)
}

/// One entry in a track's top-ten list.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Score {
    pub rider: String,
    pub bike: String,
    pub time: f32,
    /// YYYY-MM-DD
    pub date: String,
    /// Physics the time was set with. Times saved before the switch existed
    /// were all Classic.
    pub physics: Physics,
}

impl Default for Score {
    fn default() -> Self {
        Score {
            rider: String::new(),
            bike: String::new(),
            time: 0.0,
            date: String::new(),
            physics: Physics::Classic,
        }
    }
}

pub fn load_scores(track: &Track) -> Vec<Score> {
    let p = sub("scores").join(format!("{}.json", track.key()));
    fs::read_to_string(p)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

/// Insert a time into a top-ten list; returns its place (1-based) if it made the list.
pub fn insert_score(list: &mut Vec<Score>, score: Score) -> Option<usize> {
    let pos = list
        .iter()
        .position(|s| score.time < s.time)
        .unwrap_or(list.len());
    if pos >= 10 {
        return None;
    }
    list.insert(pos, score);
    list.truncate(10);
    Some(pos + 1)
}

/// Record a finished run; returns its place in the top ten, if any.
pub fn add_score(track: &Track, score: Score) -> Option<usize> {
    let mut list = load_scores(track);
    let place = insert_score(&mut list, score)?;
    let p = sub("scores").join(format!("{}.json", track.key()));
    if let Ok(s) = serde_json::to_string_pretty(&list) {
        let _ = fs::write(p, s);
    }
    Some(place)
}

pub fn today() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    // civil-from-days (Howard Hinnant)
    let z = secs.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{:04}-{:02}-{:02}", y, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::physics::{autopilot, BikeSim, TICK};

    #[test]
    fn scores_remember_physics() {
        // a score saved before the physics switch reads as Classic
        let old: Score =
            serde_json::from_str(r#"{"rider":"A","bike":"B","time":12.5,"date":"2026-12-01"}"#)
                .unwrap();
        assert_eq!(old.physics, Physics::Classic);
        let new = Score {
            physics: Physics::Modern,
            ..old.clone()
        };
        let j = serde_json::to_string(&new).unwrap();
        assert!(j.contains(r#""physics":"modern""#), "{}", j);
        assert_eq!(serde_json::from_str::<Score>(&j).unwrap(), new);
        assert_eq!(Physics::Classic.tag(), "(Cl)");
        assert_eq!(Physics::Modern.tag(), "(M)");
    }

    #[test]
    fn top_ten_keeps_ten_fastest() {
        let mut list = Vec::new();
        for i in 0..12 {
            let t = 60.0 - i as f32;
            let place = insert_score(
                &mut list,
                Score {
                    time: t,
                    ..Default::default()
                },
            );
            assert_eq!(place, Some(1));
        }
        assert_eq!(list.len(), 10);
        assert_eq!(
            insert_score(
                &mut list,
                Score {
                    time: 100.0,
                    ..Default::default()
                }
            ),
            None
        );
        assert_eq!(
            insert_score(
                &mut list,
                Score {
                    time: 50.5,
                    ..Default::default()
                }
            ),
            Some(3)
        );
        assert!(list.windows(2).all(|w| w[0].time <= w[1].time));
    }

    #[test]
    fn copy_game_files_never_overwrites() {
        let base = std::env::temp_dir().join(format!("mxbike-test-{}", std::process::id()));
        let (a, b) = (base.join("a"), base.join("b"));
        fs::create_dir_all(a.join("riders")).unwrap();
        fs::create_dir_all(b.join("riders")).unwrap();
        fs::write(a.join("riders").join("x.json"), "new").unwrap();
        fs::write(a.join("riders").join("y.json"), "y").unwrap();
        fs::write(b.join("riders").join("x.json"), "old").unwrap();
        assert_eq!(copy_game_files(&a, &b), 1);
        assert_eq!(
            fs::read_to_string(b.join("riders").join("x.json")).unwrap(),
            "old"
        );
        assert!(b.join("riders").join("y.json").exists());
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn date_format() {
        let d = today();
        assert_eq!(d.len(), 10);
        assert!(d.starts_with("20"));
    }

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
                sim.lean_input = crate::physics::autopilot_lean(&sim, &track);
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
