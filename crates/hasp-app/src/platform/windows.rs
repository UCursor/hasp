//! Windows native platform backend entry point.
//! Full Win32 overlays, UIA probing, tray, DWM glass, and COM icon extraction live
//! in the sibling Win32 modules under `crate::*`.

#[allow(dead_code)]
pub const BACKEND_NAME: &str = "win32-native";
