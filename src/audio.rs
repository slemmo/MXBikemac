//! Procedurally synthesized sound: no audio files are shipped.
//!
//! Each engine type is modelled as firing pulses (one per cylinder per cycle)
//! driven through an exhaust pipe and body resonances, plus exhaust rasp,
//! intake honk, gear whine and mechanical clatter. For play, every engine type
//! becomes a bank of seamless loops at different rpm, rendered both on and off
//! the throttle; the loops nearest the current rpm and throttle are
//! cross-faded.

use crate::bike::EngineSound;
use crate::physics::{IDLE_RPM, REDLINE_RPM};
use macroquad::audio::{
    load_sound_from_bytes, play_sound, play_sound_once, set_sound_volume, stop_sound,
    PlaySoundParams, Sound,
};
use macroquad::time::get_frame_time;
use std::f32::consts::{PI, TAU};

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

impl Rng {
    /// Uniform in 0..1.
    fn unit(&mut self) -> f32 {
        self.next() * 0.5 + 0.5
    }
    /// Roughly normal, mean 0 and standard deviation 1.
    fn gauss(&mut self) -> f32 {
        (self.next() + self.next() + self.next() + self.next()) * 0.866
    }
}

/// Second-order filter (RBJ cookbook biquad).
#[derive(Clone, Copy)]
struct Biquad {
    b: [f32; 3],
    a: [f32; 2],
}

impl Biquad {
    fn new(b: [f32; 3], a0: f32, a1: f32, a2: f32) -> Biquad {
        Biquad {
            b: [b[0] / a0, b[1] / a0, b[2] / a0],
            a: [a1 / a0, a2 / a0],
        }
    }
    fn coeffs(f: f32, q: f32) -> (f32, f32) {
        let w = TAU * f.min(RATE as f32 * 0.45) / RATE as f32;
        (w.cos(), w.sin() / (2.0 * q))
    }
    /// Band-pass with 0 dB peak gain.
    fn band(f: f32, q: f32) -> Biquad {
        let (c, al) = Self::coeffs(f, q);
        Biquad::new([al, 0.0, -al], 1.0 + al, -2.0 * c, 1.0 - al)
    }
    fn low(f: f32) -> Biquad {
        let (c, al) = Self::coeffs(f, std::f32::consts::FRAC_1_SQRT_2);
        let b = (1.0 - c) * 0.5;
        Biquad::new([b, 2.0 * b, b], 1.0 + al, -2.0 * c, 1.0 - al)
    }
    fn high(f: f32) -> Biquad {
        let (c, al) = Self::coeffs(f, std::f32::consts::FRAC_1_SQRT_2);
        let b = (1.0 + c) * 0.5;
        Biquad::new([b, -2.0 * b, b], 1.0 + al, -2.0 * c, 1.0 - al)
    }
    fn run(&self, x: &[f32]) -> Vec<f32> {
        let (mut x1, mut x2, mut y1, mut y2) = (0.0, 0.0, 0.0, 0.0);
        x.iter()
            .map(|&x0| {
                let y0 = self.b[0] * x0 + self.b[1] * x1 + self.b[2] * x2
                    - self.a[0] * y1
                    - self.a[1] * y2;
                x2 = x1;
                x1 = x0;
                y2 = y1;
                y1 = y0;
                y0
            })
            .collect()
    }
}

/// Feedback comb filter: the exhaust pipe's echo.
fn comb(x: &[f32], delay_s: f32, g: f32) -> Vec<f32> {
    let d = ((delay_s * RATE as f32) as usize).max(1);
    let mut y = vec![0.0f32; x.len()];
    for i in 0..x.len() {
        y[i] = x[i] + if i >= d { g * y[i - d] } else { 0.0 };
    }
    y
}

fn std_dev(x: &[f32]) -> f32 {
    let m = x.iter().sum::<f32>() / x.len() as f32;
    (x.iter().map(|v| (v - m) * (v - m)).sum::<f32>() / x.len() as f32).sqrt()
}

/// Recipe for one engine's sound.
#[derive(Clone, Copy)]
struct Voice {
    two_stroke: bool,
    /// When each cylinder fires, as a fraction of the engine cycle.
    fires: &'static [f32],
    idle: f32,
    redline: f32,
    pulse_ms: f32,
    jitter: f32,
    /// Chance of skipping a firing when lightly loaded at low revs.
    misfire: f32,
    /// Pulse strength with the throttle shut (1 = wide open).
    base: f32,
    pulse_noise: f32,
    pipe_ms: f32,
    pipe_g: f32,
    /// (frequency, Q, gain) body resonances.
    formants: &'static [(f32, f32, f32)],
    /// Upper resonances that swell "on the pipe" in the powerband.
    pipe_formants: &'static [(f32, f32, f32)],
    powerband: (f32, f32),
    thump: f32,
    rasp: f32,
    rasp_hp: f32,
    intake: f32,
    intake_f: f32,
    whine: f32,
    whine_ratio: f32,
    lp: f32,
    drive: f32,
    mech: f32,
    mech_f: f32,
    /// Overrun pops when the throttle snaps shut.
    pops: f32,
}

const BASE: Voice = Voice {
    two_stroke: true,
    fires: &[0.0],
    idle: 1700.0,
    redline: 9800.0,
    pulse_ms: 1.4,
    jitter: 0.12,
    misfire: 0.0,
    base: 0.35,
    pulse_noise: 0.3,
    pipe_ms: 3.6,
    pipe_g: 0.55,
    formants: &[],
    pipe_formants: &[],
    powerband: (0.45, 0.8),
    thump: 0.6,
    rasp: 0.3,
    rasp_hp: 2500.0,
    intake: 0.0,
    intake_f: 900.0,
    whine: 0.0,
    whine_ratio: 3.1,
    lp: 9000.0,
    drive: 1.6,
    mech: 0.12,
    mech_f: 2200.0,
    pops: 0.0,
};

fn voice(e: EngineSound) -> Voice {
    match e {
        EngineSound::TwoStroke250 => Voice {
            misfire: 0.3,
            formants: &[(160.0, 1.2, 1.0), (520.0, 2.0, 0.8), (1250.0, 3.0, 0.5)],
            pipe_formants: &[(2300.0, 2.5, 0.6), (3600.0, 3.0, 0.35)],
            rasp: 0.45,
            thump: 0.45,
            drive: 2.2,
            ..BASE
        },
        EngineSound::TwoStroke125 => Voice {
            idle: 2200.0,
            redline: 13000.0,
            pulse_ms: 1.0,
            misfire: 0.25,
            pipe_ms: 2.6,
            pipe_g: 0.6,
            formants: &[(260.0, 1.4, 0.8), (780.0, 2.0, 0.9), (1700.0, 3.0, 0.6)],
            pipe_formants: &[(3000.0, 2.5, 0.7), (4700.0, 3.5, 0.4)],
            powerband: (0.55, 0.88),
            rasp: 0.55,
            thump: 0.3,
            drive: 2.4,
            lp: 11000.0,
            ..BASE
        },
        EngineSound::FourStroke450 => Voice {
            two_stroke: false,
            idle: 1600.0,
            redline: 10500.0,
            pulse_ms: 3.2,
            jitter: 0.16,
            pipe_ms: 5.5,
            pipe_g: 0.45,
            base: 0.3,
            mech: 0.07,
            formants: &[(95.0, 1.0, 1.4), (330.0, 1.8, 0.8), (900.0, 2.5, 0.35)],
            pipe_formants: &[(1500.0, 2.0, 0.35), (2600.0, 2.5, 0.2)],
            powerband: (0.2, 0.7),
            rasp: 0.2,
            rasp_hp: 1800.0,
            thump: 1.1,
            intake: 0.25,
            intake_f: 650.0,
            whine: 0.03,
            whine_ratio: 2.9,
            lp: 7000.0,
            drive: 1.8,
            pops: 0.25,
            ..BASE
        },
        EngineSound::FourStroke250 => Voice {
            two_stroke: false,
            idle: 1900.0,
            redline: 13500.0,
            pulse_ms: 2.4,
            pipe_ms: 4.4,
            pipe_g: 0.5,
            base: 0.3,
            mech: 0.07,
            formants: &[(130.0, 1.1, 1.1), (450.0, 1.8, 0.9), (1150.0, 2.5, 0.5)],
            pipe_formants: &[(2000.0, 2.2, 0.45), (3300.0, 3.0, 0.25)],
            powerband: (0.45, 0.9),
            rasp_hp: 2200.0,
            thump: 0.8,
            intake: 0.35,
            intake_f: 800.0,
            whine: 0.04,
            whine_ratio: 3.3,
            lp: 8500.0,
            drive: 2.0,
            pops: 0.15,
            ..BASE
        },
        EngineSound::VintageTwoStroke => Voice {
            idle: 1400.0,
            redline: 8000.0,
            pulse_ms: 2.0,
            misfire: 0.35,
            pipe_ms: 4.5,
            pipe_g: 0.35,
            base: 0.4,
            jitter: 0.18,
            formants: &[(120.0, 1.0, 1.2), (420.0, 1.5, 0.9), (1000.0, 2.0, 0.6)],
            pipe_formants: &[(1800.0, 2.0, 0.5), (2900.0, 2.5, 0.4)],
            powerband: (0.35, 0.75),
            rasp: 0.6,
            rasp_hp: 1800.0,
            thump: 0.7,
            drive: 2.8,
            lp: 7500.0,
            ..BASE
        },
        // uneven 270-degree firing
        EngineSound::VTwin => Voice {
            two_stroke: false,
            fires: &[0.0, 0.375],
            idle: 1300.0,
            redline: 9500.0,
            pulse_ms: 3.0,
            pipe_ms: 5.0,
            pipe_g: 0.45,
            base: 0.3,
            mech: 0.07,
            formants: &[(110.0, 1.0, 1.3), (380.0, 1.8, 0.8), (950.0, 2.5, 0.4)],
            pipe_formants: &[(1600.0, 2.0, 0.35), (2700.0, 2.5, 0.2)],
            powerband: (0.3, 0.8),
            rasp: 0.2,
            rasp_hp: 1800.0,
            thump: 1.0,
            intake: 0.25,
            intake_f: 600.0,
            whine: 0.03,
            lp: 7000.0,
            drive: 1.8,
            pops: 0.15,
            ..BASE
        },
        EngineSound::TwinTwoStroke => Voice {
            fires: &[0.0, 0.5],
            idle: 1600.0,
            redline: 11000.0,
            pulse_ms: 1.2,
            misfire: 0.2,
            pipe_ms: 3.2,
            formants: &[(220.0, 1.2, 0.9), (650.0, 2.0, 0.8), (1500.0, 3.0, 0.5)],
            pipe_formants: &[(2600.0, 2.5, 0.6), (4000.0, 3.0, 0.35)],
            powerband: (0.5, 0.85),
            rasp: 0.45,
            thump: 0.35,
            drive: 2.2,
            lp: 10000.0,
            ..BASE
        },
        EngineSound::FourCylinder => Voice {
            two_stroke: false,
            fires: &[0.0, 0.25, 0.5, 0.75],
            idle: 1400.0,
            redline: 14000.0,
            pulse_ms: 1.8,
            jitter: 0.06,
            pipe_ms: 3.0,
            pipe_g: 0.5,
            base: 0.3,
            mech: 0.06,
            formants: &[(180.0, 1.2, 0.9), (600.0, 2.0, 0.9), (1400.0, 2.5, 0.6)],
            pipe_formants: &[(2400.0, 2.5, 0.5), (3800.0, 3.0, 0.3)],
            powerband: (0.5, 0.95),
            rasp: 0.25,
            intake: 0.4,
            intake_f: 1100.0,
            whine: 0.03,
            lp: 9500.0,
            drive: 1.8,
            pops: 0.1,
            ..BASE
        },
    }
}

impl Voice {
    fn cycles_per_rev(&self) -> f32 {
        if self.two_stroke {
            1.0
        } else {
            0.5
        }
    }

    /// Render a seamless loop of the engine held at `rpm` with throttle `load`
    /// (0..1). Returns the loop's exact rpm and its samples (not yet
    /// normalised).
    fn render_loop(&self, rpm: f32, load: f32, seed: u32) -> (f32, Vec<f32>) {
        let rate = RATE as f32;
        let cpr = self.cycles_per_rev();
        let fc = rpm / 60.0 * cpr;
        let k = (fc * 0.8).round().max(3.0); // about 0.8 s of whole cycles
        let n = (k / fc * rate).round() as usize;
        let fc = k * rate / n as f32;
        let rpm = fc * 60.0 / cpr;
        let norm = ((rpm - self.idle) / (self.redline - self.idle)).clamp(0.0, 1.2);
        let mut rng = Rng(seed | 1);

        // firing pulses, wrapped around the loop
        let mut exc = vec![0.0f32; n];
        let mut rasp = vec![0.0f32; n];
        let tau = self.pulse_ms / 1000.0 * (1.0 - 0.45 * norm.min(1.0));
        let klen = ((self.pulse_ms / 1000.0 * 5.0 * rate) as usize).min(n);
        for c in 0..k as usize {
            for off in self.fires {
                if rng.unit() < self.misfire * (1.0 - load) * (1.0 - norm * 2.5).max(0.0) {
                    continue;
                }
                let pos = ((c as f32 + off) / fc * rate) as usize;
                let amp =
                    (self.base + (1.0 - self.base) * load) * (1.0 + self.jitter * rng.gauss());
                for j in 0..klen {
                    let t = j as f32 / rate;
                    let shape = (-t / tau).exp() * (1.0 - (-t / (tau * 0.12)).exp());
                    let noise = rng.gauss();
                    let i = (pos + j) % n;
                    exc[i] += amp * shape * (1.0 + self.pulse_noise * noise);
                    rasp[i] += amp * shape * noise;
                }
            }
        }
        let mean = exc.iter().sum::<f32>() / n as f32;
        exc.iter_mut().for_each(|v| *v -= mean);
        let mut noise: Vec<f32> = (0..n).map(|_| rng.gauss()).collect();

        // run the filters over two laps so the second lap is in steady state
        let twice = |v: &mut Vec<f32>| v.extend_from_within(..);
        twice(&mut exc);
        twice(&mut rasp);
        twice(&mut noise);
        let m = 2 * n;

        let pipe = comb(&exc, self.pipe_ms / 1000.0, self.pipe_g);
        let (lo, hi) = self.powerband;
        let pb = ((norm - lo) / (hi - lo)).clamp(0.0, 1.0) * load;
        let mut out = vec![0.0f32; m];
        let add = |out: &mut Vec<f32>, src: &[f32], g: f32| {
            for (o, s) in out.iter_mut().zip(src) {
                *o += g * s;
            }
        };
        for &(f, q, g) in self.formants {
            add(&mut out, &Biquad::band(f, q).run(&pipe), g);
        }
        for &(f, q, g) in self.pipe_formants {
            add(
                &mut out,
                &Biquad::band(f, q).run(&pipe),
                g * (0.25 + 1.6 * pb),
            );
        }
        add(&mut out, &Biquad::low(220.0).run(&exc), self.thump);
        let r = Biquad::high(self.rasp_hp).run(&rasp);
        add(&mut out, &r, self.rasp * (0.4 + 0.8 * load));
        if self.intake > 0.0 {
            add(
                &mut out,
                &Biquad::band(self.intake_f, 3.0).run(&rasp),
                self.intake * load,
            );
        }
        let sd = std_dev(&out[n..]);
        if self.whine > 0.0 {
            let cycles = (rpm / 60.0 * self.whine_ratio * n as f32 / rate).round();
            let g = self.whine * (0.3 + norm) * sd;
            for (i, o) in out.iter_mut().enumerate() {
                *o += g * (TAU * cycles * (i % n) as f32 / n as f32).sin();
            }
        }
        // mechanical clatter, pulsing once per revolution
        let mech = Biquad::band(self.mech_f, 1.5).run(&noise);
        let msd = std_dev(&mech[n..]).max(1e-9);
        let revs = k / cpr;
        for (i, o) in out.iter_mut().enumerate() {
            let rev = (TAU * revs * (i % n) as f32 / n as f32).sin();
            *o += self.mech * sd * mech[i] / msd * (0.6 + 0.4 * rev);
        }
        let out = Biquad::high(35.0).run(&out);
        let out = Biquad::low(self.lp).run(&out);
        (rpm, out[n..].to_vec())
    }
}

/// Level that 99.7 % of samples stay under.
fn loud_level(x: &[f32]) -> f32 {
    let mut a: Vec<f32> = x.iter().map(|v| v.abs()).collect();
    let i = ((a.len() as f32 * 0.997) as usize).min(a.len() - 1);
    a.select_nth_unstable_by(i, |p, q| p.total_cmp(q));
    a[i]
}

/// Short exhaust pop for closing the throttle at high revs.
fn pop(seed: u32) -> Vec<f32> {
    let n = (RATE as f32 * 0.05) as usize;
    let mut rng = Rng(seed);
    let burst: Vec<f32> = (0..n)
        .map(|i| rng.gauss() * (-(i as f32) / (0.002 * RATE as f32)).exp())
        .collect();
    let mut out = Biquad::band(700.0, 0.8).run(&burst);
    let peak = out.iter().fold(0.0f32, |p, v| p.max(v.abs())).max(1e-9);
    out.iter_mut()
        .for_each(|v| *v = (*v / peak * 1.4).tanh() * 0.8);
    out
}

/// Every loop of one engine type, ready to play.
struct EngineBank {
    kind: EngineSound,
    idle: f32,
    redline: f32,
    /// Firings per revolution, for the pop rate.
    fires_per_rev: f32,
    pops_chance: f32,
    rpms: Vec<f32>,
    /// Loops with the throttle open and shut, one per entry of `rpms`.
    on: Vec<Sound>,
    off: Vec<Sound>,
    pops: Vec<Sound>,
}

impl EngineBank {
    fn build(kind: EngineSound) -> Option<EngineBank> {
        let v = voice(kind);
        let mut rpms = Vec::new();
        let mut on = Vec::new();
        let mut off = Vec::new();
        let mut rpm = v.idle * 0.9;
        let mut seed = 0x9e37_79b9u32 ^ (kind.index() as u32 * 7919);
        while rpm < v.redline * 1.1 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let (r, a) = v.render_loop(rpm, 1.0, seed);
            let (_, b) = v.render_loop(r, 0.12, seed ^ 0x5bd1_e995);
            rpms.push(r);
            on.push(a);
            off.push(b);
            rpm *= 1.08;
        }
        // one gain for the whole bank, so high revs stay louder than idle
        let level = on
            .iter()
            .chain(off.iter())
            .map(|l| loud_level(l))
            .fold(1e-9f32, f32::max);
        let norm = |l: Vec<f32>| -> Vec<f32> {
            l.into_iter()
                .map(|x| (x / level * v.drive).tanh() / v.drive.tanh() * 0.85)
                .collect()
        };
        let load = |l: Vec<f32>| block_on(load_sound_from_bytes(&wav(&norm(l)))).ok();
        let on: Option<Vec<Sound>> = on.into_iter().map(load).collect();
        let off: Option<Vec<Sound>> = off.into_iter().map(load).collect();
        let pops = if v.pops > 0.0 {
            (0..3)
                .filter_map(|i| block_on(load_sound_from_bytes(&wav(&pop(77 + i)))).ok())
                .collect()
        } else {
            Vec::new()
        };
        Some(EngineBank {
            kind,
            idle: v.idle,
            redline: v.redline,
            fires_per_rev: v.fires.len() as f32 * v.cycles_per_rev(),
            pops_chance: v.pops,
            rpms,
            on: on?,
            off: off?,
            pops,
        })
    }

    fn sounds(&self) -> impl Iterator<Item = &Sound> {
        self.off.iter().chain(self.on.iter())
    }
}

/// The preview's rev run: idle, a blip, a full pull, the limiter, then off.
/// Takes the time and last rpm; returns (rpm, throttle).
fn preview_revs(t: f32, rpm: f32, dt: f32) -> (f32, f32) {
    let span = REDLINE_RPM - IDLE_RPM;
    let ease = |rate: f32, target: f32| rpm + (target - rpm) * (rate * dt).min(1.0);
    match t {
        t if (0.7..0.95).contains(&t) => (ease(9.0, IDLE_RPM + span * 0.7), 0.8),
        t if (1.6..4.5).contains(&t) => {
            let u = (t - 1.6) / 2.9;
            (IDLE_RPM + span * u * (1.35 - 0.35 * u), 1.0)
        }
        t if (4.5..5.1).contains(&t) => (
            REDLINE_RPM * (1.0 - 0.025 * (0.5 + 0.5 * (TAU * 9.0 * t).sin())),
            1.0,
        ),
        t if t >= 5.1 => (ease(1.8, IDLE_RPM), 0.0),
        _ => (ease(5.0, IDLE_RPM), 0.0),
    }
}

/// Sounds load synchronously on desktop, so their futures finish on first poll.
fn block_on<F: std::future::Future>(f: F) -> F::Output {
    let mut f = std::pin::pin!(f);
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    loop {
        if let std::task::Poll::Ready(v) = f.as_mut().poll(&mut cx) {
            return v;
        }
    }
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

/// Length of the bike builder's "hear it" rev run, seconds.
const PREVIEW_SECS: f32 = 7.0;

pub struct Audio {
    pub enabled: bool,
    /// False when sound is muted for the whole run (no engine is ever built).
    live: bool,
    bank: Option<EngineBank>,
    engine_playing: bool,
    last_vols: Vec<f32>,
    /// Throttle, smoothed so the on/off cross-fade never clicks.
    load: f32,
    rng: Rng,
    pop_gap: f32,
    /// Bike builder preview: time into the rev run and its rpm.
    preview: Option<(f32, f32)>,
    clank: Option<Sound>,
    crash: Option<Sound>,
    beep: Option<Sound>,
    go: Option<Sound>,
}

async fn load(samples: Vec<f32>) -> Option<Sound> {
    load_sound_from_bytes(&wav(&samples)).await.ok()
}

impl Audio {
    pub fn disabled() -> Audio {
        Audio {
            enabled: false,
            live: false,
            bank: None,
            engine_playing: false,
            last_vols: Vec::new(),
            load: 0.0,
            rng: Rng(0x2545_f491),
            pop_gap: 0.0,
            preview: None,
            clank: None,
            crash: None,
            beep: None,
            go: None,
        }
    }

    pub async fn new(enabled: bool) -> Audio {
        let mut a = Audio::disabled();
        a.enabled = enabled;
        a.live = true;
        a.use_engine(EngineSound::default());
        a.clank = load(clank()).await;
        a.crash = load(crash()).await;
        a.beep = load(beep(660.0, 0.18)).await;
        a.go = load(beep(990.0, 0.45)).await;
        a
    }

    /// Switch the engine sound to `kind`, building its loops the first time.
    pub fn use_engine(&mut self, kind: EngineSound) {
        if !self.live || self.bank.as_ref().is_some_and(|b| b.kind == kind) {
            return;
        }
        if let Some(old) = self.bank.take() {
            old.sounds().for_each(stop_sound);
        }
        self.engine_playing = false;
        self.bank = EngineBank::build(kind);
        self.last_vols = vec![0.0; self.bank.as_ref().map_or(0, |b| b.rpms.len() * 2)];
    }

    /// Update the engine sound from the bike's `rpm` and throttle `load` (0..1).
    pub fn engine(&mut self, rpm: f32, load: f32, on: bool) {
        let Some(bank) = &self.bank else {
            return;
        };
        if on && self.enabled && !self.engine_playing {
            for s in bank.sounds() {
                play_sound(
                    s,
                    PlaySoundParams {
                        looped: true,
                        volume: 0.0,
                    },
                );
            }
            self.last_vols.iter_mut().for_each(|v| *v = 0.0);
            self.engine_playing = true;
        }
        if !self.engine_playing {
            return;
        }
        let dt = get_frame_time().min(0.1);
        self.load += (load.clamp(0.0, 1.0) - self.load) * (dt * 14.0).min(1.0);
        let audible = on && self.enabled;
        let master = if audible { 0.3 + 0.12 * self.load } else { 0.0 };
        // the bike's rev range maps onto this engine's rev range
        let norm = (rpm - IDLE_RPM) / (REDLINE_RPM - IDLE_RPM);
        let vrpm = bank.idle + norm * (bank.redline - bank.idle);
        let n = bank.rpms.len();
        let mut vols = vec![0.0; 2 * n];
        if master > 0.0 {
            let mut k = 0;
            while k + 1 < n && bank.rpms[k + 1] < vrpm {
                k += 1;
            }
            let t = if k + 1 < n {
                ((vrpm - bank.rpms[k]) / (bank.rpms[k + 1] - bank.rpms[k])).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let w_on = (self.load * 0.5 * PI).sin();
            let w_off = (self.load * 0.5 * PI).cos();
            for (j, w) in [(k, (1.0 - t).sqrt()), ((k + 1).min(n - 1), t.sqrt())] {
                vols[j] += w * w_off * master;
                vols[n + j] += w * w_on * master;
            }
        }
        for (i, s) in bank.sounds().enumerate() {
            if (vols[i] - self.last_vols[i]).abs() > 0.002 {
                set_sound_volume(s, vols[i]);
                self.last_vols[i] = vols[i];
            }
        }
        // pops and crackle on the overrun
        self.pop_gap -= dt;
        if audible && !bank.pops.is_empty() && load < 0.15 && norm > 0.3 && self.pop_gap <= 0.0 {
            let rate = bank.pops_chance * norm.min(1.0) * vrpm / 60.0 * bank.fires_per_rev;
            if self.rng.unit() < rate * dt * 0.35 {
                let i = (self.rng.unit() * bank.pops.len() as f32) as usize % bank.pops.len();
                play_sound(
                    &bank.pops[i],
                    PlaySoundParams {
                        looped: false,
                        volume: master * (0.6 + 0.6 * self.rng.unit()),
                    },
                );
                self.pop_gap = 0.04;
            }
        }
    }

    pub fn silence_engine(&mut self) {
        self.engine(0.0, 0.0, false);
    }

    /// Play a short rev run of `kind` (bike builder). Driven by `update_preview`.
    pub fn preview(&mut self, kind: EngineSound) {
        if !self.enabled {
            return;
        }
        self.use_engine(kind);
        self.preview = Some((0.0, IDLE_RPM));
    }

    pub fn stop_preview(&mut self) {
        if self.preview.take().is_some() {
            self.silence_engine();
        }
    }

    /// Call once per frame: advances a running preview.
    pub fn update_preview(&mut self) {
        let Some((t, rpm)) = self.preview else {
            return;
        };
        let dt = get_frame_time().min(0.1);
        let t = t + dt;
        let (rpm, load) = preview_revs(t, rpm, dt);
        if t > PREVIEW_SECS || !self.enabled {
            self.stop_preview();
            return;
        }
        self.preview = Some((t, rpm));
        self.engine(rpm, load, true);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_loops_are_seamless_and_sound() {
        for kind in EngineSound::ALL {
            let v = voice(kind);
            for (rpm, load) in [(v.idle, 0.12), (v.redline * 0.6, 1.0), (v.redline, 1.0)] {
                let (r, l) = v.render_loop(rpm, load, 99);
                assert!(
                    (r - rpm).abs() / rpm < 0.1,
                    "{kind:?} loop rpm {r} vs {rpm}"
                );
                assert!(l.iter().all(|x| x.is_finite()));
                let sd = std_dev(&l);
                assert!(sd > 1e-4, "{kind:?} is silent");
                // the jump from the last sample back to the first is no bigger
                // than the usual step between samples
                let steps: Vec<f32> = l.windows(2).map(|w| (w[1] - w[0]).abs()).collect();
                let mut sorted = steps.clone();
                sorted.sort_by(f32::total_cmp);
                let p99 = sorted[sorted.len() * 99 / 100];
                let wrap = (l[0] - l[l.len() - 1]).abs();
                assert!(wrap <= p99 * 1.5, "{kind:?} loop seam {wrap} vs {p99}");
            }
        }
    }
}
