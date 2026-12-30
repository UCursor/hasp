//! OLED monochrome App Shortcuts Palette (v0.3.0):
//! - Real native Windows app & folder icons via `SHGetFileInfoW` (`IconCache`)
//! - Zero default apps & zero website launch entries
//! - Crisp `IDC_ARROW` cursor (zero loading spinner!)
//! - Honors `look.json` colors & glass DWM backdrop
//! - Traveling hairline border beam + gliding spring selection pill

use crate::launch_spec::LaunchEntry;
use crate::look::Palette;

pub enum LauncherOutcome {
    #[allow(dead_code)]
    Launched(LaunchEntry),
    OpenSettingsLauncher,
    Cancelled,
}

#[cfg(windows)]
pub fn run_launcher_popup(entries: &[LaunchEntry], palette: &Palette) -> LauncherOutcome {
    use crate::anim::{BorderBeam, Spring, SpringConfig};
    use crate::app_icon_extract::win::IconCache;
    use crate::color_core::{Rgb, blend_over_rgb};
    use crate::hotkey::HOTKEY_ID_LAUNCH;
    use crate::launch::execute_entry;
    use crate::launch_spec::{LaunchKind, filter_entries};
    use crate::raster::{Canvas, IconKind};
    use crate::text::win::{Align, CachedDib, Fonts, draw_text, fix_alpha_opaque};
    use std::cell::RefCell;
    use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, RPC_E_CHANGED_MODE, WPARAM};
    use windows::Win32::Graphics::Dwm::{
        DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
        DwmSetWindowAttribute, DWMWCP_ROUND,
    };
    use windows::Win32::Graphics::Gdi::{BeginPaint, BitBlt, EndPaint, InvalidateRect, PAINTSTRUCT, SRCCOPY};
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        VK_BACK, VK_DOWN, VK_ESCAPE, VK_RETURN, VK_UP,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClientRect,
        GetMessageW, GetSystemMetrics, IDC_ARROW, KillTimer, LoadCursorW, MSG, PostMessageW,
        RegisterClassW, SM_CXSCREEN, SM_CYSCREEN, SW_SHOW, SetCursor, SetForegroundWindow,
        SetTimer, SetWindowPos, ShowWindow, SWP_NOMOVE, SWP_NOZORDER, TranslateMessage,
        WM_ACTIVATE, WM_CHAR, WM_DESTROY, WM_HOTKEY, WM_KEYDOWN, WM_LBUTTONDOWN, WM_MOUSEMOVE,
        WM_NULL, WM_PAINT, WM_SETCURSOR, WM_TIMER, WNDCLASSW, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
        WS_POPUP,
    };
    use windows::core::PCWSTR;

    struct ComGuard(bool);
    impl ComGuard {
        fn enter() -> Self {
            let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
            let owned = hr.is_ok();
            let _ = hr == RPC_E_CHANGED_MODE;
            Self(owned)
        }
    }
    impl Drop for ComGuard {
        fn drop(&mut self) {
            if self.0 {
                unsafe { CoUninitialize() };
            }
        }
    }

    const POPUP_CLS: &str = "HaspLauncher";
    const W: i32 = 580;
    const SEARCH_H: i32 = 56;
    const ROW_H: i32 = 46;
    const MAX_ROWS: usize = 7;
    const FOOTER_H: i32 = 34;
    const PAD: i32 = 10;
    const TIMER_ID: usize = 1;

    struct State {
        entries: Vec<LaunchEntry>,
        query: String,
        selected: usize,
        hover: Option<usize>,
        palette: Palette,
        fonts: Fonts,
        icons: IconCache,
        canvas: Canvas,
        dib: CachedDib,
        sel_y: Spring,
        beam: BorderBeam,
        timer_on: bool,
        activated: bool,
        done: bool,
        opened_at: std::time::Instant,
        pending_launch: Option<LaunchEntry>,
        outcome: LauncherOutcome,
        last_tick: std::time::Instant,
    }

    impl State {
        fn visible(&self) -> Vec<(usize, &LaunchEntry, i32)> {
            let mut v = filter_entries(&self.entries, &self.query);
            v.truncate(MAX_ROWS);
            v
        }

        fn window_height(&self) -> i32 {
            let rows = self.visible().len().max(1) as i32;
            SEARCH_H + PAD + rows * ROW_H + FOOTER_H + 8
        }
    }

    thread_local! {
        static LSTATE: RefCell<Option<State>> = const { RefCell::new(None) };
    }

    fn request_close(hwnd: HWND) {
        LSTATE.with(|s| {
            if let Ok(mut g) = s.try_borrow_mut() && let Some(st) = g.as_mut() {
                st.done = true;
            }
        });
        // Wake GetMessageW without touching thread WM_QUIT (prevents double-quit killing host!).
        unsafe { let _ = PostMessageW(hwnd, WM_NULL, WPARAM(0), LPARAM(0)); }
    }

    fn ensure_timer(hwnd: HWND, st: &mut State, active: bool) {
        if active && !st.timer_on {
            unsafe { let _ = SetTimer(hwnd, TIMER_ID, 16, None); }
            st.timer_on = true;
            st.last_tick = std::time::Instant::now();
        } else if !active && st.timer_on {
            unsafe { let _ = KillTimer(hwnd, TIMER_ID); }
            st.timer_on = false;
        }
    }

    fn paint(hwnd: HWND, st: &mut State) {
        let mut rc = RECT::default();
        unsafe { let _ = GetClientRect(hwnd, &mut rc); }
        let w = (rc.right - rc.left).max(1);
        let h = (rc.bottom - rc.top).max(1);
        st.canvas.resize_if_needed(w, h);

        let p = &st.palette;
        let bg = p.window;
        let card = p.card;
        st.canvas.clear(bg);
        st.canvas.fill_squircle(0, 0, w, h, 14.0, bg, Some((p.border, 1.0)));

        // Search input bar with subtle monochrome border beam.
        let sx = PAD;
        let sy = PAD;
        let sw = w - PAD * 2;
        let sh = SEARCH_H - 12;
        st.canvas.fill_squircle(sx, sy, sw, sh, 10.0, card, Some((p.border, 1.0)));
        if st.beam.active {
            st.canvas.stroke_squircle_beam(sx, sy, sw, sh, 10.0, st.beam.normalized(), p.accent, 0.55);
        }
        st.canvas.draw_icon(IconKind::Search, sx as f32 + 20.0, sy as f32 + sh as f32 * 0.5, 16.0, p.text_secondary, 0.9);

        let list_y = sy + sh + PAD;
        st.canvas.fill_rect(PAD, list_y - 5, sw, 1, p.divider);

        let vis: Vec<LaunchEntry> = st.visible().into_iter().map(|(_, e, _)| e.clone()).collect();
        let mut fallback_icons: Vec<(usize, IconKind, i32)> = Vec::new();
        if !vis.is_empty() {
            let sel_idx = st.selected.min(vis.len() - 1);
            let target_y = (list_y + sel_idx as i32 * ROW_H) as f32;
            if (st.sel_y.target - target_y).abs() > 0.1 {
                st.sel_y.set_target(target_y);
            }
            let pill_y = st.sel_y.value.round() as i32;
            let pill_fill = if p.is_dark {
                blend_over_rgb(bg, Rgb::WHITE, 0.085)
            } else {
                blend_over_rgb(bg, Rgb::BLACK, 0.07)
            };
            st.canvas.fill_squircle(PAD, pill_y + 2, sw, ROW_H - 4, 10.0, pill_fill, Some((p.border, 1.0)));

            for (i, entry) in vis.iter().enumerate() {
                let ry = list_y + i as i32 * ROW_H;
                if st.hover == Some(i) && i != sel_idx {
                    st.canvas.fill_squircle(PAD, ry + 2, sw, ROW_H - 4, 10.0, p.hover, None);
                }
                let icon_bg = if i == sel_idx {
                    blend_over_rgb(pill_fill, p.accent, 0.10)
                } else {
                    card
                };
                st.canvas.fill_squircle(PAD + 10, ry + 9, 28, 28, 8.0, icon_bg, Some((p.border, 1.0)));
                if st.icons.has_icon(&entry.target) {
                    fallback_icons.push((i, IconKind::App, ry));
                } else {
                    let ik = match entry.kind {
                        LaunchKind::Folder => IconKind::Folder,
                        _ => IconKind::App,
                    };
                    st.canvas.draw_icon(ik, (PAD + 24) as f32, (ry + 23) as f32, 14.0, if i == sel_idx { p.text } else { p.text_secondary }, 1.0);
                }
                if let Some(ref hk) = entry.hotkey && !hk.is_empty() {
                    let bw = (hk.len() as i32 * 7 + 16).max(46);
                    st.canvas.fill_squircle(w - PAD - 12 - bw, ry + 12, bw, 22, 6.0, card, Some((p.border, 1.0)));
                }
            }
        }

        let fy = h - FOOTER_H;
        st.canvas.fill_rect(PAD, fy, sw, 1, p.divider);

        if !st.dib.ensure(w, h) || st.dib.bits.is_null() {
            return;
        }
        st.dib.copy_from_slice(st.canvas.pixels());

        if st.query.is_empty() {
            draw_text(st.dib.hdc, st.fonts.body, "Search your apps & folders…", sx + 40, sy, sw - 56, sh, p.text_tertiary, Align::Left);
        } else {
            draw_text(st.dib.hdc, st.fonts.heading, &st.query, sx + 40, sy, sw - 56, sh, p.text, Align::Left);
        }

        if vis.is_empty() {
            let empty_msg = if st.entries.is_empty() {
                "No apps added yet. Click Manage to add one"
            } else {
                "No matches found"
            };
            draw_text(st.dib.hdc, st.fonts.body, empty_msg, PAD, list_y, sw, ROW_H, p.text_tertiary, Align::Center);
        } else {
            for (i, entry) in vis.iter().enumerate() {
                let ry = list_y + i as i32 * ROW_H;
                if fallback_icons.iter().any(|(idx, _, _)| *idx == i) {
                    let _ = st.icons.draw(st.dib.hdc, &entry.target, PAD + 14, ry + 13, 20);
                }
                let title_col = if i == st.selected { p.text } else { p.text_secondary };
                let right_pad = if entry.hotkey.as_deref().is_some_and(|s| !s.is_empty()) { 128 } else { 20 };
                draw_text(st.dib.hdc, st.fonts.body_med, &entry.title, PAD + 48, ry + 5, sw - 48 - right_pad, 20, title_col, Align::Left);
                draw_text(st.dib.hdc, st.fonts.small, &entry.target, PAD + 48, ry + 23, sw - 48 - right_pad, 16, p.text_tertiary, Align::Left);
                if let Some(ref hk) = entry.hotkey && !hk.is_empty() {
                    let bw = (hk.len() as i32 * 7 + 16).max(46);
                    draw_text(st.dib.hdc, st.fonts.small, hk, w - PAD - 12 - bw, ry + 12, bw, 22, p.text_secondary, Align::Center);
                }
            }
        }

        draw_text(st.dib.hdc, st.fonts.small, "Enter launch  ·  ↑↓ move  ·  Esc close", PAD + 6, fy + 1, sw - 120, FOOTER_H - 2, p.text_tertiary, Align::Left);
        draw_text(st.dib.hdc, st.fonts.small, "Manage ›", w - PAD - 90, fy + 1, 82, FOOTER_H - 2, p.text_secondary, Align::Right);

        fix_alpha_opaque(st.dib.bits, w, h);
    }

    unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        match msg {
            WM_SETCURSOR => {
                if let Ok(cur) = unsafe { LoadCursorW(None, IDC_ARROW) } {
                    unsafe { let _ = SetCursor(cur); }
                }
                LRESULT(1)
            }
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
                LSTATE.with(|s| {
                    if let Ok(mut g) = s.try_borrow_mut() && let Some(st) = g.as_mut() {
                        paint(hwnd, st);
                        if !hdc.0.is_null() && !st.dib.hdc.0.is_null() {
                            unsafe {
                                let _ = BitBlt(hdc, 0, 0, st.dib.width, st.dib.height, st.dib.hdc, 0, 0, SRCCOPY);
                            }
                        }
                    }
                });
                unsafe { let _ = EndPaint(hwnd, &ps); }
                LRESULT(0)
            }
            WM_TIMER => {
                let mut keep = false;
                LSTATE.with(|s| {
                    if let Ok(mut g) = s.try_borrow_mut() && let Some(st) = g.as_mut() {
                        let now = std::time::Instant::now();
                        let dt = (now - st.last_tick).as_secs_f32().min(0.05);
                        st.last_tick = now;
                        let a = st.sel_y.step(dt);
                        let b = st.beam.step(dt);
                        keep = a || b;
                        if !keep { ensure_timer(hwnd, st, false); }
                    }
                });
                if keep { unsafe { let _ = InvalidateRect(hwnd, None, false); } }
                LRESULT(0)
            }
            WM_CHAR => {
                if let Some(c) = char::from_u32(wparam.0 as u32) && !c.is_control() {
                    let resize = LSTATE.with(|s| {
                        if let Ok(mut g) = s.try_borrow_mut() && let Some(st) = g.as_mut() {
                            st.query.push(c);
                            st.selected = 0;
                            let nh = st.window_height();
                            ensure_timer(hwnd, st, true);
                            return Some(nh);
                        }
                        None
                    });
                    if let Some(nh) = resize {
                        unsafe {
                            let _ = SetWindowPos(hwnd, HWND::default(), 0, 0, W, nh, SWP_NOMOVE | SWP_NOZORDER);
                            let _ = InvalidateRect(hwnd, None, false);
                        }
                    }
                }
                LRESULT(0)
            }
            WM_KEYDOWN => {
                let vk = wparam.0 as u16;
                let mut close = false;
                let mut resize: Option<i32> = None;
                let mut redraw = false;
                LSTATE.with(|s| {
                    if let Ok(mut g) = s.try_borrow_mut() && let Some(st) = g.as_mut() {
                        match vk {
                            x if x == VK_ESCAPE.0 => { st.outcome = LauncherOutcome::Cancelled; close = true; }
                            x if x == VK_BACK.0 => {
                                st.query.pop();
                                st.selected = 0;
                                resize = Some(st.window_height());
                            }
                            x if x == VK_UP.0 => {
                                if st.selected > 0 {
                                    st.selected -= 1;
                                    ensure_timer(hwnd, st, true);
                                    redraw = true;
                                }
                            }
                            x if x == VK_DOWN.0 => {
                                let len = st.visible().len();
                                if len > 0 && st.selected + 1 < len {
                                    st.selected += 1;
                                    ensure_timer(hwnd, st, true);
                                    redraw = true;
                                }
                            }
                            x if x == VK_RETURN.0 => {
                                let picked = st.visible().get(st.selected).map(|(_, e, _)| (*e).clone());
                                if let Some(entry) = picked {
                                    st.pending_launch = Some(entry.clone());
                                    st.outcome = LauncherOutcome::Launched(entry);
                                }
                                close = true;
                            }
                            _ => {}
                        }
                    }
                });
                if let Some(nh) = resize {
                    unsafe {
                        let _ = SetWindowPos(hwnd, HWND::default(), 0, 0, W, nh, SWP_NOMOVE | SWP_NOZORDER);
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                } else if redraw {
                    unsafe { let _ = InvalidateRect(hwnd, None, false); }
                }
                if close { request_close(hwnd); }
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                let my = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                let list_y = SEARCH_H - 12 + PAD * 2;
                LSTATE.with(|s| {
                    if let Ok(mut g) = s.try_borrow_mut() && let Some(st) = g.as_mut() {
                        let len = st.visible().len();
                        let new_h = if my >= list_y && my < list_y + len as i32 * ROW_H {
                            Some(((my - list_y) / ROW_H) as usize)
                        } else {
                            None
                        };
                        if new_h != st.hover {
                            st.hover = new_h;
                            if let Some(i) = new_h {
                                st.selected = i;
                                ensure_timer(hwnd, st, true);
                            }
                            unsafe { let _ = InvalidateRect(hwnd, None, false); }
                        }
                    }
                });
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                let mx = (lparam.0 & 0xFFFF) as i16 as i32;
                let my = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                let list_y = SEARCH_H - 12 + PAD * 2;
                let mut close = false;
                LSTATE.with(|s| {
                    if let Ok(mut g) = s.try_borrow_mut() && let Some(st) = g.as_mut() {
                        let h = st.window_height();
                        if my >= h - FOOTER_H && mx >= W - PAD - 95 {
                            st.outcome = LauncherOutcome::OpenSettingsLauncher;
                            close = true;
                            return;
                        }
                        let len = st.visible().len();
                        if my >= list_y && my < list_y + len as i32 * ROW_H {
                            let idx = ((my - list_y) / ROW_H) as usize;
                            if let Some((_, e, _)) = st.visible().get(idx) {
                                let entry = (*e).clone();
                                st.pending_launch = Some(entry.clone());
                                st.outcome = LauncherOutcome::Launched(entry);
                                close = true;
                            }
                        }
                    }
                });
                if close { request_close(hwnd); }
                LRESULT(0)
            }
            WM_ACTIVATE => {
                let active = (wparam.0 & 0xFFFF) != 0;
                let close = LSTATE.with(|s| {
                    if let Ok(mut g) = s.try_borrow_mut() && let Some(st) = g.as_mut() {
                        if active {
                            st.activated = true;
                            return false;
                        }
                        return st.activated || st.opened_at.elapsed() > std::time::Duration::from_millis(250);
                    }
                    false
                });
                if close {
                    request_close(hwnd);
                }
                LRESULT(0)
            }
            WM_DESTROY => LRESULT(0),
            _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
        }
    }

    // Initialize STA COM for SHGetFileInfoW icon extraction (balanced on drop).
    let _com = ComGuard::enter();

    let Some(hinst) = (unsafe { GetModuleHandleW(PCWSTR::null()) }).ok() else {
        return LauncherOutcome::Cancelled;
    };
    let cls: Vec<u16> = POPUP_CLS.encode_utf16().chain(std::iter::once(0)).collect();
    let arrow = unsafe { LoadCursorW(None, IDC_ARROW).unwrap_or_default() };
    unsafe {
        let _ = RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: hinst.into(),
            lpszClassName: PCWSTR(cls.as_ptr()),
            hCursor: arrow,
            ..Default::default()
        });
    }

    let filtered: Vec<LaunchEntry> = entries.iter().filter(|e| e.kind != LaunchKind::Url).cloned().collect();
    let init_list_y = (SEARCH_H - 12 + PAD * 2) as f32;
    let st = State {
        entries: filtered,
        query: String::new(),
        selected: 0,
        hover: None,
        palette: palette.clone(),
        fonts: Fonts::new(&palette.font, palette.text_scale),
        icons: IconCache::new(),
        canvas: Canvas::new(W, 200, Rgb::BLACK),
        dib: CachedDib::default(),
        sel_y: Spring::new(init_list_y, SpringConfig::SNAPPY),
        beam: BorderBeam::new(0.28),
        timer_on: false,
        activated: false,
        done: false,
        opened_at: std::time::Instant::now(),
        pending_launch: None,
        outcome: LauncherOutcome::Cancelled,
        last_tick: std::time::Instant::now(),
    };
    let h = st.window_height();
    let sw = unsafe { GetSystemMetrics(SM_CXSCREEN) };
    let sh = unsafe { GetSystemMetrics(SM_CYSCREEN) };
    let x = ((sw - W) / 2).max(0);
    let y = ((sh - h) / 3).max(40);

    LSTATE.with(|s| {
        if let Ok(mut g) = s.try_borrow_mut() {
            *g = Some(st);
        }
    });
    let Ok(hwnd) = (unsafe {
        CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            PCWSTR(cls.as_ptr()),
            PCWSTR::null(),
            WS_POPUP,
            x, y, W, h,
            HWND::default(), None, hinst, None,
        )
    }) else {
        let _ = LSTATE.with(|s| s.try_borrow_mut().ok().and_then(|mut g| g.take()));
        return LauncherOutcome::Cancelled;
    };

    let round = DWMWCP_ROUND;
    let dark: i32 = if palette.is_dark { 1 } else { 0 };
    let backdrop: i32 = match palette.material.trim().to_ascii_lowercase().as_str() {
        "mica" => 2,
        "acrylic" | "glass" => 3,
        "mica_alt" | "tabbed" => 4,
        _ => 1,
    };
    unsafe {
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const _ as *const _, std::mem::size_of_val(&dark) as u32);
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &round as *const _ as *const _, std::mem::size_of_val(&round) as u32);
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_SYSTEMBACKDROP_TYPE, &backdrop as *const _ as *const _, std::mem::size_of_val(&backdrop) as u32);
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
        let _ = SetTimer(hwnd, TIMER_ID, 16, None);
    }
    LSTATE.with(|s| {
        if let Ok(mut g) = s.try_borrow_mut() && let Some(st) = g.as_mut() {
            st.timer_on = true;
        }
    });

    let mut msg = MSG::default();
    unsafe {
        loop {
            let is_done = LSTATE.with(|s| s.try_borrow().ok().and_then(|g| g.as_ref().map(|st| st.done)).unwrap_or(true));
            if is_done {
                break;
            }
            let r = GetMessageW(&mut msg, HWND::default(), 0, 0).0;
            if r <= 0 {
                break;
            }
            if msg.message == WM_HOTKEY && msg.wParam.0 as i32 == HOTKEY_ID_LAUNCH {
                break;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let _ = KillTimer(hwnd, TIMER_ID);
        let _ = DestroyWindow(hwnd);
    }
    let _ = COLORREF(0);
    let (outcome, pending_launch) = LSTATE.with(|s| {
        s.try_borrow_mut()
            .ok()
            .and_then(|mut g| g.take())
            .map(|st| (st.outcome, st.pending_launch))
            .unwrap_or((LauncherOutcome::Cancelled, None))
    });
    if let Some(entry) = pending_launch {
        let _ = execute_entry(&entry);
    }
    outcome
}

#[cfg(not(windows))]
pub fn run_launcher_popup(_entries: &[LaunchEntry], _palette: &Palette) -> LauncherOutcome {
    LauncherOutcome::Cancelled
}
