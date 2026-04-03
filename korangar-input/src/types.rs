/// Platform-agnostic key code enum.
///
/// Mirrors the subset of keys that Korangar actually uses for keybindings.
/// The main crate provides `From<winit::keyboard::KeyCode>` conversion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum InputKeyCode {
    // ── Alphanumeric ────────────────────────────────────
    Backquote,
    Backslash,
    BracketLeft,
    BracketRight,
    Comma,
    Digit0,
    Digit1,
    Digit2,
    Digit3,
    Digit4,
    Digit5,
    Digit6,
    Digit7,
    Digit8,
    Digit9,
    Equal,
    IntlBackslash,
    IntlRo,
    IntlYen,
    KeyA,
    KeyB,
    KeyC,
    KeyD,
    KeyE,
    KeyF,
    KeyG,
    KeyH,
    KeyI,
    KeyJ,
    KeyK,
    KeyL,
    KeyM,
    KeyN,
    KeyO,
    KeyP,
    KeyQ,
    KeyR,
    KeyS,
    KeyT,
    KeyU,
    KeyV,
    KeyW,
    KeyX,
    KeyY,
    KeyZ,
    Minus,
    Period,
    Quote,
    Semicolon,
    Slash,

    // ── Modifiers & control ─────────────────────────────
    AltLeft,
    AltRight,
    Backspace,
    CapsLock,
    ContextMenu,
    ControlLeft,
    ControlRight,
    Enter,
    SuperLeft,
    SuperRight,
    ShiftLeft,
    ShiftRight,
    Space,
    Tab,

    // ── Navigation ──────────────────────────────────────
    Delete,
    End,
    Home,
    Insert,
    PageDown,
    PageUp,
    ArrowDown,
    ArrowLeft,
    ArrowRight,
    ArrowUp,

    // ── Numpad ──────────────────────────────────────────
    NumLock,
    Numpad0,
    Numpad1,
    Numpad2,
    Numpad3,
    Numpad4,
    Numpad5,
    Numpad6,
    Numpad7,
    Numpad8,
    Numpad9,
    NumpadAdd,
    NumpadDecimal,
    NumpadDivide,
    NumpadEnter,
    NumpadEqual,
    NumpadMultiply,
    NumpadSubtract,

    // ── Function keys ───────────────────────────────────
    Escape,
    F1,
    F2,
    F3,
    F4,
    F5,
    F6,
    F7,
    F8,
    F9,
    F10,
    F11,
    F12,
    F13,
    F14,
    F15,
    F16,
    F17,
    F18,
    F19,
    F20,
    F21,
    F22,
    F23,
    F24,

    // ── Misc ────────────────────────────────────────────
    PrintScreen,
    ScrollLock,
    Pause,
}

/// Total number of InputKeyCode variants — used for fixed-size key state arrays.
pub const INPUT_KEY_COUNT: usize = InputKeyCode::Pause as usize + 1;

impl InputKeyCode {
    /// Convert to array index.
    pub fn index(self) -> usize {
        self as usize
    }

    /// Parse from the string name used in settings files.
    pub fn from_name(s: &str) -> Option<Self> {
        Some(match s {
            "Backquote" => Self::Backquote,
            "Backslash" => Self::Backslash,
            "BracketLeft" => Self::BracketLeft,
            "BracketRight" => Self::BracketRight,
            "Comma" => Self::Comma,
            "Digit0" => Self::Digit0,
            "Digit1" => Self::Digit1,
            "Digit2" => Self::Digit2,
            "Digit3" => Self::Digit3,
            "Digit4" => Self::Digit4,
            "Digit5" => Self::Digit5,
            "Digit6" => Self::Digit6,
            "Digit7" => Self::Digit7,
            "Digit8" => Self::Digit8,
            "Digit9" => Self::Digit9,
            "Equal" => Self::Equal,
            "IntlBackslash" => Self::IntlBackslash,
            "IntlRo" => Self::IntlRo,
            "IntlYen" => Self::IntlYen,
            "KeyA" => Self::KeyA,
            "KeyB" => Self::KeyB,
            "KeyC" => Self::KeyC,
            "KeyD" => Self::KeyD,
            "KeyE" => Self::KeyE,
            "KeyF" => Self::KeyF,
            "KeyG" => Self::KeyG,
            "KeyH" => Self::KeyH,
            "KeyI" => Self::KeyI,
            "KeyJ" => Self::KeyJ,
            "KeyK" => Self::KeyK,
            "KeyL" => Self::KeyL,
            "KeyM" => Self::KeyM,
            "KeyN" => Self::KeyN,
            "KeyO" => Self::KeyO,
            "KeyP" => Self::KeyP,
            "KeyQ" => Self::KeyQ,
            "KeyR" => Self::KeyR,
            "KeyS" => Self::KeyS,
            "KeyT" => Self::KeyT,
            "KeyU" => Self::KeyU,
            "KeyV" => Self::KeyV,
            "KeyW" => Self::KeyW,
            "KeyX" => Self::KeyX,
            "KeyY" => Self::KeyY,
            "KeyZ" => Self::KeyZ,
            "Minus" => Self::Minus,
            "Period" => Self::Period,
            "Quote" => Self::Quote,
            "Semicolon" => Self::Semicolon,
            "Slash" => Self::Slash,
            "AltLeft" => Self::AltLeft,
            "AltRight" => Self::AltRight,
            "Backspace" => Self::Backspace,
            "CapsLock" => Self::CapsLock,
            "ContextMenu" => Self::ContextMenu,
            "ControlLeft" => Self::ControlLeft,
            "ControlRight" => Self::ControlRight,
            "Enter" => Self::Enter,
            "SuperLeft" => Self::SuperLeft,
            "SuperRight" => Self::SuperRight,
            "ShiftLeft" => Self::ShiftLeft,
            "ShiftRight" => Self::ShiftRight,
            "Space" => Self::Space,
            "Tab" => Self::Tab,
            "Delete" => Self::Delete,
            "End" => Self::End,
            "Home" => Self::Home,
            "Insert" => Self::Insert,
            "PageDown" => Self::PageDown,
            "PageUp" => Self::PageUp,
            "ArrowDown" => Self::ArrowDown,
            "ArrowLeft" => Self::ArrowLeft,
            "ArrowRight" => Self::ArrowRight,
            "ArrowUp" => Self::ArrowUp,
            "NumLock" => Self::NumLock,
            "Numpad0" => Self::Numpad0,
            "Numpad1" => Self::Numpad1,
            "Numpad2" => Self::Numpad2,
            "Numpad3" => Self::Numpad3,
            "Numpad4" => Self::Numpad4,
            "Numpad5" => Self::Numpad5,
            "Numpad6" => Self::Numpad6,
            "Numpad7" => Self::Numpad7,
            "Numpad8" => Self::Numpad8,
            "Numpad9" => Self::Numpad9,
            "NumpadAdd" => Self::NumpadAdd,
            "NumpadDecimal" => Self::NumpadDecimal,
            "NumpadDivide" => Self::NumpadDivide,
            "NumpadEnter" => Self::NumpadEnter,
            "NumpadEqual" => Self::NumpadEqual,
            "NumpadMultiply" => Self::NumpadMultiply,
            "NumpadSubtract" => Self::NumpadSubtract,
            "Escape" => Self::Escape,
            "F1" => Self::F1,
            "F2" => Self::F2,
            "F3" => Self::F3,
            "F4" => Self::F4,
            "F5" => Self::F5,
            "F6" => Self::F6,
            "F7" => Self::F7,
            "F8" => Self::F8,
            "F9" => Self::F9,
            "F10" => Self::F10,
            "F11" => Self::F11,
            "F12" => Self::F12,
            "F13" => Self::F13,
            "F14" => Self::F14,
            "F15" => Self::F15,
            "F16" => Self::F16,
            "F17" => Self::F17,
            "F18" => Self::F18,
            "F19" => Self::F19,
            "F20" => Self::F20,
            "F21" => Self::F21,
            "F22" => Self::F22,
            "F23" => Self::F23,
            "F24" => Self::F24,
            "PrintScreen" => Self::PrintScreen,
            "ScrollLock" => Self::ScrollLock,
            "Pause" => Self::Pause,
            _ => return None,
        })
    }

    /// Convert to the string name used in settings files.
    pub fn name(self) -> &'static str {
        match self {
            Self::Backquote => "Backquote",
            Self::Backslash => "Backslash",
            Self::BracketLeft => "BracketLeft",
            Self::BracketRight => "BracketRight",
            Self::Comma => "Comma",
            Self::Digit0 => "Digit0",
            Self::Digit1 => "Digit1",
            Self::Digit2 => "Digit2",
            Self::Digit3 => "Digit3",
            Self::Digit4 => "Digit4",
            Self::Digit5 => "Digit5",
            Self::Digit6 => "Digit6",
            Self::Digit7 => "Digit7",
            Self::Digit8 => "Digit8",
            Self::Digit9 => "Digit9",
            Self::Equal => "Equal",
            Self::IntlBackslash => "IntlBackslash",
            Self::IntlRo => "IntlRo",
            Self::IntlYen => "IntlYen",
            Self::KeyA => "KeyA",
            Self::KeyB => "KeyB",
            Self::KeyC => "KeyC",
            Self::KeyD => "KeyD",
            Self::KeyE => "KeyE",
            Self::KeyF => "KeyF",
            Self::KeyG => "KeyG",
            Self::KeyH => "KeyH",
            Self::KeyI => "KeyI",
            Self::KeyJ => "KeyJ",
            Self::KeyK => "KeyK",
            Self::KeyL => "KeyL",
            Self::KeyM => "KeyM",
            Self::KeyN => "KeyN",
            Self::KeyO => "KeyO",
            Self::KeyP => "KeyP",
            Self::KeyQ => "KeyQ",
            Self::KeyR => "KeyR",
            Self::KeyS => "KeyS",
            Self::KeyT => "KeyT",
            Self::KeyU => "KeyU",
            Self::KeyV => "KeyV",
            Self::KeyW => "KeyW",
            Self::KeyX => "KeyX",
            Self::KeyY => "KeyY",
            Self::KeyZ => "KeyZ",
            Self::Minus => "Minus",
            Self::Period => "Period",
            Self::Quote => "Quote",
            Self::Semicolon => "Semicolon",
            Self::Slash => "Slash",
            Self::AltLeft => "AltLeft",
            Self::AltRight => "AltRight",
            Self::Backspace => "Backspace",
            Self::CapsLock => "CapsLock",
            Self::ContextMenu => "ContextMenu",
            Self::ControlLeft => "ControlLeft",
            Self::ControlRight => "ControlRight",
            Self::Enter => "Enter",
            Self::SuperLeft => "SuperLeft",
            Self::SuperRight => "SuperRight",
            Self::ShiftLeft => "ShiftLeft",
            Self::ShiftRight => "ShiftRight",
            Self::Space => "Space",
            Self::Tab => "Tab",
            Self::Delete => "Delete",
            Self::End => "End",
            Self::Home => "Home",
            Self::Insert => "Insert",
            Self::PageDown => "PageDown",
            Self::PageUp => "PageUp",
            Self::ArrowDown => "ArrowDown",
            Self::ArrowLeft => "ArrowLeft",
            Self::ArrowRight => "ArrowRight",
            Self::ArrowUp => "ArrowUp",
            Self::NumLock => "NumLock",
            Self::Numpad0 => "Numpad0",
            Self::Numpad1 => "Numpad1",
            Self::Numpad2 => "Numpad2",
            Self::Numpad3 => "Numpad3",
            Self::Numpad4 => "Numpad4",
            Self::Numpad5 => "Numpad5",
            Self::Numpad6 => "Numpad6",
            Self::Numpad7 => "Numpad7",
            Self::Numpad8 => "Numpad8",
            Self::Numpad9 => "Numpad9",
            Self::NumpadAdd => "NumpadAdd",
            Self::NumpadDecimal => "NumpadDecimal",
            Self::NumpadDivide => "NumpadDivide",
            Self::NumpadEnter => "NumpadEnter",
            Self::NumpadEqual => "NumpadEqual",
            Self::NumpadMultiply => "NumpadMultiply",
            Self::NumpadSubtract => "NumpadSubtract",
            Self::Escape => "Escape",
            Self::F1 => "F1",
            Self::F2 => "F2",
            Self::F3 => "F3",
            Self::F4 => "F4",
            Self::F5 => "F5",
            Self::F6 => "F6",
            Self::F7 => "F7",
            Self::F8 => "F8",
            Self::F9 => "F9",
            Self::F10 => "F10",
            Self::F11 => "F11",
            Self::F12 => "F12",
            Self::F13 => "F13",
            Self::F14 => "F14",
            Self::F15 => "F15",
            Self::F16 => "F16",
            Self::F17 => "F17",
            Self::F18 => "F18",
            Self::F19 => "F19",
            Self::F20 => "F20",
            Self::F21 => "F21",
            Self::F22 => "F22",
            Self::F23 => "F23",
            Self::F24 => "F24",
            Self::PrintScreen => "PrintScreen",
            Self::ScrollLock => "ScrollLock",
            Self::Pause => "Pause",
        }
    }
}

/// Serde support for `InputKeyCode` — serializes as its variant name string.
pub mod key_code_serde {
    use super::*;
    use serde::de::{self, Visitor};
    use serde::{Deserializer, Serializer};
    use std::fmt;

    pub fn serialize<S: Serializer>(key: &InputKeyCode, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(key.name())
    }

    struct KeyCodeVisitor;

    impl<'de> Visitor<'de> for KeyCodeVisitor {
        type Value = InputKeyCode;

        fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
            formatter.write_str("a key code name like \"KeyA\", \"Escape\", \"Space\"")
        }

        fn visit_str<E: de::Error>(self, value: &str) -> Result<InputKeyCode, E> {
            InputKeyCode::from_name(value).ok_or_else(|| E::custom(format!("unknown key code: {value}")))
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<InputKeyCode, D::Error> {
        deserializer.deserialize_str(KeyCodeVisitor)
    }
}

/// Mouse button (platform-agnostic).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InputMouseButton {
    Left,
    Right,
    Middle,
}

/// Mouse button with double-click detection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MouseClick {
    Left,
    Right,
    DoubleLeft,
    DoubleRight,
}

/// Screen position in physical pixels.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ScreenPosition {
    pub left: f32,
    pub top: f32,
}

/// Screen size/delta in physical pixels.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ScreenDelta {
    pub width: f32,
    pub height: f32,
}

impl std::ops::Sub for ScreenPosition {
    type Output = ScreenDelta;

    fn sub(self, rhs: Self) -> ScreenDelta {
        ScreenDelta {
            width: self.left - rhs.left,
            height: self.top - rhs.top,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_key_code_round_trip_all_variants() {
        // Every variant should survive name() → from_name() round-trip.
        for i in 0..INPUT_KEY_COUNT {
            // Safety: all values 0..INPUT_KEY_COUNT are valid InputKeyCode repr(u8) values.
            let key: InputKeyCode = unsafe { std::mem::transmute(i as u8) };
            let name = key.name();
            let parsed = InputKeyCode::from_name(name);
            assert_eq!(parsed, Some(key), "round-trip failed for {name}");
        }
    }

    #[test]
    fn input_key_code_index_matches_repr() {
        assert_eq!(InputKeyCode::Backquote.index(), 0);
        assert_eq!(InputKeyCode::Pause.index(), INPUT_KEY_COUNT - 1);
    }

    #[test]
    fn unknown_key_name_returns_none() {
        assert_eq!(InputKeyCode::from_name("NotAKey"), None);
        assert_eq!(InputKeyCode::from_name(""), None);
    }

    #[test]
    fn screen_position_subtraction() {
        let a = ScreenPosition { left: 100.0, top: 200.0 };
        let b = ScreenPosition { left: 30.0, top: 50.0 };
        let delta = a - b;
        assert_eq!(delta, ScreenDelta { width: 70.0, height: 150.0 });
    }
}
