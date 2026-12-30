//! Notification-area icon and context menu for toolbx+.
//! Portions adapted from mrpicker (c) 2026 MrNizzy, MIT.

use crate::instance::WM_APP_TRAY;

pub const TRAY_ICON_ID: u32 = 1;
pub const TRAY_TOOLTIP: &str = "hasp  (Pick / Ruler / Zoom / Pin / Launcher)";

pub const MENU_PICK: u32 = 1;
pub const MENU_RULER: u32 = 2;
pub const MENU_ZOOM: u32 = 6;
pub const MENU_PIN: u32 = 7;
pub const MENU_LAUNCH: u32 = 3;
pub const MENU_SETTINGS: u32 = 4;
pub const MENU_QUIT: u32 = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayCommand {
    Pick,
    Ruler,
    Zoom,
    Pin,
    Launch,
    Settings,
    Quit,
}

#[cfg(windows)]
pub struct TrayIcon {
    data: windows::Win32::UI::Shell::NOTIFYICONDATAW,
    added: bool,
    _icon: Option<crate::appicon::AppIcon>,
}

#[cfg(windows)]
impl TrayIcon {
    pub fn install(hwnd: windows::Win32::Foundation::HWND) -> Result<Self, u32> {
        use windows::Win32::Foundation::{GetLastError, HINSTANCE};
        use windows::Win32::UI::Shell::{
            NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NOTIFYICONDATAW, Shell_NotifyIconW,
        };
        use windows::Win32::UI::WindowsAndMessaging::{IDI_APPLICATION, LoadIconW};

        let owned = crate::appicon::create_icon(32);
        let hicon = match owned.as_ref() {
            Some(i) => i.handle(),
            None => unsafe { LoadIconW(HINSTANCE::default(), IDI_APPLICATION) }
                .map_err(|e| e.code().0 as u32)?,
        };
        let mut data = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: TRAY_ICON_ID,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: WM_APP_TRAY,
            hIcon: hicon,
            ..Default::default()
        };
        fill_wide(&mut data.szTip, TRAY_TOOLTIP);
        let ok = unsafe { Shell_NotifyIconW(NIM_ADD, &data) };
        if ok.0 == 0 {
            return Err(unsafe { GetLastError().0 });
        }
        Ok(Self {
            data,
            added: true,
            _icon: owned,
        })
    }

    #[allow(dead_code)]
    pub fn notify(&self, title: &str, msg: &str, warning: bool) {
        use windows::Win32::UI::Shell::{NIF_INFO, NIIF_INFO, NIIF_WARNING, NIM_MODIFY, Shell_NotifyIconW};
        if !self.added {
            return;
        }
        let mut data = self.data;
        data.uFlags = NIF_INFO;
        data.dwInfoFlags = if warning { NIIF_WARNING } else { NIIF_INFO };
        data.Anonymous.uTimeout = 5000;
        fill_wide(&mut data.szInfoTitle, title);
        fill_wide(&mut data.szInfo, msg);
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &data);
        }
    }

    pub fn remove(&mut self) {
        use windows::Win32::UI::Shell::{NIM_DELETE, NOTIFY_ICON_DATA_FLAGS, Shell_NotifyIconW};
        if self.added {
            let mut data = self.data;
            data.uFlags = NOTIFY_ICON_DATA_FLAGS(0);
            unsafe {
                let _ = Shell_NotifyIconW(NIM_DELETE, &data);
            }
            self.added = false;
        }
    }
}

#[cfg(windows)]
impl Drop for TrayIcon {
    fn drop(&mut self) {
        self.remove();
    }
}

#[cfg(windows)]
fn fill_wide(buf: &mut [u16], s: &str) {
    buf.fill(0);
    for (i, u) in s.encode_utf16().enumerate() {
        if i + 1 >= buf.len() {
            break;
        }
        buf[i] = u;
    }
}

#[cfg(windows)]
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(windows)]
pub fn show_tray_menu(
    hwnd: windows::Win32::Foundation::HWND,
    hk_pick: &str,
    hk_ruler: &str,
    hk_zoom: &str,
    hk_launch: &str,
) -> Option<TrayCommand> {
    use windows::Win32::Foundation::{LPARAM, POINT, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, MF_SEPARATOR, MF_STRING,
        PostMessageW, SetForegroundWindow, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON,
        TrackPopupMenu, WM_NULL,
    };
    use windows::core::PCWSTR;

    let menu = unsafe { CreatePopupMenu() }.ok()?;
    let l_pick = wide(&format!("Pick Color\t{hk_pick}"));
    let l_ruler = wide(&format!("Ruler / Crosshair\t{hk_ruler}"));
    let l_zoom = wide(&format!("Screen Zoom\t{hk_zoom}"));
    let l_pin = wide("Element Pin");
    let l_launch = wide(&format!("Shortcuts Palette\t{hk_launch}"));
    let l_settings = wide("Settings…");
    let l_quit = wide("Quit hasp");

    let ok = unsafe {
        AppendMenuW(menu, MF_STRING, MENU_PICK as usize, PCWSTR(l_pick.as_ptr()))
            .and_then(|()| AppendMenuW(menu, MF_STRING, MENU_RULER as usize, PCWSTR(l_ruler.as_ptr())))
            .and_then(|()| AppendMenuW(menu, MF_STRING, MENU_ZOOM as usize, PCWSTR(l_zoom.as_ptr())))
            .and_then(|()| AppendMenuW(menu, MF_STRING, MENU_PIN as usize, PCWSTR(l_pin.as_ptr())))
            .and_then(|()| AppendMenuW(menu, MF_STRING, MENU_LAUNCH as usize, PCWSTR(l_launch.as_ptr())))
            .and_then(|()| AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null()))
            .and_then(|()| AppendMenuW(menu, MF_STRING, MENU_SETTINGS as usize, PCWSTR(l_settings.as_ptr())))
            .and_then(|()| AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null()))
            .and_then(|()| AppendMenuW(menu, MF_STRING, MENU_QUIT as usize, PCWSTR(l_quit.as_ptr())))
    };
    if ok.is_err() {
        unsafe {
            let _ = DestroyMenu(menu);
        }
        return None;
    }

    let mut pt = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(hwnd);
    }
    let id = unsafe {
        TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY,
            pt.x,
            pt.y,
            0,
            hwnd,
            None,
        )
    };
    unsafe {
        let _ = DestroyMenu(menu);
        let _ = PostMessageW(hwnd, WM_NULL, WPARAM(0), LPARAM(0));
    }
    match id.0 as u32 {
        MENU_PICK => Some(TrayCommand::Pick),
        MENU_RULER => Some(TrayCommand::Ruler),
        MENU_ZOOM => Some(TrayCommand::Zoom),
        MENU_PIN => Some(TrayCommand::Pin),
        MENU_LAUNCH => Some(TrayCommand::Launch),
        MENU_SETTINGS => Some(TrayCommand::Settings),
        MENU_QUIT => Some(TrayCommand::Quit),
        _ => None,
    }
}
