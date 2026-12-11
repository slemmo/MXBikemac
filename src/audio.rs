//! Procedurally synthesized sound: no audio files are shipped.
//!
//! The engine is a bank of seamless loops at different rpm; the two nearest
//! the current rpm are cross-faded.

use macroquad::audio::{
    load_sound_from_bytes, play_sound, play_sound_once, set_sound_volume, PlaySoundParams, Sound,
};
use std::f32::consts::TAU;

const RATE: u32 = 44_100;

fn wav(samples: &[f32]) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let mut v = Vec::with_capacity(44 + data_len as usize);
    v.extend_from_slice(b"RIFF");
    v.extend_from_slice(&(36 + data_len).to_le_bytes());
    v.extend_from_slice(b"WAVEfmt ");
    v.extend_from_slice(&16u32.to_le_bytes());
    v.extend_from_slice(&1u16.to_le_bytes()); // PCM
    v.extend_from_slice(&1u16.to_le_bytes()); // mono
    v.extend_from_slice(&RATE.to_le_bytes());
    v.extend_from_slice(&(RATE * 2).to_le_bytes());
    v.extend_from_slice(&2u16.to_le_bytes());
    v.extend_from_slice(&16u16.to_le_bytes());
    v.extend_from_slice(b"data");
    v.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        let i = (s.clamp(-1.0, 1.0) * 32000.0) as i16;
        v.extend_from_slice(&i.to_le_bytes());
    }
    v
}

struct Rng(u32);
impl Rng {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 as f32 / u32::MAX as f32) * 2.0 - 1.0
    }
}

/// A two-stroke style "ring-ding": one firing pulse per revolution.
fn engine_loop(rpm: f32) -> Vec<f32> {
    let f0 = rpm / 60.0;
    let cycles = (f0 * 0.5).round().max(6.0);
    let n = (cycles / f0 * RATE as f32).round() as usize;
    let f = cycles * RATE as f32 / n as f32; // exact integer cycles in the loop
    let mut rng = Rng(0x9e3779b9 ^ rpm as u32);
    let mut out = Vec::with_capacity(n);
    let mut lp = 0.0f32;
    let mut noise_amp = 1.0;
    let mut last_cycle = usize::MAX;
    for i in 0..n {
        let t = i as f32 / RATE as f32;
        let ph = (t * f).fract();
        let cyc = (t * f) as usize;
        if cyc != last_cycle {
            last_cycle = cyc;
            noise_amp = 0.7 + 0.6 * (rng.next() * 0.5 + 0.5);
        }
        let pulse = (-ph * 7.0).exp();
        let mut tone = 0.0;
        for h in 1..9 {
            let hf = h as f32;
            tone += (TAU * hf * ph + hf * 0.7).sin() / hf.powf(0.7);
        }
        lp += (rng.next() - lp) * 0.25;
        let s = tone * 0.35 * (0.4 + pulse) + pulse * 0.6 + lp * noise_amp * (0.4 + pulse) * 0.6;
        out.push((s * 0.7).tanh() * 0.8);
    }
    out
}

fn clank() -> Vec<f32> {
    let n = (RATE as f32 * 0.35) as usize;
    let mut rng = Rng(1234567);
    (0..n)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            let e = (-t * 18.0).exp();
            let s = (TAU * 420.0 * t).sin() * 0.5
                + (TAU * 1130.0 * t).sin() * 0.35
                + (TAU * 2710.0 * t).sin() * 0.2;
            (s + rng.next() * 0.3 * (-t * 60.0).exp()) * e * 0.8
        })
        .collect()
}

fn crash() -> Vec<f32> {
    let n = (RATE as f32 * 0.9) as usize;
    let mut rng = Rng(42);
    let mut lp = 0.0;
    (0..n)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            lp += (rng.next() - lp) * 0.12;
            let thump = (TAU * 60.0 * t).sin() * (-t * 9.0).exp();
            (lp * 2.2 * (-t * 4.0).exp() + thump * 0.8).clamp(-1.0, 1.0) * 0.8
        })
        .collect()
}

fn beep(freq: f32, dur: f32) -> Vec<f32> {
    let n = (RATE as f32 * dur) as usize;
    (0..n)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            let env = (t * 200.0).min(1.0) * (1.0 - t / dur).max(0.0);
            ((TAU * freq * t).sin() + 0.3 * (TAU * freq * 2.0 * t).sin()) * env * 0.45
        })
        .collect()
}

pub struct Audio {
    pub enabled: bool,
    engine: Vec<(f32, Sound)>,
    engine_playing: bool,
    clank: Option<Sound>,
    crash: Option<Sound>,
    beep: Option<Sound>,
    go: Option<Sound>,
    last_vols: Vec<f32>,
}

async fn load(samples: Vec<f32>) -> Option<Sound> {
    load_sound_from_bytes(&wav(&samples)).await.ok()
}

impl Audio {
    pub fn disabled() -> Audio {
        Audio {
            enabled: false,
            engine: Vec::new(),
            engine_playing: false,
            clank: None,
            crash: None,
            beep: None,
            go: None,
            last_vols: Vec::new(),
        }
    }

    pub async fn new(enabled: bool) -> Audio {
        let mut a = Audio::disabled();
        a.enabled = enabled;
        let mut rpm = 1500.0f32;
        while rpm < 13_000.0 {
            if let Some(s) = load(engine_loop(rpm)).await {
                a.engine.push((rpm, s));
            }
            rpm *= 1.22;
        }
        a.last_vols = vec![0.0; a.engine.len()];
        a.clank = load(clank()).await;
        a.crash = load(crash()).await;
        a.beep = load(beep(660.0, 0.18)).await;
        a.go = load(beep(990.0, 0.45)).await;
        a
    }

    /// Update the engine sound. `load` (0..1) makes it louder.
    pub fn engine(&mut self, rpm: f32, load: f32, on: bool) {
        if self.engine.is_empty() {
            return;
        }
        if on && self.enabled && !self.engine_playing {
            for (_, s) in &self.engine {
                play_sound(
                    s,
                    PlaySoundParams {
                        looped: true,
                        volume: 0.0,
                    },
                );
            }
            self.engine_playing = true;
        }
        if !self.engine_playing {
            return;
        }
        let master = if on && self.enabled {
            0.22 + 0.25 * load
        } else {
            0.0
        };
        let n = self.engine.len();
        let mut vols = vec![0.0; n];
        if master > 0.0 {
            let mut k = 0;
            while k + 1 < n && self.engine[k + 1].0 < rpm {
                k += 1;
            }
            if k + 1 < n && rpm > self.engine[k].0 {
                let t = ((rpm - self.engine[k].0) / (self.engine[k + 1].0 - self.engine[k].0))
                    .clamp(0.0, 1.0);
                vols[k] = (1.0 - t).sqrt() * master;
                vols[k + 1] = t.sqrt() * master;
            } else {
                vols[k] = master;
            }
        }
        for (i, (_, s)) in self.engine.iter().enumerate() {
            if (vols[i] - self.last_vols[i]).abs() > 0.002 {
                set_sound_volume(s, vols[i]);
                self.last_vols[i] = vols[i];
            }
        }
    }

    pub fn silence_engine(&mut self) {
        self.engine(0.0, 0.0, false);
    }

    fn once(&self, s: &Option<Sound>) {
        if self.enabled {
            if let Some(s) = s {
                play_sound_once(s);
            }
        }
    }
    pub fn clank(&self) {
        self.once(&self.clank);
    }
    pub fn crash(&self) {
        self.once(&self.crash);
    }
    pub fn beep(&self) {
        self.once(&self.beep);
    }
    pub fn go(&self) {
        self.once(&self.go);
    }
}
