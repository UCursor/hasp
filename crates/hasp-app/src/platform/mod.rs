//! Cross-platform OS abstraction layer for `hasp`.
//! Dispatches cleanly to native Windows (full Win32), macOS, or Linux backends.

#[cfg(windows)]
pub mod windows;
#[cfg(target_os = "macos")]
pub mod macos;
#[cfg(target_os = "linux")]
pub mod linux;
#[cfg(target_os = "linux")]
pub mod linux_tools;
#[cfg(target_os = "linux")]
pub mod linux_x11;

// Pure formatters/parsers for macOS and Linux are compiled under cfg(test)
// on other platforms too so CI/dev machines can verify their logic directly.
#[cfg(all(test, not(target_os = "macos")))]
pub mod macos;
#[cfg(all(test, not(target_os = "linux")))]
pub mod linux;

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveredPlatformApp {
    pub title: String,
    pub path: String,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ElemBounds {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlatformKind {
    Windows,
    MacOs,
    Linux,
    Other,
}

#[allow(dead_code)]
pub fn current_platform() -> PlatformKind {
    if cfg!(windows) {
        PlatformKind::Windows
    } else if cfg!(target_os = "macos") {
        PlatformKind::MacOs
    } else if cfg!(target_os = "linux") {
        PlatformKind::Linux
    } else {
        PlatformKind::Other
    }
}
