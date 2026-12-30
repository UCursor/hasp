//! Zero-wiggle, high-clarity Whole-Screen Smooth Zoom (v0.5.0):
//! - Captures one clean desktop snapshot before showing (zero recursive flicker!)
//! - Fixed-point bilinear interpolation in Rust (zero GDI HALFTONE phase shift,
//!   zero red/blue ClearType striping, zero tearing!)
//! - Snap-to-target deadzone kills micro-wiggle when eased in!
//! - Press `G` at >= 5x to toggle crisp nearest-neighbor `Pixels` mode
//! - Scroll wheel / `+` `-` / `↑` `↓` zooms live; smooth zoom-out on close.

use crate::hotkey::{HOTKEY_ID_ZOOM, Hotkey};
use crate::look::Palette;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZoomTrigger {
    Preview,
    Hold(Hotkey),
    Toggle(Hotkey),
}

#[cfg(windows)]
pub fn run_fullscreen_zoom(
    trigger: ZoomTrigger,
    initial_scale: u8,
    show_grid_init: bool,
    palette: &Palette,
) -> u8 {
    use crate::capture::capture_virtual_screen;
    use crate::raster::Canvas;
    use crate::text::win::{Align, CachedDib, Fonts, draw_text_glass};
    use std::cell::{Cell, RefCell};
    use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
    use windows::Win32::Graphics::Gdi::{
        AC_SRC_ALPHA, AC_SRC_OVER, BLENDFUNCTION, BitBlt, GetDC, ReleaseDC, SRCCOPY,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, SetFocus, VK_DOWN, VK_ESCAPE, VK_UP,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos,
        IDC_ARROW, KillTimer, LoadCursorW, MSG, PeekMessageW, PM_REMOVE,
        RegisterClassW, SetCursor, SetForegroundWindow, SetTimer, ShowWindow, SW_SHOW,
        SW_SHOWNOACTIVATE, TranslateMessage, ULW_ALPHA, UpdateLayeredWindow, WNDCLASSW,
        WM_HOTKEY, WM_LBUTTONDOWN, WM_MOUSEWHEEL, WM_QUIT, WM_RBUTTONDOWN, WM_SETCURSOR,
        WM_TIMER, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
    };
    use windows::core::PCWSTR;

    let Ok(frame) = capture_virtual_screen() else { return initial_scale; };
    let screen = frame.screen;
    let mut init_pt = POINT::default();
    unsafe { let _ = GetCursorPos(&mut init_pt); }

    /// Fast zero-bounds-check packed-RB/G fixed-point bilinear resample (~6-8x faster even at opt-level="z").
    #[allow(clippy::too_many_arguments)]
    fn resample_viewport(
        src: &[u8],
        sw: i32,
        sh: i32,
        dst: &mut [u8],
        src_x: f32,
        src_y: f32,
        src_w: f32,
        src_h: f32,
        nearest: bool,
    ) {
        if sw <= 0 || sh <= 0 {
            return;
        }
        let uw = sw as usize;
        let uh = sh as usize;
        let need = uw.saturating_mul(uh).saturating_mul(4);
        if src.len() < need || dst.len() < need {
            return;
        }
        let max_sx = (uw - 1) as i64;
        let max_sy = (uh - 1) as i64;
        let max_x_fp = max_sx << 8;
        let max_y_fp = max_sy << 8;
        let step_x = ((src_w / uw as f32) * 256.0) as i64;
        let step_y = ((src_h / uh as f32) * 256.0) as i64;
        let start_x = ((src_x * 256.0) as i64).clamp(0, max_x_fp);
        let start_y = ((src_y * 256.0) as i64).clamp(0, max_y_fp);

        // Treat BGRA buffers as packed u32 pixels (bounds verified above).
        let src_u32 = src.as_ptr() as *const u32;
        let dst_u32 = dst.as_mut_ptr() as *mut u32;

        if nearest {
            let mut fy = start_y + 128;
            for dy in 0..uh {
                let sy = (fy >> 8).clamp(0, max_sy) as usize;
                let srow = unsafe { src_u32.add(sy * uw) };
                let drow = unsafe { dst_u32.add(dy * uw) };
                let mut fx = start_x + 128;
                for dx in 0..uw {
                    let sx = (fx >> 8).clamp(0, max_sx) as usize;
                    unsafe {
                        *drow.add(dx) = *srow.add(sx) | 0xFF00_0000;
                    }
                    fx += step_x;
                }
                fy += step_y;
            }
            return;
        }

        // Packed-channel bilinear: blends B+R together and G separately in half the ops, zero bounds checks.
        let mut fy = start_y;
        for dy in 0..uh {
            let fy_c = fy.clamp(0, max_y_fp);
            let y0 = (fy_c >> 8) as usize;
            let y1 = (y0 + 1).min(uh - 1);
            let wy = (fy_c & 255) as u32;
            let iwy = 256 - wy;
            let r0 = unsafe { src_u32.add(y0 * uw) };
            let r1 = unsafe { src_u32.add(y1 * uw) };
            let drow = unsafe { dst_u32.add(dy * uw) };
            let mut fx = start_x;
            for dx in 0..uw {
                let fx_c = fx.clamp(0, max_x_fp);
                let x0 = (fx_c >> 8) as usize;
                let x1 = (x0 + 1).min(uw - 1);
                let wx = (fx_c & 255) as u32;
                let iwx = 256 - wx;

                unsafe {
                    let c00 = *r0.add(x0);
                    let c10 = *r0.add(x1);
                    let c01 = *r1.add(x0);
                    let c11 = *r1.add(x1);

                    // Horizontal blend (0..=256) in packed RB and G
                    let top_rb = ((c00 & 0x00FF_00FF) * iwx + (c10 & 0x00FF_00FF) * wx) >> 8;
                    let top_g = (((c00 >> 8) & 0xFF) * iwx + ((c10 >> 8) & 0xFF) * wx) >> 8;
                    let bot_rb = ((c01 & 0x00FF_00FF) * iwx + (c11 & 0x00FF_00FF) * wx) >> 8;
                    let bot_g = (((c01 >> 8) & 0xFF) * iwx + ((c11 >> 8) & 0xFF) * wx) >> 8;

                    // Vertical blend (0..=256)
                    let rb = (((top_rb & 0x00FF_00FF) * iwy + (bot_rb & 0x00FF_00FF) * wy) >> 8) & 0x00FF_00FF;
                    let g = ((top_g * iwy + bot_g * wy) >> 8) & 0xFF;

                    *drow.add(dx) = 0xFF00_0000 | rb | (g << 8);
                }
                fx += step_x;
            }
            fy += step_y;
        }
    }

    const CLS: &str = "HaspFullZoom";
    const HUD_CLS: &str = "HaspFullZoomHud";
    const TIMER_ID: usize = 79;
    const HUD_W: i32 = 304;
    const HUD_H: i32 = 34;

    struct State {
        hwnd: HWND,
        hud_hwnd: HWND,
        src_bytes: Vec<u8>,
        screen: crate::capture::VirtualScreen,
        view_dib: CachedDib,
        cur_scale: f32,
        target_scale: f32,
        saved_scale: u8,
        fx: f32,
        fy: f32,
        last_drawn_s: f32,
        last_drawn_fx: f32,
        last_drawn_fy: f32,
        last_drawn_nearest: bool,
        last_hud_tenths: i32,
        last_hud_nearest: bool,
        show_grid: bool,
        hold_vk: Option<u32>,
        toggle_hk: Option<Hotkey>,
        toggle_label: Option<String>,
        toggle_armed: bool,
        prev_toggle_down: bool,
        opened_at: std::time::Instant,
        grace_frames: u8,
        closing: bool,
        prev_plus: bool,
        prev_minus: bool,
        prev_g: bool,
        last_tick: std::time::Instant,
        fonts: Fonts,
        hud_canvas: Canvas,
        hud_dib: CachedDib,
        hud_mask: CachedDib,
        palette: Palette,
    }

    thread_local! {
        static FZ: RefCell<Option<State>> = const { RefCell::new(None) };
        static FZ_DONE: Cell<bool> = const { Cell::new(false) };
    }

    fn key_down(vk: u32) -> bool {
        unsafe { (GetAsyncKeyState(vk as i32) as u16 & 0x8000) != 0 }
    }

    fn combo_down(hk: Hotkey) -> bool {
        use crate::hotkey::{MOD_ALT, MOD_CONTROL, MOD_SHIFT, MOD_WIN};
        if !key_down(hk.vk) {
            return false;
        }
        let need_ctrl = hk.modifiers & MOD_CONTROL != 0;
        let need_alt = hk.modifiers & MOD_ALT != 0;
        let need_shift = hk.modifiers & MOD_SHIFT != 0;
        let need_win = hk.modifiers & MOD_WIN != 0;
        let has_ctrl = key_down(0x11) || key_down(0xA2) || key_down(0xA3);
        let has_alt = key_down(0x12) || key_down(0xA4) || key_down(0xA5);
        let has_shift = key_down(0x10) || key_down(0xA0) || key_down(0xA1);
        let has_win = key_down(0x5B) || key_down(0x5C);
        (!need_ctrl || has_ctrl)
            && (!need_alt || has_alt)
            && (!need_shift || has_shift)
            && (!need_win || has_win)
    }

    fn render_frame(st: &mut State) {
        let now = std::time::Instant::now();
        let dt = (now - st.last_tick).as_secs_f32().clamp(0.001, 0.05);
        st.last_tick = now;

        if !st.closing {
            if key_down(VK_ESCAPE.0 as u32) {
                st.closing = true;
                st.target_scale = 1.0;
            }
            if let Some(vk) = st.hold_vk {
                if st.grace_frames > 0 {
                    st.grace_frames -= 1;
                } else if !key_down(vk) {
                    st.closing = true;
                    st.target_scale = 1.0;
                }
            }
            if let Some(hk) = st.toggle_hk {
                let down = combo_down(hk);
                if !st.toggle_armed {
                    if !down {
                        st.toggle_armed = true;
                    }
                } else if down && !st.prev_toggle_down && st.opened_at.elapsed() > std::time::Duration::from_millis(80) {
                    st.closing = true;
                    st.target_scale = 1.0;
                }
                st.prev_toggle_down = down;
            }
            let plus = key_down(0xBB) || key_down(0x6B) || key_down(VK_UP.0 as u32);
            if plus && !st.prev_plus {
                st.target_scale = (st.target_scale + 1.0).min(12.0);
                st.saved_scale = st.target_scale.round().clamp(2.0, 12.0) as u8;
            }
            st.prev_plus = plus;
            let minus = key_down(0xBD) || key_down(0x6D) || key_down(VK_DOWN.0 as u32);
            if minus && !st.prev_minus {
                st.target_scale = (st.target_scale - 1.0).max(1.25);
                st.saved_scale = st.target_scale.round().clamp(2.0, 12.0) as u8;
            }
            st.prev_minus = minus;
            let g = key_down(b'G' as u32);
            if g && !st.prev_g { st.show_grid = !st.show_grid; }
            st.prev_g = g;
        }

        // Smooth ease with hard deadzone snap so resting zoom NEVER wiggles!
        let k_scale = 1.0 - (-dt / if st.closing { 0.042 } else { 0.052 }).exp();
        if (st.target_scale - st.cur_scale).abs() < 0.005 {
            st.cur_scale = st.target_scale;
        } else {
            st.cur_scale += (st.target_scale - st.cur_scale) * k_scale;
        }

        let mut pt = POINT::default();
        unsafe { let _ = GetCursorPos(&mut pt); }
        let tx = (pt.x - st.screen.x).clamp(0, st.screen.width) as f32;
        let ty = (pt.y - st.screen.y).clamp(0, st.screen.height) as f32;
        let k_pan = 1.0 - (-dt / 0.032).exp();
        if (tx - st.fx).abs() < 0.45 && (ty - st.fy).abs() < 0.45 {
            st.fx = tx;
            st.fy = ty;
        } else {
            st.fx += (tx - st.fx) * k_pan;
            st.fy += (ty - st.fy) * k_pan;
        }

        let s = st.cur_scale.max(1.0);
        let nearest = st.show_grid && s >= 5.0;

        // Skip needless resampling when completely settled!
        let dirty = (s - st.last_drawn_s).abs() > 0.0005
            || (st.fx - st.last_drawn_fx).abs() > 0.25
            || (st.fy - st.last_drawn_fy).abs() > 0.25
            || nearest != st.last_drawn_nearest;

        if dirty {
            st.last_drawn_s = s;
            st.last_drawn_fx = st.fx;
            st.last_drawn_fy = st.fy;
            st.last_drawn_nearest = nearest;

            let sw = st.screen.width;
            let sh = st.screen.height;
            let src_w = (sw as f32 / s).max(16.0);
            let src_h = (sh as f32 / s).max(16.0);
            let nx = (st.fx / sw.max(1) as f32).clamp(0.0, 1.0);
            let ny = (st.fy / sh.max(1) as f32).clamp(0.0, 1.0);
            let src_x = (st.fx - src_w * nx).clamp(0.0, (sw as f32 - src_w).max(0.0));
            let src_y = (st.fy - src_h * ny).clamp(0.0, (sh as f32 - src_h).max(0.0));

            if st.view_dib.ensure(sw, sh) && !st.view_dib.bits.is_null() {
                let len = (sw as usize).saturating_mul(sh as usize).saturating_mul(4);
                if st.src_bytes.len() >= len {
                    let dst = unsafe { std::slice::from_raw_parts_mut(st.view_dib.bits, len) };
                    resample_viewport(&st.src_bytes[..len], sw, sh, dst, src_x, src_y, src_w, src_h, nearest);
                    unsafe {
                        let hdc = GetDC(st.hwnd);
                        if !hdc.0.is_null() {
                            let _ = BitBlt(hdc, 0, 0, sw, sh, st.view_dib.hdc, 0, 0, SRCCOPY);
                            ReleaseDC(st.hwnd, hdc);
                        }
                    }
                }
            }

            // Only redraw floating HUD pill when scale (0.1x) or mode actually changes.
            let hud_tenths = (s * 10.0).round() as i32;
            if hud_tenths != st.last_hud_tenths || nearest != st.last_hud_nearest {
                st.last_hud_tenths = hud_tenths;
                st.last_hud_nearest = nearest;
                st.hud_canvas.clear_transparent();
                st.hud_canvas.fill_squircle_alpha(0, 0, HUD_W, HUD_H, 17.0, st.palette.card, 0.94, Some((st.palette.border, 1.0)));
                if st.hud_dib.ensure(HUD_W, HUD_H) && !st.hud_dib.bits.is_null() {
                    st.hud_dib.copy_from_slice(st.hud_canvas.pixels());
                    let mode_lbl = if nearest { "Pixels" } else { "Smooth" };
                    let txt = if let Some(ref hk) = st.toggle_label {
                        format!("{s:.1}×  ·  {mode_lbl}  ·  {hk} or Esc")
                    } else {
                        format!("{s:.1}×  ·  {mode_lbl}  ·  G mode  ·  Wheel")
                    };
                    draw_text_glass(st.hud_dib.bits, HUD_W, HUD_H, &mut st.hud_mask, st.fonts.mono, &txt, 10, 0, HUD_W - 20, HUD_H, st.palette.text, Align::Center);

                    let sdc = unsafe { GetDC(HWND::default()) };
                    if !sdc.0.is_null() {
                        let dst = POINT { x: st.screen.x + (sw - HUD_W) / 2, y: st.screen.y + 18 };
                        let sz = SIZE { cx: HUD_W, cy: HUD_H };
                        let src = POINT { x: 0, y: 0 };
                        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 242, AlphaFormat: AC_SRC_ALPHA as u8 };
                        unsafe {
                            let _ = UpdateLayeredWindow(st.hud_hwnd, sdc, Some(&dst), Some(&sz), st.hud_dib.hdc, Some(&src), COLORREF(0), Some(&blend), ULW_ALPHA);
                            ReleaseDC(HWND::default(), sdc);
                        }
                    }
                }
            }
        }

        if st.closing && (st.cur_scale - 1.0).abs() < 0.04 {
            FZ_DONE.with(|d| d.set(true));
        }
    }

    unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        match msg {
            WM_SETCURSOR => {
                if let Ok(cur) = unsafe { LoadCursorW(None, IDC_ARROW) } { unsafe { let _ = SetCursor(cur); } }
                LRESULT(1)
            }
            WM_TIMER => {
                FZ.with(|s| { if let Ok(mut g) = s.try_borrow_mut() && let Some(st) = g.as_mut() { render_frame(st); } });
                LRESULT(0)
            }
            WM_MOUSEWHEEL => {
                let delta = ((wparam.0 >> 16) as i16) as i32;
                FZ.with(|s| {
                    if let Ok(mut g) = s.try_borrow_mut() && let Some(st) = g.as_mut() && !st.closing {
                        let step = if delta > 0 { 0.6 } else { -0.6 };
                        st.target_scale = (st.target_scale + step).clamp(1.25, 12.0);
                        st.saved_scale = st.target_scale.round().clamp(2.0, 12.0) as u8;
                    }
                });
                LRESULT(0)
            }
            WM_LBUTTONDOWN | WM_RBUTTONDOWN => {
                FZ.with(|s| {
                    if let Ok(mut g) = s.try_borrow_mut() && let Some(st) = g.as_mut() {
                        st.closing = true;
                        st.target_scale = 1.0;
                    }
                });
                LRESULT(0)
            }
            _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
        }
    }

    unsafe extern "system" fn plain_wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }

    let Ok(hinst) = (unsafe { GetModuleHandleW(PCWSTR::null()) }) else { return initial_scale; };
    let cls_w: Vec<u16> = CLS.encode_utf16().chain(std::iter::once(0)).collect();
    let hud_w: Vec<u16> = HUD_CLS.encode_utf16().chain(std::iter::once(0)).collect();
    let arrow = unsafe { LoadCursorW(None, IDC_ARROW).unwrap_or_default() };
    unsafe {
        let _ = RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: hinst.into(), lpszClassName: PCWSTR(cls_w.as_ptr()), hCursor: arrow, ..Default::default() });
        let _ = RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(plain_wndproc), hInstance: hinst.into(), lpszClassName: PCWSTR(hud_w.as_ptr()), ..Default::default() });
    }

    let Ok(hwnd) = (unsafe { CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW, PCWSTR(cls_w.as_ptr()), PCWSTR::null(), WS_POPUP, screen.x, screen.y, screen.width, screen.height, HWND::default(), None, hinst, None) }) else { return initial_scale; };
    let Ok(hud_hwnd) = (unsafe { CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_NOACTIVATE, PCWSTR(hud_w.as_ptr()), PCWSTR::null(), WS_POPUP, 0, 0, HUD_W, HUD_H, HWND::default(), None, hinst, None) }) else {
        unsafe { let _ = DestroyWindow(hwnd); }
        return initial_scale;
    };

    let init_s = initial_scale.clamp(2, 12) as f32;
    let (hold_vk, toggle_hk, toggle_label) = match trigger {
        ZoomTrigger::Preview => (None, None, None),
        ZoomTrigger::Hold(hk) => (Some(hk.vk), None, None),
        ZoomTrigger::Toggle(hk) => (None, Some(hk), Some(hk.format())),
    };
    let toggle_down_now = toggle_hk.map(combo_down).unwrap_or(false);
    let st = State {
        hwnd,
        hud_hwnd,
        src_bytes: frame.bytes,
        screen,
        view_dib: CachedDib::default(),
        cur_scale: 1.0,
        target_scale: init_s,
        saved_scale: initial_scale.clamp(2, 12),
        fx: (init_pt.x - screen.x) as f32,
        fy: (init_pt.y - screen.y) as f32,
        last_drawn_s: -1.0,
        last_drawn_fx: -1.0,
        last_drawn_fy: -1.0,
        last_drawn_nearest: false,
        last_hud_tenths: -1,
        last_hud_nearest: false,
        show_grid: show_grid_init,
        hold_vk,
        toggle_hk,
        toggle_label,
        toggle_armed: !toggle_down_now,
        prev_toggle_down: toggle_down_now,
        opened_at: std::time::Instant::now(),
        grace_frames: 10,
        closing: false,
        prev_plus: false,
        prev_minus: false,
        prev_g: false,
        last_tick: std::time::Instant::now(),
        fonts: Fonts::new(&palette.font, 0.94),
        hud_canvas: Canvas::transparent(HUD_W, HUD_H),
        hud_dib: CachedDib::default(),
        hud_mask: CachedDib::default(),
        palette: palette.clone(),
    };
    FZ.with(|s| {
        if let Ok(mut g) = s.try_borrow_mut() {
            *g = Some(st);
        }
    });
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
        let _ = SetFocus(hwnd);
        let _ = ShowWindow(hud_hwnd, SW_SHOWNOACTIVATE);
        let _ = SetTimer(hwnd, TIMER_ID, 14, None);
    }

    FZ_DONE.with(|d| d.set(false));
    let mut msg = MSG::default();
    unsafe {
        loop {
            if FZ_DONE.with(|d| d.get()) {
                break;
            }
            if PeekMessageW(&mut msg, HWND::default(), 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_QUIT { break; }
                // Swallow zoom hotkey so Toggle exits cleanly and never re-queues WM_APP_DO_ZOOM.
                if msg.message == WM_HOTKEY && msg.wParam.0 as i32 == HOTKEY_ID_ZOOM {
                    FZ.with(|s| {
                        if let Ok(mut g) = s.try_borrow_mut()
                            && let Some(st) = g.as_mut()
                            && !st.closing
                            && st.hold_vk.is_none()
                            && st.toggle_armed
                            && st.opened_at.elapsed() > std::time::Duration::from_millis(120)
                        {
                            st.closing = true;
                            st.target_scale = 1.0;
                        }
                    });
                    continue;
                }
                if msg.message == crate::instance::WM_APP_DO_ZOOM {
                    continue;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            } else {
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
        }
        let _ = KillTimer(hwnd, TIMER_ID);
        let _ = DestroyWindow(hud_hwnd);
        let _ = DestroyWindow(hwnd);
    }
    FZ.with(|s| s.try_borrow_mut().ok().and_then(|mut g| g.take()).map(|st| st.saved_scale).unwrap_or(initial_scale))
}

#[cfg(not(windows))]
pub fn run_fullscreen_zoom(_trigger: ZoomTrigger, initial_scale: u8, _show_grid: bool, _palette: &Palette) -> u8 {
    initial_scale
}
