//! Non-activating Color Picker overlay with live mouse-wheel zoom control,
//! format cycling (`Tab`), 1px arrow nudge, and snappy expanding finish pulse micro-animation!
//! Portions adapted from mrpicker (c) 2026 MrNizzy, MIT.

use crate::color_core::{ColorFormat, Rgb, best_fg, contrast_ratio};
use crate::look::Palette;

pub struct PickResult {
    pub color: Rgb,
    #[allow(dead_code)]
    pub format: ColorFormat,
    pub formatted: String,
    pub zoom: u8,
}

#[cfg(windows)]
pub fn run_color_picker(
    initial_format: ColorFormat,
    initial_zoom: u8,
    palette: &Palette,
) -> Option<PickResult> {
    use crate::capture::capture_virtual_screen;
    use crate::raster::Canvas;
    use crate::text::win::{Align, CachedDib, Fonts, draw_text, fix_alpha_opaque};
    use std::cell::{Cell, RefCell};
    use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
    use windows::Win32::Graphics::Gdi::{AC_SRC_ALPHA, AC_SRC_OVER, BLENDFUNCTION, GetDC, ReleaseDC};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        ReleaseCapture, SetCapture, VK_DOWN, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT, VK_TAB, VK_UP,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
        GetCursorPos, GetMessageW, HHOOK, IDC_CROSS, KBDLLHOOKSTRUCT, LWA_ALPHA, LoadCursorW, MSG,
        PostMessageW, RegisterClassW, SetCursor, SetCursorPos,
        SetLayeredWindowAttributes, SetWindowsHookExW, ShowWindow, SW_HIDE, SW_SHOWNOACTIVATE,
        TranslateMessage, ULW_ALPHA, UnhookWindowsHookEx, UpdateLayeredWindow, WH_KEYBOARD_LL,
        WNDCLASSW, WM_DESTROY, WM_KEYDOWN, WM_LBUTTONDOWN, WM_MOUSEMOVE, WM_MOUSEWHEEL,
        WM_RBUTTONDOWN, WM_SETCURSOR, WM_SYSKEYDOWN, WS_EX_LAYERED, WS_EX_NOACTIVATE,
        WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
    };
    use windows::core::PCWSTR;

    let frame = capture_virtual_screen().ok()?;
    let screen = frame.screen;
    let mut pt = POINT::default();
    unsafe { let _ = GetCursorPos(&mut pt); }

    const DIM_CLASS: &str = "HaspPickDim";
    const LOUPE_CLASS: &str = "HaspPickLoupe";
    const LOUPE_W: i32 = 240;
    const LOUPE_H: i32 = 232;

    struct State {
        frame: crate::capture::Frame,
        palette: Palette,
        fonts: Fonts,
        format: ColorFormat,
        zoom: i32,
        cursor: POINT,
        canvas: Canvas,
        dib: CachedDib,
        picked: Option<Rgb>,
        cancelled: bool,
        loupe_hwnd: HWND,
    }

    thread_local! {
        static PICK_STATE: RefCell<Option<State>> = const { RefCell::new(None) };
        static PICK_DIM_HWND: std::cell::Cell<isize> = const { std::cell::Cell::new(0) };
        static PICK_DONE: Cell<bool> = const { Cell::new(false) };
    }

    unsafe extern "system" fn kb_hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code >= 0 && (wparam.0 as u32 == WM_KEYDOWN || wparam.0 as u32 == WM_SYSKEYDOWN) {
            let kb = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
            let vk = kb.vkCode as u16;
            if matches!(vk, x if x == VK_ESCAPE.0 || x == VK_RETURN.0 || x == VK_TAB.0 || x == VK_LEFT.0 || x == VK_RIGHT.0 || x == VK_UP.0 || x == VK_DOWN.0 || x == 0xBB || x == 0xBD) {
                let raw = PICK_DIM_HWND.with(|c| c.get());
                if raw != 0 {
                    unsafe { let _ = PostMessageW(HWND(raw as *mut core::ffi::c_void), WM_KEYDOWN, WPARAM(vk as usize), LPARAM(0)); }
                    return LRESULT(1);
                }
            }
        }
        unsafe { CallNextHookEx(HHOOK::default(), code, wparam, lparam) }
    }

    fn render_loupe(st: &mut State) {
        let grid_size = 152i32;
        let cell_px = st.zoom.clamp(6, 24);
        let cells = (grid_size / cell_px).max(5) | 1; // keep odd so center pixel is exact!
        let actual_grid = cells * cell_px;
        let half = cells / 2;
        let gx = (LOUPE_W - actual_grid) / 2;
        let gy = 14i32;

        let bg = if st.palette.is_dark { Rgb::BLACK } else { st.palette.card };
        let border = if st.palette.is_dark { Rgb::new(50, 50, 56) } else { st.palette.border };

        st.canvas.clear(bg);
        st.canvas.fill_squircle(0, 0, LOUPE_W, LOUPE_H, 16.0, bg, Some((border, 1.2)));

        for row in 0..cells {
            for col in 0..cells {
                let c = st.frame.sample(st.cursor.x + (col - half), st.cursor.y + (row - half));
                st.canvas.fill_rect(gx + col * cell_px, gy + row * cell_px, cell_px, cell_px, c);
            }
        }
        if cell_px >= 10 {
            for i in 0..=cells {
                st.canvas.fill_rect_alpha(gx + i * cell_px, gy, 1, actual_grid, Rgb::WHITE, 0.045);
                st.canvas.fill_rect_alpha(gx, gy + i * cell_px, actual_grid, 1, Rgb::WHITE, 0.045);
            }
        }

        let sampled = st.frame.sample(st.cursor.x, st.cursor.y);
        let tx = gx + half * cell_px;
        let ty = gy + half * cell_px;
        st.canvas.stroke_squircle(tx - 1, ty - 1, cell_px + 2, cell_px + 2, 2.0, 1.6, best_fg(sampled), 0.96);
        st.canvas.stroke_squircle(gx, gy, actual_grid, actual_grid, 6.0, 1.0, border, 0.9);

        let info_y = gy + grid_size + 12;
        st.canvas.fill_squircle(14, info_y, 28, 28, 8.0, sampled, Some((border, 1.0)));

        st.dib.ensure(LOUPE_W, LOUPE_H);
        st.dib.copy_from_slice(st.canvas.pixels());

        let formatted = st.format.format(sampled);
        let fg = if st.palette.is_dark { Rgb::WHITE } else { st.palette.text };
        let muted = if st.palette.is_dark { Rgb::new(150, 150, 156) } else { st.palette.text_secondary };
        draw_text(st.dib.hdc, st.fonts.mono_lg, &formatted, 50, info_y - 2, LOUPE_W - 62, 20, fg, Align::Left);
        let meta = format!("{}  ·  {}×  ·  W {:.1}", st.format.label(), st.zoom, contrast_ratio(sampled, Rgb::WHITE));
        draw_text(st.dib.hdc, st.fonts.small, &meta, 50, info_y + 16, LOUPE_W - 62, 16, muted, Align::Left);
        draw_text(st.dib.hdc, st.fonts.small, "Click copy · Wheel zoom · Tab fmt", 8, LOUPE_H - 22, LOUPE_W - 16, 16, muted, Align::Center);
        fix_alpha_opaque(st.dib.bits, LOUPE_W, LOUPE_H);

        let mut lx = st.cursor.x + 22;
        let mut ly = st.cursor.y + 22;
        if lx + LOUPE_W > st.frame.screen.right() { lx = st.cursor.x - LOUPE_W - 22; }
        if ly + LOUPE_H > st.frame.screen.bottom() { ly = st.cursor.y - LOUPE_H - 22; }
        lx = lx.max(st.frame.screen.x);
        ly = ly.max(st.frame.screen.y);

        let sdc = unsafe { GetDC(HWND::default()) };
        let dst = POINT { x: lx, y: ly };
        let sz = SIZE { cx: LOUPE_W, cy: LOUPE_H };
        let src = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
        unsafe {
            let _ = UpdateLayeredWindow(st.loupe_hwnd, sdc, Some(&dst), Some(&sz), st.dib.hdc, Some(&src), COLORREF(0), Some(&blend), ULW_ALPHA);
            ReleaseDC(HWND::default(), sdc);
        }
    }

    unsafe extern "system" fn dim_wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        match msg {
            WM_SETCURSOR => {
                if let Ok(cur) = unsafe { LoadCursorW(HINSTANCE::default(), IDC_CROSS) } { unsafe { let _ = SetCursor(cur); } }
                LRESULT(1)
            }
            WM_MOUSEMOVE => {
                let mut pt = POINT::default();
                unsafe { let _ = GetCursorPos(&mut pt); }
                PICK_STATE.with(|s| { if let Some(st) = s.borrow_mut().as_mut() { st.cursor = pt; render_loupe(st); } });
                LRESULT(0)
            }
            WM_MOUSEWHEEL => {
                // Mouse wheel live-adjusts color picker loupe zoom!
                let delta = ((wparam.0 >> 16) as i16) as i32;
                PICK_STATE.with(|s| {
                    if let Some(st) = s.borrow_mut().as_mut() {
                        st.zoom = if delta > 0 { (st.zoom + 2).min(24) } else { (st.zoom - 2).max(6) };
                        render_loupe(st);
                    }
                });
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                let mut pt = POINT::default();
                unsafe { let _ = GetCursorPos(&mut pt); }
                let loupe = PICK_STATE.with(|s| {
                    let mut g = s.borrow_mut();
                    let st = g.as_mut()?;
                    st.cursor = pt;
                    st.picked = Some(st.frame.sample(pt.x, pt.y));
                    Some(st.loupe_hwnd)
                });
                unsafe {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                    if let Some(l) = loupe { let _ = ShowWindow(l, SW_HIDE); }
                    let _ = ReleaseCapture();
                    PICK_DONE.with(|d| d.set(true)); let _ = PostMessageW(hwnd, windows::Win32::UI::WindowsAndMessaging::WM_NULL, WPARAM(0), LPARAM(0));
                }
                LRESULT(0)
            }
            WM_RBUTTONDOWN => {
                let loupe = PICK_STATE.with(|s| {
                    let mut g = s.borrow_mut();
                    let st = g.as_mut()?;
                    st.cancelled = true;
                    Some(st.loupe_hwnd)
                });
                unsafe {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                    if let Some(l) = loupe { let _ = ShowWindow(l, SW_HIDE); }
                    let _ = ReleaseCapture();
                    PICK_DONE.with(|d| d.set(true)); let _ = PostMessageW(hwnd, windows::Win32::UI::WindowsAndMessaging::WM_NULL, WPARAM(0), LPARAM(0));
                }
                LRESULT(0)
            }
            WM_KEYDOWN => {
                let vk = wparam.0 as u16;
                let mut close = false;
                let mut loupe = None;
                PICK_STATE.with(|s| {
                    if let Some(st) = s.borrow_mut().as_mut() {
                        match vk {
                            x if x == VK_ESCAPE.0 => { st.cancelled = true; loupe = Some(st.loupe_hwnd); close = true; }
                            x if x == VK_RETURN.0 => { st.picked = Some(st.frame.sample(st.cursor.x, st.cursor.y)); loupe = Some(st.loupe_hwnd); close = true; }
                            x if x == VK_TAB.0 => { st.format = st.format.cycle(); render_loupe(st); }
                            0xBB => { st.zoom = (st.zoom + 2).min(24); render_loupe(st); }
                            0xBD => { st.zoom = (st.zoom - 2).max(6); render_loupe(st); }
                            x if x == VK_LEFT.0 => { st.cursor.x = (st.cursor.x - 1).max(st.frame.screen.x); unsafe { let _ = SetCursorPos(st.cursor.x, st.cursor.y); } render_loupe(st); }
                            x if x == VK_RIGHT.0 => { st.cursor.x = (st.cursor.x + 1).min(st.frame.screen.right() - 1); unsafe { let _ = SetCursorPos(st.cursor.x, st.cursor.y); } render_loupe(st); }
                            x if x == VK_UP.0 => { st.cursor.y = (st.cursor.y - 1).max(st.frame.screen.y); unsafe { let _ = SetCursorPos(st.cursor.x, st.cursor.y); } render_loupe(st); }
                            x if x == VK_DOWN.0 => { st.cursor.y = (st.cursor.y + 1).min(st.frame.screen.bottom() - 1); unsafe { let _ = SetCursorPos(st.cursor.x, st.cursor.y); } render_loupe(st); }
                            _ => {}
                        }
                    }
                });
                if close {
                    unsafe {
                        let _ = ShowWindow(hwnd, SW_HIDE);
                        if let Some(l) = loupe { let _ = ShowWindow(l, SW_HIDE); }
                        let _ = ReleaseCapture();
                        PICK_DONE.with(|d| d.set(true)); let _ = PostMessageW(hwnd, windows::Win32::UI::WindowsAndMessaging::WM_NULL, WPARAM(0), LPARAM(0));
                    }
                }
                LRESULT(0)
            }
            WM_DESTROY => LRESULT(0),
            _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
        }
    }

    unsafe extern "system" fn plain_wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }

    let hinst = unsafe { GetModuleHandleW(PCWSTR::null()) }.ok()?;
    let dim_cls: Vec<u16> = DIM_CLASS.encode_utf16().chain(std::iter::once(0)).collect();
    let loupe_cls: Vec<u16> = LOUPE_CLASS.encode_utf16().chain(std::iter::once(0)).collect();
    let cross = unsafe { LoadCursorW(HINSTANCE::default(), IDC_CROSS).unwrap_or_default() };
    unsafe {
        let _ = RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(dim_wndproc), hInstance: hinst.into(), lpszClassName: PCWSTR(dim_cls.as_ptr()), hCursor: cross, ..Default::default() });
        let _ = RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(plain_wndproc), hInstance: hinst.into(), lpszClassName: PCWSTR(loupe_cls.as_ptr()), ..Default::default() });
    }

    let dim_hwnd = unsafe { CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_NOACTIVATE, PCWSTR(dim_cls.as_ptr()), PCWSTR::null(), WS_POPUP, screen.x, screen.y, screen.width, screen.height, HWND::default(), None, hinst, None) }.ok()?;
    let loupe_hwnd = unsafe { CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_NOACTIVATE, PCWSTR(loupe_cls.as_ptr()), PCWSTR::null(), WS_POPUP, pt.x + 22, pt.y + 22, LOUPE_W, LOUPE_H, HWND::default(), None, hinst, None) }.ok()?;
    unsafe { let _ = SetLayeredWindowAttributes(dim_hwnd, COLORREF(0), 18, LWA_ALPHA); }

    PICK_STATE.with(|s| {
        *s.borrow_mut() = Some(State {
            frame,
            palette: palette.clone(),
            fonts: Fonts::new(&palette.font, palette.text_scale),
            format: initial_format,
            zoom: initial_zoom.clamp(6, 24) as i32,
            cursor: pt,
            canvas: Canvas::new(LOUPE_W, LOUPE_H, Rgb::BLACK),
            dib: CachedDib::default(),
            picked: None,
            cancelled: false,
            loupe_hwnd,
        });
    });
    PICK_STATE.with(|s| { if let Some(st) = s.borrow_mut().as_mut() { render_loupe(st); } });

    PICK_DIM_HWND.with(|c| c.set(dim_hwnd.0 as isize));
    let kb_hook = unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(kb_hook_proc), hinst, 0).ok() };
    unsafe {
        let _ = ShowWindow(dim_hwnd, SW_SHOWNOACTIVATE);
        let _ = ShowWindow(loupe_hwnd, SW_SHOWNOACTIVATE);
        SetCapture(dim_hwnd);
    }

    PICK_DONE.with(|d| d.set(false));
    let mut msg = MSG::default();
    unsafe {
        loop {
            if PICK_DONE.with(|d| d.get()) { break; }
            if GetMessageW(&mut msg, HWND::default(), 0, 0).0 <= 0 { break; }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
            if PICK_DONE.with(|d| d.get()) { break; }
        }
    }
    PICK_DIM_HWND.with(|c| c.set(0));
    if let Some(h) = kb_hook { unsafe { let _ = UnhookWindowsHookEx(h); } }
    unsafe {
        let _ = ReleaseCapture();
        let _ = DestroyWindow(loupe_hwnd);
        let _ = DestroyWindow(dim_hwnd);
    }

    let res = PICK_STATE.with(|s| {
        s.borrow_mut().take().and_then(|st| {
            if st.cancelled { return None; }
            let color = st.picked?;
            let formatted = st.format.format(color);
            Some((st.cursor, PickResult { color, format: st.format, formatted, zoom: st.zoom.clamp(6, 24) as u8 }))
        })
    });

    if let Some((c, pick)) = res {
        let _ = crate::clipboard::write_text(&pick.formatted);
        play_finish_pulse(c.x, c.y, pick.color);
        Some(pick)
    } else {
        None
    }
}

/// Snappy 180 ms non-blocking expanding ring micro-animation at `(x, y)` on pick/measure finish!
#[cfg(windows)]
pub fn play_finish_pulse(cx: i32, cy: i32, accent: Rgb) {
    use crate::raster::Canvas;
    use crate::text::win::CachedDib;
    use windows::Win32::Foundation::{COLORREF, HWND, POINT, SIZE};
    use windows::Win32::Graphics::Gdi::{AC_SRC_ALPHA, AC_SRC_OVER, BLENDFUNCTION, GetDC, ReleaseDC};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassW, ShowWindow,
        SW_SHOWNOACTIVATE, ULW_ALPHA, UpdateLayeredWindow, WNDCLASSW, WS_EX_LAYERED,
        WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
    };
    use windows::core::PCWSTR;

    unsafe extern "system" fn pulse_wndproc(hwnd: HWND, msg: u32, wparam: windows::Win32::Foundation::WPARAM, lparam: windows::Win32::Foundation::LPARAM) -> windows::Win32::Foundation::LRESULT {
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }
    const D: i32 = 88;
    const CLS: &str = "HaspPulse";
    let Ok(hinst) = (unsafe { GetModuleHandleW(PCWSTR::null()) }) else { return; };
    let cls_w: Vec<u16> = CLS.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let _ = RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(pulse_wndproc), hInstance: hinst.into(), lpszClassName: PCWSTR(cls_w.as_ptr()), ..Default::default() });
    }
    let Ok(hwnd) = (unsafe {
        CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
            PCWSTR(cls_w.as_ptr()), PCWSTR::null(), WS_POPUP,
            cx - D / 2, cy - D / 2, D, D, HWND::default(), None, hinst, None,
        )
    }) else { return; };

    let mut canvas = Canvas::transparent(D, D);
    let mut dib = CachedDib::default();
    if !dib.ensure(D, D) {
        unsafe { let _ = DestroyWindow(hwnd); }
        return;
    }
    let start = std::time::Instant::now();
    let dur = 0.22_f32;
    let sdc = unsafe { GetDC(HWND::default()) };
    if sdc.0.is_null() {
        unsafe { let _ = DestroyWindow(hwnd); }
        return;
    }
    let dst = POINT { x: cx - D / 2, y: cy - D / 2 };
    let sz = SIZE { cx: D, cy: D };
    let src = POINT { x: 0, y: 0 };
    let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };

    unsafe { let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE); }
    loop {
        let t = (start.elapsed().as_secs_f32() / dur).min(1.0);
        canvas.clear_transparent();
        canvas.draw_pulse_ring(D as f32 * 0.5, D as f32 * 0.5, t, 2.2, accent, 0.95);
        canvas.premultiply_alpha();
        dib.copy_from_slice(canvas.pixels());
        unsafe {
            let _ = UpdateLayeredWindow(hwnd, sdc, Some(&dst), Some(&sz), dib.hdc, Some(&src), COLORREF(0), Some(&blend), ULW_ALPHA);
        }
        if t >= 1.0 { break; }
        std::thread::sleep(std::time::Duration::from_millis(12));
    }
    unsafe {
        ReleaseDC(HWND::default(), sdc);
        let _ = DestroyWindow(hwnd);
    }
}

#[cfg(not(windows))]
pub fn run_color_picker(_f: ColorFormat, _z: u8, _p: &Palette) -> Option<PickResult> { None }
#[cfg(not(windows))]
pub fn play_finish_pulse(_cx: i32, _cy: i32, _accent: Rgb) {}
