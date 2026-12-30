//! Multi-command global hotkey parser, unified validator, and RAII Win32 registrations.
//! Portions adapted from mrpicker (c) 2026 MrNizzy, MIT.

use std::fmt;

pub const DEFAULT_HOTKEY_PICK: &str = "Alt+Q";
pub const DEFAULT_HOTKEY_RULER: &str = "Alt+W";
pub const DEFAULT_HOTKEY_LAUNCH: &str = "Alt+D";
pub const DEFAULT_HOTKEY_ZOOM: &str = "Alt+E";
pub const DEFAULT_HOTKEY_PIN: &str = "Alt+X";

pub const HOTKEY_ID_PICK: i32 = 1;
pub const HOTKEY_ID_RULER: i32 = 2;
pub const HOTKEY_ID_LAUNCH: i32 = 3;
pub const HOTKEY_ID_ZOOM: i32 = 4;
pub const HOTKEY_ID_PIN: i32 = 5;
pub const HOTKEY_ID_APP_BASE: i32 = 100;

pub const MOD_ALT: u32 = 0x0001;
pub const MOD_CONTROL: u32 = 0x0002;
pub const MOD_SHIFT: u32 = 0x0004;
pub const MOD_WIN: u32 = 0x0008;
pub const MOD_NOREPEAT: u32 = 0x4000;

pub const VK_ESCAPE: u32 = 0x1B;
pub const ERROR_HOTKEY_ALREADY_REGISTERED: u32 = 1409;
const HRESULT_HOTKEY_CONFLICT: u32 = 0x8007_0000 | 1409;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Hotkey {
    pub modifiers: u32,
    pub vk: u32,
}

impl Hotkey {
    pub fn new(modifiers: u32, vk: u32) -> Self {
        Self {
            modifiers: modifiers & (MOD_CONTROL | MOD_ALT | MOD_SHIFT | MOD_WIN),
            vk,
        }
    }

    pub fn win_modifiers(self) -> u32 {
        self.modifiers | MOD_NOREPEAT
    }

    pub fn format(self) -> String {
        let mut parts = Vec::new();
        if self.modifiers & MOD_CONTROL != 0 {
            parts.push("Ctrl".to_string());
        }
        if self.modifiers & MOD_ALT != 0 {
            parts.push("Alt".to_string());
        }
        if self.modifiers & MOD_SHIFT != 0 {
            parts.push("Shift".to_string());
        }
        if self.modifiers & MOD_WIN != 0 {
            parts.push("Win".to_string());
        }
        parts.push(format_vk(self.vk));
        parts.join("+")
    }
}

fn format_vk(vk: u32) -> String {
    if (b'A' as u32..=b'Z' as u32).contains(&vk) || (b'0' as u32..=b'9' as u32).contains(&vk) {
        return char::from_u32(vk).map(|c| c.to_string()).unwrap_or_default();
    }
    if (0x70..=0x87).contains(&vk) {
        return format!("F{}", vk - 0x70 + 1);
    }
    match vk {
        0x20 => "Space".to_string(),
        0x09 => "Tab".to_string(),
        0x0D => "Enter".to_string(),
        0x1B => "Esc".to_string(),
        0x2C => "PrintScreen".to_string(),
        0xC0 => "`".to_string(),
        0xBD => "-".to_string(),
        0xBB => "=".to_string(),
        0xDB => "[".to_string(),
        0xDD => "]".to_string(),
        0xDC => "\\".to_string(),
        0xBA => ";".to_string(),
        0xDE => "'".to_string(),
        0xBC => ",".to_string(),
        0xBE => ".".to_string(),
        0xBF => "/".to_string(),
        other => format!("VK_{other:02X}"),
    }
}

fn parse_key(token: &str) -> Option<u32> {
    let upper = token.to_ascii_uppercase();
    if upper.len() == 1 {
        let b = upper.as_bytes()[0];
        if b.is_ascii_uppercase() || b.is_ascii_digit() {
            return Some(b as u32);
        }
        return match b {
            b'`' | b'~' => Some(0xC0),
            b'-' => Some(0xBD),
            b'=' => Some(0xBB),
            b'[' => Some(0xDB),
            b']' => Some(0xDD),
            b'\\' => Some(0xDC),
            b';' => Some(0xBA),
            b'\'' => Some(0xDE),
            b',' => Some(0xBC),
            b'.' => Some(0xBE),
            b'/' => Some(0xBF),
            _ => None,
        };
    }
    match upper.as_str() {
        "SPACE" => return Some(0x20),
        "TAB" => return Some(0x09),
        "ENTER" | "RETURN" => return Some(0x0D),
        "ESC" | "ESCAPE" => return Some(0x1B),
        "PRINTSCREEN" | "PRTSC" | "SNAPSHOT" => return Some(0x2C),
        _ => {}
    }
    if let Some(rest) = upper.strip_prefix('F')
        && let Ok(n) = rest.parse::<u32>()
        && (1..=24).contains(&n)
    {
        return Some(0x70 + n - 1);
    }
    None
}

pub fn is_modifier_vk(vk: u32) -> bool {
    matches!(vk, 0x10 | 0x11 | 0x12 | 0x5B | 0x5C | 0xA0..=0xA5)
}

fn is_supported_vk(vk: u32) -> bool {
    (b'A' as u32..=b'Z' as u32).contains(&vk)
        || (b'0' as u32..=b'9' as u32).contains(&vk)
        || (0x70..=0x87).contains(&vk)
        || matches!(
            vk,
            0x20 | 0x09 | 0x0D | 0x2C | 0xC0 | 0xBD | 0xBB | 0xDB | 0xDD | 0xDC | 0xBA | 0xDE | 0xBC | 0xBE | 0xBF
        )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChordError {
    Empty,
    ModifierOnly,
    MissingModifier,
    ReservedKey,
    UnsupportedKey,
    MultipleKeys,
}

impl fmt::Display for ChordError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            ChordError::Empty => "hotkey is empty",
            ChordError::ModifierOnly => "modifier key alone is not valid",
            ChordError::MissingModifier => "add Ctrl, Alt, Shift, or Win (F13-F24 can stand alone)",
            ChordError::ReservedKey => "Esc is reserved for cancel",
            ChordError::UnsupportedKey => "unsupported key",
            ChordError::MultipleKeys => "only one main key allowed",
        })
    }
}

/// Shared validator used by both the string parser and the live chord recorder.
pub fn validate_chord(modifiers: u32, vk: u32) -> Result<Hotkey, ChordError> {
    if is_modifier_vk(vk) {
        return Err(ChordError::ModifierOnly);
    }
    if vk == VK_ESCAPE {
        return Err(ChordError::ReservedKey);
    }
    if !is_supported_vk(vk) {
        return Err(ChordError::UnsupportedKey);
    }
    let mods = modifiers & (MOD_CONTROL | MOD_ALT | MOD_SHIFT | MOD_WIN);
    // Allow standalone F13-F24 for power-user macro keys; all other chords require a modifier.
    let is_ext_fn = (0x7C..=0x87).contains(&vk);
    if mods == 0 && !is_ext_fn {
        return Err(ChordError::MissingModifier);
    }
    Ok(Hotkey::new(mods, vk))
}

pub fn parse_hotkey(spec: &str) -> Result<Hotkey, ChordError> {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return Err(ChordError::Empty);
    }
    let mut modifiers = 0u32;
    let mut vk: Option<u32> = None;
    for raw in trimmed.split('+') {
        let token = raw.trim();
        if token.is_empty() {
            return Err(ChordError::Empty);
        }
        match token.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => modifiers |= MOD_CONTROL,
            "alt" => modifiers |= MOD_ALT,
            "shift" => modifiers |= MOD_SHIFT,
            "win" | "windows" | "meta" => modifiers |= MOD_WIN,
            _ => {
                let code = parse_key(token).ok_or(ChordError::UnsupportedKey)?;
                if vk.replace(code).is_some() {
                    return Err(ChordError::MultipleKeys);
                }
            }
        }
    }
    let vk = vk.ok_or(ChordError::ModifierOnly)?;
    validate_chord(modifiers, vk)
}

pub fn modifier_bits(ctrl: bool, alt: bool, shift: bool, win: bool) -> u32 {
    (if ctrl { MOD_CONTROL } else { 0 })
        | (if alt { MOD_ALT } else { 0 })
        | (if shift { MOD_SHIFT } else { 0 })
        | (if win { MOD_WIN } else { 0 })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyErrorKind {
    Conflict,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HotkeyError {
    pub kind: HotkeyErrorKind,
    pub code: u32,
}

impl HotkeyError {
    pub fn from_code(code: u32) -> Self {
        let kind = if code == ERROR_HOTKEY_ALREADY_REGISTERED || code == HRESULT_HOTKEY_CONFLICT {
            HotkeyErrorKind::Conflict
        } else {
            HotkeyErrorKind::Other
        };
        Self { kind, code }
    }
}

impl fmt::Display for HotkeyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.kind {
            HotkeyErrorKind::Conflict => write!(f, "already used by another app (error {})", self.code),
            HotkeyErrorKind::Other => write!(f, "hotkey registration failed (error {})", self.code),
        }
    }
}

#[cfg(windows)]
pub use platform::HotkeyRegistration;

#[cfg(windows)]
mod platform {
    use super::{Hotkey, HotkeyError};
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        HOT_KEY_MODIFIERS, RegisterHotKey, UnregisterHotKey,
    };

    pub struct HotkeyRegistration {
        hwnd: HWND,
        id: i32,
        pub hotkey: Hotkey,
        active: bool,
    }

    impl HotkeyRegistration {
        pub fn register(hwnd: HWND, id: i32, hotkey: Hotkey) -> Result<Self, HotkeyError> {
            unsafe {
                RegisterHotKey(hwnd, id, HOT_KEY_MODIFIERS(hotkey.win_modifiers()), hotkey.vk)
            }
            .map_err(|e| HotkeyError::from_code(e.code().0 as u32))?;
            Ok(Self {
                hwnd,
                id,
                hotkey,
                active: true,
            })
        }

        pub fn unregister(&mut self) {
            if self.active {
                unsafe {
                    let _ = UnregisterHotKey(self.hwnd, self.id);
                }
                self.active = false;
            }
        }
    }

    impl Drop for HotkeyRegistration {
        fn drop(&mut self) {
            self.unregister();
        }
    }
}
