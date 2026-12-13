//! A small immediate-mode UI drawn on a virtual 1280x720 canvas that scales
//! to the window.

use macroquad::prelude::*;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

pub const VW: f32 = 1280.0;
pub const VH: f32 = 720.0;

pub mod pal {
    use macroquad::color::Color;
    pub const fn rgb(r: u8, g: u8, b: u8) -> Color {
        Color::new(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0)
    }
    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color {
        Color::new(
            r as f32 / 255.0,
            g as f32 / 255.0,
            b as f32 / 255.0,
            a as f32 / 255.0,
        )
    }
    pub const BG: Color = rgb(22, 27, 36);
    pub const PANEL: Color = rgba(28, 34, 46, 235);
    pub const PANEL_EDGE: Color = rgb(58, 68, 88);
    pub const BUTTON: Color = rgb(44, 53, 70);
    pub const BUTTON_HOT: Color = rgb(62, 74, 96);
    pub const ACCENT: Color = rgb(255, 138, 42);
    pub const ACCENT_DIM: Color = rgb(170, 92, 30);
    pub const TEAL: Color = rgb(52, 196, 178);
    pub const TEXT: Color = rgb(236, 238, 242);
    pub const TEXT_DIM: Color = rgb(150, 160, 178);
    pub const RED: Color = rgb(235, 72, 64);
    pub const GREEN: Color = rgb(110, 210, 100);
}

pub fn id_of(s: &str) -> u64 {
    let mut h = DefaultHasher::new();
    s.hash(&mut h);
    h.finish()
}

pub struct Ui {
    pub s: f32,
    pub ox: f32,
    pub oy: f32,
    pub mouse: Vec2,
    pub mouse_delta: Vec2,
    pub pressed: bool,
    pub down: bool,
    pub released: bool,
    pub active: Option<u64>,
    pub focus: Option<u64>,
    pub chars: Vec<char>,
    /// Set when the mouse is over a widget this frame.
    pub over_widget: bool,
    pub wheel: f32,
}

impl Ui {
    pub fn new() -> Ui {
        Ui {
            s: 1.0,
            ox: 0.0,
            oy: 0.0,
            mouse: Vec2::ZERO,
            mouse_delta: Vec2::ZERO,
            pressed: false,
            down: false,
            released: false,
            active: None,
            focus: None,
            chars: Vec::new(),
            over_widget: false,
            wheel: 0.0,
        }
    }

    pub fn begin(&mut self) {
        let sw = screen_width();
        let sh = screen_height();
        self.s = (sw / VW).min(sh / VH);
        self.ox = (sw - VW * self.s) * 0.5;
        self.oy = (sh - VH * self.s) * 0.5;
        let (mx, my) = mouse_position();
        let m = vec2((mx - self.ox) / self.s, (my - self.oy) / self.s);
        self.mouse_delta = m - self.mouse;
        self.mouse = m;
        self.pressed = is_mouse_button_pressed(MouseButton::Left);
        self.down = is_mouse_button_down(MouseButton::Left);
        self.released = is_mouse_button_released(MouseButton::Left);
        if !self.down && !self.released {
            self.active = None;
        }
        self.chars.clear();
        while let Some(c) = get_char_pressed() {
            if !c.is_control() {
                self.chars.push(c);
            }
        }
        self.over_widget = false;
        self.wheel = mouse_wheel().1;
        if self.pressed {
            // clicking anywhere drops text focus; a text field re-grabs it
            self.focus = None;
        }
    }

    /// Only draw inside this virtual rectangle until `unclip`.
    pub fn clip(&self, x: f32, y: f32, w: f32, h: f32) {
        // the scissor rectangle is in framebuffer pixels (Retina is 2x)
        let d = macroquad::miniquad::window::dpi_scale();
        let p = self.to_screen(vec2(x, y));
        let mut gl = unsafe { get_internal_gl() };
        gl.flush();
        gl.quad_gl.scissor(Some((
            (p.x * d).floor() as i32,
            (p.y * d).floor() as i32,
            (w * self.s * d).ceil() as i32,
            (h * self.s * d).ceil() as i32,
        )));
    }

    pub fn unclip(&self) {
        let mut gl = unsafe { get_internal_gl() };
        gl.flush();
        gl.quad_gl.scissor(None);
    }

    /// Scroll wheel movement this frame in mouse-wheel notches (positive =
    /// away from the user). Trackpads give fractions for smooth scrolling.
    pub fn wheel_notches(&self) -> f32 {
        // what one notch reports: 120 on Windows, 10 on macOS (miniquad
        // scales line deltas by 10; trackpads send pixels), 1 on Linux
        let per_notch = if cfg!(windows) {
            120.0
        } else if cfg!(target_os = "macos") {
            10.0
        } else {
            1.0
        };
        (self.wheel / per_notch).clamp(-4.0, 4.0)
    }

    /// True when the pointer moved since the last frame.
    pub fn mouse_moved(&self) -> bool {
        self.mouse_delta.length_squared() > 0.01
    }

    pub fn typing(&self) -> bool {
        self.focus.is_some()
    }

    /// Virtual left edge/width that covers the whole window (for wide screens).
    pub fn full_rect(&self) -> Rect {
        let x0 = -self.ox / self.s;
        let y0 = -self.oy / self.s;
        Rect::new(x0, y0, screen_width() / self.s, screen_height() / self.s)
    }

    pub fn to_screen(&self, p: Vec2) -> Vec2 {
        vec2(p.x * self.s + self.ox, p.y * self.s + self.oy)
    }

    pub fn hit(&self, x: f32, y: f32, w: f32, h: f32) -> bool {
        let m = self.mouse;
        m.x >= x && m.x < x + w && m.y >= y && m.y < y + h
    }

    pub fn fill(&self, x: f32, y: f32, w: f32, h: f32, c: Color) {
        draw_rectangle(
            x * self.s + self.ox,
            y * self.s + self.oy,
            w * self.s,
            h * self.s,
            c,
        );
    }

    pub fn stroke(&self, x: f32, y: f32, w: f32, h: f32, t: f32, c: Color) {
        draw_rectangle_lines(
            x * self.s + self.ox,
            y * self.s + self.oy,
            w * self.s,
            h * self.s,
            t * self.s,
            c,
        );
    }

    pub fn line(&self, x1: f32, y1: f32, x2: f32, y2: f32, t: f32, c: Color) {
        let a = self.to_screen(vec2(x1, y1));
        let b = self.to_screen(vec2(x2, y2));
        draw_line(a.x, a.y, b.x, b.y, t * self.s, c);
    }

    fn px(&self, size: f32) -> u16 {
        (size * self.s).round().max(6.0) as u16
    }

    /// Draw text with its baseline at y.
    pub fn text(&self, t: &str, x: f32, y: f32, size: f32, c: Color) {
        let p = self.to_screen(vec2(x, y));
        draw_text(t, p.x.round(), p.y.round(), self.px(size) as f32, c);
    }

    pub fn text_width(&self, t: &str, size: f32) -> f32 {
        measure_text(t, None, self.px(size), 1.0).width / self.s
    }

    pub fn text_centered(&self, t: &str, cx: f32, cy: f32, size: f32, c: Color) {
        let w = self.text_width(t, size);
        self.text(t, cx - w * 0.5, cy + size * 0.32, size, c);
    }

    pub fn text_right(&self, t: &str, rx: f32, y: f32, size: f32, c: Color) {
        let w = self.text_width(t, size);
        self.text(t, rx - w, y, size, c);
    }

    /// Wrap text to a width; returns the number of lines drawn.
    pub fn text_wrapped(&self, t: &str, x: f32, y: f32, w: f32, size: f32, c: Color) -> usize {
        let mut line = String::new();
        let mut yy = y;
        let mut n = 0;
        for word in t.split_whitespace() {
            let cand = if line.is_empty() {
                word.to_string()
            } else {
                format!("{} {}", line, word)
            };
            if self.text_width(&cand, size) > w && !line.is_empty() {
                self.text(&line, x, yy, size, c);
                yy += size * 1.3;
                n += 1;
                line = word.to_string();
            } else {
                line = cand;
            }
        }
        if !line.is_empty() {
            self.text(&line, x, yy, size, c);
            n += 1;
        }
        n
    }

    pub fn panel(&self, x: f32, y: f32, w: f32, h: f32) {
        self.fill(x, y, w, h, pal::PANEL);
        self.stroke(x, y, w, h, 1.5, pal::PANEL_EDGE);
    }

    pub fn button(&mut self, x: f32, y: f32, w: f32, h: f32, label: &str) -> bool {
        self.button_sel(x, y, w, h, label, false)
    }

    pub fn button_sel(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        label: &str,
        selected: bool,
    ) -> bool {
        let hot = self.hit(x, y, w, h);
        if hot {
            self.over_widget = true;
        }
        let bg = if selected {
            pal::ACCENT_DIM
        } else if hot {
            pal::BUTTON_HOT
        } else {
            pal::BUTTON
        };
        self.fill(x, y, w, h, bg);
        self.stroke(
            x,
            y,
            w,
            h,
            1.5,
            if hot || selected {
                pal::ACCENT
            } else {
                pal::PANEL_EDGE
            },
        );
        let size = (h * 0.5).clamp(12.0, 24.0);
        self.text_centered(label, x + w * 0.5, y + h * 0.5, size, pal::TEXT);
        hot && self.pressed
    }

    pub fn toggle(&mut self, x: f32, y: f32, w: f32, h: f32, label: &str, v: &mut bool) -> bool {
        let text = format!("{}: {}", label, if *v { "On" } else { "Off" });
        if self.button_sel(x, y, w, h, &text, *v) {
            *v = !*v;
            return true;
        }
        false
    }

    /// Labeled horizontal slider. Returns true while the value changes.
    #[allow(clippy::too_many_arguments)]
    pub fn slider(
        &mut self,
        key: &str,
        x: f32,
        y: f32,
        w: f32,
        label: &str,
        value_text: &str,
        v: &mut f32,
        min: f32,
        max: f32,
    ) -> bool {
        let id = id_of(key);
        let bar_y = y + 20.0;
        let bar_h = 8.0;
        let hot = self.hit(x - 4.0, y, w + 8.0, 32.0);
        if hot {
            self.over_widget = true;
        }
        if hot && self.pressed {
            self.active = Some(id);
        }
        let mut changed = false;
        if self.active == Some(id) && self.down {
            let t = ((self.mouse.x - x) / w).clamp(0.0, 1.0);
            let nv = min + (max - min) * t;
            if (nv - *v).abs() > f32::EPSILON {
                *v = nv;
                changed = true;
            }
        }
        // fine-tune with the scroll wheel
        if hot && self.wheel.abs() > 0.0 {
            *v = (*v + (max - min) * 0.01 * self.wheel.signum()).clamp(min, max);
            changed = true;
        }
        self.text(
            label,
            x,
            y + 14.0,
            15.0,
            if hot { pal::TEXT } else { pal::TEXT_DIM },
        );
        self.text_right(value_text, x + w, y + 14.0, 15.0, pal::TEXT);
        let t = ((*v - min) / (max - min)).clamp(0.0, 1.0);
        self.fill(x, bar_y, w, bar_h, pal::BUTTON);
        self.fill(
            x,
            bar_y,
            w * t,
            bar_h,
            if self.active == Some(id) {
                pal::ACCENT
            } else {
                pal::ACCENT_DIM
            },
        );
        self.fill(x + w * t - 3.0, bar_y - 3.0, 6.0, bar_h + 6.0, pal::TEXT);
        changed
    }

    /// Single-line text field.
    pub fn text_field(
        &mut self,
        key: &str,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        text: &mut String,
        max_len: usize,
    ) -> bool {
        let id = id_of(key);
        let hot = self.hit(x, y, w, h);
        if hot {
            self.over_widget = true;
        }
        if hot && self.pressed {
            self.focus = Some(id);
        }
        let focused = self.focus == Some(id);
        let mut changed = false;
        if focused {
            for c in self.chars.drain(..) {
                if text.chars().count() < max_len {
                    text.push(c);
                    changed = true;
                }
            }
            if is_key_pressed(KeyCode::Backspace) {
                text.pop();
                changed = true;
            }
            if is_key_pressed(KeyCode::Enter)
                || is_key_pressed(KeyCode::KpEnter)
                || is_key_pressed(KeyCode::Escape)
            {
                self.focus = None;
            }
        }
        self.fill(
            x,
            y,
            w,
            h,
            if focused {
                pal::rgb(16, 20, 28)
            } else {
                pal::BUTTON
            },
        );
        self.stroke(
            x,
            y,
            w,
            h,
            1.5,
            if focused {
                pal::ACCENT
            } else {
                pal::PANEL_EDGE
            },
        );
        let size = (h * 0.5).clamp(12.0, 20.0);
        // show the tail of long text
        let mut shown: String = text.clone();
        while self.text_width(&shown, size) > w - 16.0 && !shown.is_empty() {
            shown.remove(0);
        }
        self.text(&shown, x + 8.0, y + h * 0.5 + size * 0.32, size, pal::TEXT);
        if focused && (get_time() * 2.0) as i64 % 2 == 0 {
            let cx = x + 8.0 + self.text_width(&shown, size) + 2.0;
            self.fill(cx, y + 6.0, 2.0, h - 12.0, pal::ACCENT);
        }
        changed
    }
}
