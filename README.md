# MX Bike

A side-view dirt bike physics game for macOS (Apple Silicon), with a full **bike builder** and a **mouse-drawn track editor**. It's an original game in the spirit of the classic Mac shareware dirt bike games: its own name, art, sound and tracks.

![race](docs/race.png)

| Bike Builder | Track Editor |
|---|---|
| ![builder](docs/builder.png) | ![editor](docs/editor.png) |

## Run it on a Mac

### Option A: download the build
1. Open the latest run of the **macOS build** workflow under the repo's *Actions* tab and download the `MX-Bike-macOS-arm64` artifact.
2. Unzip it and move **MX Bike.app** to Applications.
3. The app isn't notarized, so the first time either right-click it → **Open** → **Open**, or run:
   ```sh
   xattr -dr com.apple.quarantine "/Applications/MX Bike.app"
   ```

### Option B: build from source
```sh
# one-time: install Rust
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh

git clone https://github.com/slemmo/mxbikemac.git
cd mxbikemac
cargo run --release              # play straight away
./scripts/build_mac_app.sh       # or build dist/MX Bike.app
```
Needs macOS 11+ and the Xcode command line tools (`xcode-select --install`).

## How to ride
Default keys are below; every key can be changed under **Options → Keyboard controls** (two keys per action).

| Control | Action |
|---|---|
| Pointer **position** (high = gas, low = brake) | Throttle and brake. It's where the pointer is, not how it moves. |
| **Up / W** and **Down / S** | Keyboard throttle and brake (switches automatically) |
| **Right / D** and **Left / A** | Lean forward / lean back (Modern physics only; neutral when released) |
| **T** | Automatic ↔ manual gearbox |
| **E / .** and **Q / ,** (manual) | Shift up / down. From neutral, shift up selects 1st. |
| **+ / −** or scroll wheel | Zoom the camera in and out (**0** resets) |
| **R** | Restart · **P** or **Esc** pause/quit |

**Physics** (Options): **Modern physics** has slip-based tire grip (50% grippier than the base dirt curve), so the rear wheel can spin and throw dirt, and lets the rider lean. **Classic physics** is the original model: steady grip, no wheelspin and no lean.

In the air, the throttle steers the bike: more gas spins the rear wheel up and lifts the nose; backing off (or braking) drops it. Leaning back also lifts the nose and leaning forward drops it; on the ground, leaning forward keeps the front down on climbs and leaning back helps wheelies. In Modern physics, pin it from a standstill and the rear tire just spins and throws dirt; on dirt, feathering the throttle to keep the tire hooked up gets you going faster, and up steep hills it's the only way to the top. Hook up too well on a climb and you'll loop out. Beat your best time and your run is saved as a ghost you race next time.

## Riders and top tens
Under **Rider** you create riders with a name, a weight (heavier riders accelerate slower and are harder to lift, but sit more planted) and jersey and helmet colours. Every finished race goes into that track's **top ten**, shown after the race and under **Top Ten** in the menu. Each time is tagged **(Cl)** or **(M)** to show whether it was set with Classic or Modern physics (times from before the physics switch count as Classic).

## Bike Builder
Every property of the bike can be tuned with live feedback: the preview bike sits on its suspension so you can see sag change, and **Drop Test** drops it to show damping.

* **Power & weight:** engine power (10–1000 hp), brake power, bike weight, front/rear wheel weight
* **Geometry:** front/rear wheel radius, front/rear distance (wheelbase), front/rear height, rake angle
* **Suspension:** front/rear travel, spring rate, compression damping, rebound damping
* **Gearing:** 2–6 gears, each set as road speed per 1000 rpm (higher = taller)
* **Engine sound:** 1-cylinder two-strokes (250, 125, vintage), 1-cylinder four-strokes (450, 250), V-twin, twin two-stroke and 4-cylinder. **Hear it** plays a rev run; the sound is saved with the bike.

**Test Ride** takes it out on the current track; **Save** stores it under its name (the built-in bikes can't be overwritten, so they open as "My …").

## Track Editor
Start from any track, change it, and save it under a new name.

* **Draw:** press on the track surface and drag. The red line follows the pointer; **Edit speed** sets how quickly it catches up. When you lift, the line eases back into the old ground.
* **Scroll:** press above or below the surface and drag. The farther you drag, the faster it scrolls. Right-drag pans directly, the wheel zooms, and the minimap at the bottom jumps anywhere.
* **Shift-drag** moves the whole track up or down. **Smooth** irons out bumps. **Undo** is Cmd+Z.
* On a looped track, drawing past the end joins it to the start automatically (or press **Join Ends**).
* **Track Info:** name, description, length, laps, whether riders can get back on after a crash, and looped vs. single-run (hill climbs, drag strips).
* **Test Ride** tries it immediately; **Save** adds it to the track list.

## Game files and sharing between Mac and Windows
Tracks, bikes, riders, top-ten lists and ghosts live in the **game files folder**, by default `~/Library/Application Support/MX Bike/`. In **Options**, **Choose folder…** lets you pick another folder, for example one inside OneDrive. Your existing files are copied over without overwriting anything already there. Point the Mac and Windows versions at the same synced folder and they share everything. All files are plain JSON that both versions read.

## Built-in tracks
Meadow Loop, Tabletop Valley, Whoop Alley, Cliffhanger, Quarry Climb (hill climb, no remount) and Quarter Mile (drag strip). They're generated by `tools/gen_tracks.py`.

## Tech
* **Rust + [macroquad](https://macroquad.rs)**: one codebase that builds natively for Apple Silicon and also for Windows/Linux, so the Windows version can share it.
* Custom 2D physics (`src/physics.rs`): rigid frame plus two wheels on spring/damper suspension with travel limits, tire friction impulses with a slip curve (`src/grip.rs`: grip peaks at a little slip and drops when the wheel spins; set per surface and tire, only dirt and a knobby tire for now), an engine with torque curve, clutch and gearbox, and engine reaction torque, which is what makes in-air throttle control work.
* All sound is synthesized at startup (`src/audio.rs`); no audio files.
* `cargo test` checks the physics (settling, acceleration, wheelspin, feathering vs full throttle, Classic vs Modern physics, rider lean, wheelies, in-air rotation, crashes) and the key bindings and has a robot rider finish every built-in track.

## Licence
MX Bike is free software. The **code** is licensed under the [GNU General Public License v3.0 or later](LICENSE): you can use, share and change it, and anything you release from it must stay free and open source under the same licence. The **game content** (built-in tracks, icon, screenshots, bike presets and sounds) is licensed under [CC BY 4.0](LICENSE-ASSETS.md).

Copyright (C) 2026 slemmo
