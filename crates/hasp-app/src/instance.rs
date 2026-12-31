//! Single-instance host window discovery and remote command forwarding.
//! Portions adapted from mrpicker (c) 2026 MrNizzy, MIT.

use crate::args::Command;

pub const HOST_CLASS_NAME: &str = "HaspHost";
pub const LEGACY_HOST_CLASS_NAME: &str = "ToolbxPlusHost";
pub const WM_APP_TRAY: u32 = 0x8000 + 1;
pub const WM_APP_REMOTE: u32 = 0x8000 + 2;
pub const WM_APP_LOOK_CHANGED: u32 = 0x8000 + 3;
pub const WM_APP_DO_PICK: u32 = 0x8000 + 4;
pub const WM_APP_DO_MEASURE: u32 = 0x8000 + 5;
pub const WM_APP_DO_LAUNCH: u32 = 0x8000 + 6;
pub const WM_APP_DO_SETTINGS: u32 = 0x8000 + 7;
pub const WM_APP_DO_ZOOM: u32 = 0x8000 + 8;
#[allow(dead_code)]
pub const WM_APP_HOLD_SHOW: u32 = 0x8000 + 9;
#[allow(dead_code)]
pub const WM_APP_HOLD_HIDE: u32 = 0x8000 + 10;
#[allow(dead_code)]
pub const WM_APP_ACTION: u32 = 0x8000 + 11;
pub const WM_APP_DO_ONBOARDING: u32 = 0x8000 + 12;
pub const WM_APP_DO_PIN: u32 = 0x8000 + 13;

pub const REMOTE_REPLY_STAY: isize = 0;
pub const REMOTE_REPLY_TAKEOVER: isize = 1;

pub const REMOTE_CMD_OPEN: u32 = 1;
pub const REMOTE_CMD_PICK: u32 = 2;
pub const REMOTE_CMD_MEASURE: u32 = 3;
pub const REMOTE_CMD_LAUNCH: u32 = 4;
pub const REMOTE_CMD_SETTINGS: u32 = 5;
pub const REMOTE_CMD_RESIDENT: u32 = 6;
pub const REMOTE_CMD_QUIT: u32 = 7;
pub const REMOTE_CMD_UNINSTALL: u32 = 8;
pub const REMOTE_CMD_ZOOM: u32 = 9;
pub const REMOTE_CMD_ONBOARDING: u32 = 10;
pub const REMOTE_CMD_PIN: u32 = 11;

pub fn host_class_wide() -> Vec<u16> {
    HOST_CLASS_NAME.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn encode_command(cmd: Command) -> u32 {
    match cmd {
        Command::Open => REMOTE_CMD_OPEN,
        Command::Pick => REMOTE_CMD_PICK,
        Command::Measure => REMOTE_CMD_MEASURE,
        Command::Zoom => REMOTE_CMD_ZOOM,
        Command::Pin => REMOTE_CMD_PIN,
        Command::Launch => REMOTE_CMD_LAUNCH,
        Command::Settings => REMOTE_CMD_SETTINGS,
        Command::Onboarding => REMOTE_CMD_ONBOARDING,
        Command::Resident => REMOTE_CMD_RESIDENT,
        Command::Quit => REMOTE_CMD_QUIT,
        Command::Uninstall { .. } => REMOTE_CMD_UNINSTALL,
    }
}

pub fn decode_command(code: u32) -> Option<Command> {
    match code {
        REMOTE_CMD_OPEN => Some(Command::Open),
        REMOTE_CMD_PICK => Some(Command::Pick),
        REMOTE_CMD_MEASURE => Some(Command::Measure),
        REMOTE_CMD_ZOOM => Some(Command::Zoom),
        REMOTE_CMD_PIN => Some(Command::Pin),
        REMOTE_CMD_LAUNCH => Some(Command::Launch),
        REMOTE_CMD_SETTINGS => Some(Command::Settings),
        REMOTE_CMD_ONBOARDING => Some(Command::Onboarding),
        REMOTE_CMD_RESIDENT => Some(Command::Resident),
        REMOTE_CMD_QUIT => Some(Command::Quit),
        REMOTE_CMD_UNINSTALL => Some(Command::Uninstall { purge: false }),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SendOutcome {
    Replied(isize),
    NoInstance,
    Failed(u32),
}

#[cfg(windows)]
fn find_window_by_class(name: &str) -> Option<windows::Win32::Foundation::HWND> {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, FindWindowW, HWND_MESSAGE};
    use windows::core::PCWSTR;

    let class_w: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
    let class = PCWSTR(class_w.as_ptr());
    unsafe {
        if let Ok(hwnd) = FindWindowW(class, PCWSTR::null())
            && !hwnd.0.is_null()
        {
            return Some(hwnd);
        }
        FindWindowExW(HWND_MESSAGE, HWND::default(), class, PCWSTR::null())
            .ok()
            .filter(|h| !h.0.is_null())
    }
}

#[cfg(windows)]
pub fn find_host_window() -> Option<windows::Win32::Foundation::HWND> {
    find_window_by_class(HOST_CLASS_NAME)
}

/// Gracefully closes any older `toolbx-plus` (0.6.x) host using the legacy `ToolbxPlusHost`
/// window class so upgrading to `hasp` never hits duplicate global hotkey conflicts.
#[cfg(windows)]
pub fn stop_legacy_host_if_running(sender_version: u32) -> bool {
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        SMTO_ABORTIFHUNG, SMTO_BLOCK, SendMessageTimeoutW,
    };

    let Some(hwnd) = find_window_by_class(LEGACY_HOST_CLASS_NAME) else {
        return false;
    };
    let mut result = 0usize;
    let _ = unsafe {
        SendMessageTimeoutW(
            hwnd,
            WM_APP_REMOTE,
            WPARAM(REMOTE_CMD_QUIT as usize),
            LPARAM(sender_version as isize),
            SMTO_ABORTIFHUNG | SMTO_BLOCK,
            1500,
            Some(&mut result),
        )
    };
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(2000);
    while std::time::Instant::now() < deadline {
        if find_window_by_class(LEGACY_HOST_CLASS_NAME).is_none() {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    false
}

#[cfg(windows)]
pub fn send_remote(cmd: Command, sender_version: u32) -> SendOutcome {
    use windows::Win32::Foundation::{GetLastError, LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        AllowSetForegroundWindow, GetWindowThreadProcessId, SMTO_ABORTIFHUNG, SMTO_BLOCK,
        SendMessageTimeoutW,
    };

    let Some(hwnd) = find_host_window() else {
        return SendOutcome::NoInstance;
    };
    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
    }
    if pid != 0 {
        let _ = unsafe { AllowSetForegroundWindow(pid) };
    }
    let mut result = 0usize;
    let res = unsafe {
        SendMessageTimeoutW(
            hwnd,
            WM_APP_REMOTE,
            WPARAM(encode_command(cmd) as usize),
            LPARAM(sender_version as isize),
            SMTO_ABORTIFHUNG | SMTO_BLOCK,
            2000,
            Some(&mut result),
        )
    };
    if res.0 == 0 {
        SendOutcome::Failed(unsafe { GetLastError().0 })
    } else {
        SendOutcome::Replied(result as isize)
    }
}

#[cfg(windows)]
pub fn wait_for_host_gone(timeout_ms: u64) -> bool {
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(timeout_ms);
    loop {
        if find_host_window().is_none() {
            return true;
        }
        if std::time::Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
}
