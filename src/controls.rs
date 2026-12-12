//! Keyboard bindings the player can change in Options > Keyboard controls.
//!
//! Every action has two key slots. Bindings are saved in settings.json as
//! action name -> list of key names (for example "throttle": ["Up", "W"]),
//! so the file reads the same on Mac and Windows. Escape is reserved for
//! pause/back and can't be bound.

use macroquad::prelude::{is_key_down, is_key_pressed, KeyCode};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const SLOTS: usize = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Throttle,
    Brake,
    LeanForward,
    LeanBack,
    ShiftUp,
    ShiftDown,
    Gearbox,
    Pause,
    Restart,
    ZoomIn,
    ZoomOut,
    ZoomReset,
}

pub const ACTIONS: [Action; 12] = [
    Action::Throttle,
    Action::Brake,
    Action::LeanForward,
    Action::LeanBack,
    Action::ShiftUp,
    Action::ShiftDown,
    Action::Gearbox,
    Action::Pause,
    Action::Restart,
    Action::ZoomIn,
    Action::ZoomOut,
    Action::ZoomReset,
];

impl Action {
    fn index(self) -> usize {
        ACTIONS.iter().position(|a| *a == self).unwrap()
    }

    /// Name used in settings.json.
    pub fn id(self) -> &'static str {
        match self {
            Action::Throttle => "throttle",
            Action::Brake => "brake",
            Action::LeanForward => "lean_forward",
            Action::LeanBack => "lean_back",
            Action::ShiftUp => "shift_up",
            Action::ShiftDown => "shift_down",
            Action::Gearbox => "toggle_gearbox",
            Action::Pause => "pause",
            Action::Restart => "restart",
            Action::ZoomIn => "zoom_in",
            Action::ZoomOut => "zoom_out",
            Action::ZoomReset => "zoom_reset",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Action::Throttle => "Throttle",
            Action::Brake => "Brake",
            Action::LeanForward => "Lean forward (Modern physics)",
            Action::LeanBack => "Lean back (Modern physics)",
            Action::ShiftUp => "Shift up (manual gearbox)",
            Action::ShiftDown => "Shift down (manual gearbox)",
            Action::Gearbox => "Switch automatic / manual",
            Action::Pause => "Pause (Esc also pauses)",
            Action::Restart => "Restart race",
            Action::ZoomIn => "Zoom in",
            Action::ZoomOut => "Zoom out",
            Action::ZoomReset => "Reset zoom",
        }
    }

    fn defaults(self) -> [Option<KeyCode>; SLOTS] {
        use KeyCode::*;
        let (a, b) = match self {
            Action::Throttle => (Up, Some(W)),
            Action::Brake => (Down, Some(S)),
            Action::LeanForward => (Right, Some(D)),
            Action::LeanBack => (Left, Some(A)),
            Action::ShiftUp => (E, Some(Period)),
            Action::ShiftDown => (Q, Some(Comma)),
            Action::Gearbox => (T, None),
            Action::Pause => (P, None),
            Action::Restart => (R, None),
            Action::ZoomIn => (Equal, Some(KpAdd)),
            Action::ZoomOut => (Minus, Some(KpSubtract)),
            Action::ZoomReset => (Key0, None),
        };
        [Some(a), b]
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Controls {
    keys: [[Option<KeyCode>; SLOTS]; ACTIONS.len()],
}

impl Default for Controls {
    fn default() -> Self {
        let mut keys = [[None; SLOTS]; ACTIONS.len()];
        for (i, a) in ACTIONS.iter().enumerate() {
            keys[i] = a.defaults();
        }
        Controls { keys }
    }
}

impl Controls {
    pub fn get(&self, a: Action) -> [Option<KeyCode>; SLOTS] {
        self.keys[a.index()]
    }

    /// Bind `key` to an action's slot. A key does one thing only, so it is
    /// taken off any other action that had it.
    pub fn set(&mut self, a: Action, slot: usize, key: Option<KeyCode>) {
        if let Some(k) = key {
            if !bindable(k) {
                return;
            }
            for row in self.keys.iter_mut() {
                for s in row.iter_mut() {
                    if *s == Some(k) {
                        *s = None;
                    }
                }
            }
        }
        self.keys[a.index()][slot] = key;
    }

    /// Which action a key is bound to, if any.
    pub fn action_of(&self, key: KeyCode) -> Option<Action> {
        ACTIONS
            .iter()
            .copied()
            .find(|a| self.get(*a).contains(&Some(key)))
    }

    pub fn down(&self, a: Action) -> bool {
        self.get(a).iter().flatten().any(|k| is_key_down(*k))
    }

    pub fn pressed(&self, a: Action) -> bool {
        self.get(a).iter().flatten().any(|k| is_key_pressed(*k))
    }

    /// "Up / W" style text for messages, or "(unbound)".
    pub fn describe(&self, a: Action) -> String {
        let names: Vec<&str> = self
            .get(a)
            .iter()
            .flatten()
            .map(|k| key_label(*k))
            .collect();
        if names.is_empty() {
            "(unbound)".into()
        } else {
            names.join(" / ")
        }
    }
}

impl Serialize for Controls {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut m: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for a in ACTIONS {
            m.insert(
                a.id(),
                self.get(a).iter().flatten().map(|k| key_id(*k)).collect(),
            );
        }
        m.serialize(s)
    }
}

impl<'de> Deserialize<'de> for Controls {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let m: BTreeMap<String, Vec<String>> = BTreeMap::deserialize(d)?;
        let mut c = Controls::default();
        // First clear every action the file mentions, then bind, so a key
        // the player moved isn't left on its default action too.
        for a in ACTIONS {
            if m.contains_key(a.id()) {
                c.keys[a.index()] = [None; SLOTS];
            }
        }
        for a in ACTIONS {
            if let Some(names) = m.get(a.id()) {
                for (slot, n) in names.iter().take(SLOTS).enumerate() {
                    if let Some(k) = key_from_id(n) {
                        c.set(a, slot, Some(k));
                    }
                }
            }
        }
        Ok(c)
    }
}

/// Keys that can be bound (everything except Escape and oddities).
pub fn bindable(k: KeyCode) -> bool {
    !matches!(k, KeyCode::Escape | KeyCode::Unknown | KeyCode::Back)
        && key_from_id(key_id(k)).is_some()
}

const KEYS: &[(KeyCode, &str, &str)] = {
    use KeyCode::*;
    &[
        (Up, "Up", "Up arrow"),
        (Down, "Down", "Down arrow"),
        (Left, "Left", "Left arrow"),
        (Right, "Right", "Right arrow"),
        (Space, "Space", "Space"),
        (Enter, "Enter", "Enter"),
        (Tab, "Tab", "Tab"),
        (Backspace, "Backspace", "Backspace"),
        (Insert, "Insert", "Insert"),
        (Delete, "Delete", "Delete"),
        (PageUp, "PageUp", "Page Up"),
        (PageDown, "PageDown", "Page Down"),
        (Home, "Home", "Home"),
        (End, "End", "End"),
        (LeftShift, "LeftShift", "Left Shift"),
        (RightShift, "RightShift", "Right Shift"),
        (LeftControl, "LeftControl", "Left Ctrl"),
        (RightControl, "RightControl", "Right Ctrl"),
        (LeftAlt, "LeftAlt", "Left Alt/Option"),
        (RightAlt, "RightAlt", "Right Alt/Option"),
        (LeftSuper, "LeftSuper", "Left Cmd/Win"),
        (RightSuper, "RightSuper", "Right Cmd/Win"),
        (A, "A", "A"),
        (B, "B", "B"),
        (C, "C", "C"),
        (D, "D", "D"),
        (E, "E", "E"),
        (F, "F", "F"),
        (G, "G", "G"),
        (H, "H", "H"),
        (I, "I", "I"),
        (J, "J", "J"),
        (K, "K", "K"),
        (L, "L", "L"),
        (M, "M", "M"),
        (N, "N", "N"),
        (O, "O", "O"),
        (P, "P", "P"),
        (Q, "Q", "Q"),
        (R, "R", "R"),
        (S, "S", "S"),
        (T, "T", "T"),
        (U, "U", "U"),
        (V, "V", "V"),
        (W, "W", "W"),
        (X, "X", "X"),
        (Y, "Y", "Y"),
        (Z, "Z", "Z"),
        (Key0, "Key0", "0"),
        (Key1, "Key1", "1"),
        (Key2, "Key2", "2"),
        (Key3, "Key3", "3"),
        (Key4, "Key4", "4"),
        (Key5, "Key5", "5"),
        (Key6, "Key6", "6"),
        (Key7, "Key7", "7"),
        (Key8, "Key8", "8"),
        (Key9, "Key9", "9"),
        (Apostrophe, "Apostrophe", "'"),
        (Comma, "Comma", ","),
        (Minus, "Minus", "-"),
        (Period, "Period", "."),
        (Slash, "Slash", "/"),
        (Semicolon, "Semicolon", ";"),
        (Equal, "Equal", "="),
        (LeftBracket, "LeftBracket", "["),
        (Backslash, "Backslash", "\\"),
        (RightBracket, "RightBracket", "]"),
        (GraveAccent, "GraveAccent", "`"),
        (World1, "World1", "Intl 1"),
        (World2, "World2", "Intl 2"),
        (F1, "F1", "F1"),
        (F2, "F2", "F2"),
        (F3, "F3", "F3"),
        (F4, "F4", "F4"),
        (F5, "F5", "F5"),
        (F6, "F6", "F6"),
        (F7, "F7", "F7"),
        (F8, "F8", "F8"),
        (F9, "F9", "F9"),
        (F10, "F10", "F10"),
        (F11, "F11", "F11"),
        (F12, "F12", "F12"),
        (Kp0, "Kp0", "Num 0"),
        (Kp1, "Kp1", "Num 1"),
        (Kp2, "Kp2", "Num 2"),
        (Kp3, "Kp3", "Num 3"),
        (Kp4, "Kp4", "Num 4"),
        (Kp5, "Kp5", "Num 5"),
        (Kp6, "Kp6", "Num 6"),
        (Kp7, "Kp7", "Num 7"),
        (Kp8, "Kp8", "Num 8"),
        (Kp9, "Kp9", "Num 9"),
        (KpDecimal, "KpDecimal", "Num ."),
        (KpDivide, "KpDivide", "Num /"),
        (KpMultiply, "KpMultiply", "Num *"),
        (KpSubtract, "KpSubtract", "Num -"),
        (KpAdd, "KpAdd", "Num +"),
        (KpEnter, "KpEnter", "Num Enter"),
        (KpEqual, "KpEqual", "Num ="),
        (CapsLock, "CapsLock", "Caps Lock"),
        (Menu, "Menu", "Menu"),
    ]
};

pub fn key_id(k: KeyCode) -> &'static str {
    KEYS.iter().find(|e| e.0 == k).map(|e| e.1).unwrap_or("?")
}

pub fn key_label(k: KeyCode) -> &'static str {
    KEYS.iter().find(|e| e.0 == k).map(|e| e.2).unwrap_or("?")
}

pub fn key_from_id(s: &str) -> Option<KeyCode> {
    KEYS.iter().find(|e| e.1 == s).map(|e| e.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_have_no_duplicate_keys() {
        let c = Controls::default();
        let mut seen = Vec::new();
        for a in ACTIONS {
            for k in c.get(a).iter().flatten() {
                assert!(!seen.contains(k), "{:?} bound twice", k);
                assert!(bindable(*k));
                seen.push(*k);
            }
        }
    }

    #[test]
    fn rebinding_moves_the_key() {
        let mut c = Controls::default();
        c.set(Action::Throttle, 1, Some(KeyCode::Space));
        c.set(Action::Brake, 0, Some(KeyCode::Space));
        assert_eq!(c.get(Action::Throttle)[1], None);
        assert_eq!(c.action_of(KeyCode::Space), Some(Action::Brake));
        c.set(Action::Brake, 1, Some(KeyCode::Escape));
        assert_eq!(c.get(Action::Brake)[1], Some(KeyCode::S));
    }

    #[test]
    fn round_trips_through_json() {
        let mut c = Controls::default();
        c.set(Action::LeanForward, 0, Some(KeyCode::L));
        c.set(Action::LeanBack, 1, None);
        let j = serde_json::to_string(&c).unwrap();
        let back: Controls = serde_json::from_str(&j).unwrap();
        assert_eq!(c, back);
        // a file from an older version (no lean keys) keeps the defaults
        let old: Controls = serde_json::from_str(r#"{"throttle":["W"]}"#).unwrap();
        assert_eq!(old.get(Action::Throttle), [Some(KeyCode::W), None]);
        assert_eq!(old.get(Action::LeanForward)[0], Some(KeyCode::Right));
    }
}
