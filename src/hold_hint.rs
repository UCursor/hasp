//! Hold-Modifier Shortcut Guide (v0.6.0):
//! Hold `Ctrl` or `Alt` alone without moving the mouse:
//! - 350 ms hold delay, then a snappy 900 ms smooth eased radial countdown
//! - Expands into a clean, compact translucent keycap sheet (no big black slab!)
//!   showing BOTH built-in Windows shortcuts (Ctrl+C, Ctrl+V, Ctrl+Z, Alt+Tab...)
//!   AND all enabled `toolbx+` / custom app shortcuts for that modifier!
//! - Cancels immediately if the mouse moves more than 6 px.

use crate::look::Palette;

#[cfg(windows)]
pub mod win {
    use super::Palette;
    use crate::color_core::Rgb;
    use crate::raster::Canvas;
    use crate::text::win::{Align, CachedDib, Fonts, draw_text_glass};
    use std::cell::RefCell;
    use std::sync::atomic::{AtomicBool, AtomicI32, AtomicI64, AtomicU8, Ordering};
    use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
    use windows::Win32::Graphics::Gdi::{AC_SRC_ALPHA, AC_SRC_OVER, BLENDFUNCTION, GetDC, ReleaseDC};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, CreateWindowExW, DefWindowProcW, DestroyWindow, GetCursorPos,
        GetSystemMetrics, HHOOK, KBDLLHOOKSTRUCT, RegisterClassW, SM_CXSCREEN, SM_CYSCREEN,
        SetWindowsHookExW, ShowWindow, SW_HIDE, SW_SHOWNOACTIVATE, ULW_ALPHA, UnhookWindowsHookEx,
        UpdateLayeredWindow, WH_KEYBOARD_LL, WNDCLASSW, WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN,
        WM_SYSKEYUP, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
        WS_EX_TRANSPARENT, WS_POPUP,
    };
    use windows::core::PCWSTR;

    static HELD_MOD: AtomicU8 = AtomicU8::new(0); // 0 = none, 1 = Alt, 2 = Ctrl
    static HELD_SINCE_MS: AtomicI64 = AtomicI64::new(0);
    static START_X: AtomicI32 = AtomicI32::new(0);
    static START_Y: AtomicI32 = AtomicI32::new(0);
    static CANCELLED_BY_MOVE: AtomicBool = AtomicBool::new(false);
    static ENABLED: AtomicBool = AtomicBool::new(true);

    const HOLD_DELAY_MS: i64 = 350;
    const COUNTDOWN_MS: i64 = 900;
    const MOVE_CANCEL_PX: i32 = 6;

    const CTRL_BUILTINS: &[(&str, &str)] = &[
        ("Ctrl+C", "Copy"),
        ("Ctrl+V", "Paste"),
        ("Ctrl+X", "Cut"),
        ("Ctrl+Z", "Undo"),
        ("Ctrl+Y", "Redo"),
        ("Ctrl+A", "Select All"),
        ("Ctrl+F", "Find"),
        ("Ctrl+S", "Save"),
        ("Ctrl+W", "Close Tab"),
        ("Ctrl+T", "New Tab"),
    ];

    const ALT_BUILTINS: &[(&str, &str)] = &[
        ("Alt+Tab", "Switch App"),
        ("Alt+F4", "Close Window"),
        ("Alt+Enter", "Properties"),
    ];

    fn now_ms() -> i64 {
        use std::time::{SystemTime, UNIX_EPOCH};
        SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as i64
    }

    pub fn is_holding() -> bool {
        ENABLED.load(Ordering::Relaxed)
            && HELD_MOD.load(Ordering::Relaxed) != 0
            && !CANCELLED_BY_MOVE.load(Ordering::Relaxed)
    }

    unsafe extern "system" fn hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code >= 0 && ENABLED.load(Ordering::Relaxed) {
            let msg = wparam.0 as u32;
            let kb = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
            let vk = kb.vkCode;
            let is_down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
            let is_up = msg == WM_KEYUP || msg == WM_SYSKEYUP;
            let is_alt = matches!(vk, 0x12 | 0xA4 | 0xA5);
            let is_ctrl = matches!(vk, 0x11 | 0xA2 | 0xA3);
            if is_down {
                if (is_alt || is_ctrl) && HELD_MOD.load(Ordering::Relaxed) == 0 {
                    let mut pt = POINT::default();
                    unsafe { let _ = GetCursorPos(&mut pt); }
                    START_X.store(pt.x, Ordering::Relaxed);
                    START_Y.store(pt.y, Ordering::Relaxed);
                    CANCELLED_BY_MOVE.store(false, Ordering::Relaxed);
                    HELD_SINCE_MS.store(now_ms(), Ordering::Relaxed);
                    HELD_MOD.store(if is_alt { 1 } else { 2 }, Ordering::Relaxed);
                } else if !is_alt && !is_ctrl {
                    HELD_MOD.store(0, Ordering::Relaxed);
                    CANCELLED_BY_MOVE.store(false, Ordering::Relaxed);
                }
            } else if is_up && (is_alt || is_ctrl) {
                HELD_MOD.store(0, Ordering::Relaxed);
                CANCELLED_BY_MOVE.store(false, Ordering::Relaxed);
            }
        }
        unsafe { CallNextHookEx(HHOOK::default(), code, wparam, lparam) }
    }

    unsafe extern "system" fn plain_wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }

    pub struct HoldGuide {
        hook: Option<HHOOK>,
        hwnd: HWND,
        canvas: Canvas,
        dib: CachedDib,
        mask_dib: CachedDib,
        fonts: Fonts,
        visible: bool,
    }

    impl HoldGuide {
        pub fn new(palette: &Palette) -> Option<Self> {
            let hinst = unsafe { GetModuleHandleW(PCWSTR::null()) }.ok()?;
            let cls_w: Vec<u16> = "ToolbxPlusHoldGuide".encode_utf16().chain(std::iter::once(0)).collect();
            unsafe {
                let _ = RegisterClassW(&WNDCLASSW {
                    lpfnWndProc: Some(plain_wndproc),
                    hInstance: hinst.into(),
                    lpszClassName: PCWSTR(cls_w.as_ptr()),
                    ..Default::default()
                });
            }
            let hwnd = unsafe {
                CreateWindowExW(
                    WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
                    PCWSTR(cls_w.as_ptr()),
                    PCWSTR::null(),
                    WS_POPUP,
                    0, 0, 10, 10,
                    HWND::default(), None, hinst, None,
                )
            }
            .ok()?;
            let hook = unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook_proc), hinst, 0).ok() };
            Some(Self {
                hook,
                hwnd,
                canvas: Canvas::transparent(360, 220),
                dib: CachedDib::default(),
                mask_dib: CachedDib::default(),
                fonts: Fonts::new(&palette.font, 0.94),
                visible: false,
            })
        }

        pub fn set_enabled(&self, on: bool) {
            ENABLED.store(on, Ordering::Relaxed);
            if !on {
                HELD_MOD.store(0, Ordering::Relaxed);
                CANCELLED_BY_MOVE.store(false, Ordering::Relaxed);
            }
        }

        pub fn tick(&mut self, palette: &Palette, shortcuts: &[(String, String)]) {
            let m = HELD_MOD.load(Ordering::Relaxed);
            if m == 0 || !ENABLED.load(Ordering::Relaxed) || CANCELLED_BY_MOVE.load(Ordering::Relaxed) {
                self.hide();
                return;
            }
            let mut pt = POINT::default();
            unsafe { let _ = GetCursorPos(&mut pt); }
            let dx = pt.x - START_X.load(Ordering::Relaxed);
            let dy = pt.y - START_Y.load(Ordering::Relaxed);
            if dx * dx + dy * dy > MOVE_CANCEL_PX * MOVE_CANCEL_PX {
                CANCELLED_BY_MOVE.store(true, Ordering::Relaxed);
                self.hide();
                return;
            }

            let elapsed_ms = (now_ms() - HELD_SINCE_MS.load(Ordering::Relaxed)).max(0);
            if elapsed_ms < HOLD_DELAY_MS {
                self.hide();
                return;
            }

            let mod_name = if m == 1 { "Alt" } else { "Ctrl" };
            let mut items: Vec<(String, String, bool)> = Vec::new();
            // User / enabled toolbx+ shortcuts first (accent highlighted!)
            for (hk, label) in shortcuts {
                if hk.to_ascii_lowercase().contains(&mod_name.to_ascii_lowercase()) {
                    items.push((hk.clone(), label.clone(), true));
                }
            }
            // Built-in Windows shortcuts for Ctrl / Alt!
            let builtins = if m == 1 { ALT_BUILTINS } else { CTRL_BUILTINS };
            for (k, lbl) in builtins {
                if !items.iter().any(|(hk, _, _)| hk.eq_ignore_ascii_case(k)) {
                    items.push(((*k).to_string(), (*lbl).to_string(), false));
                }
            }
            if items.is_empty() {
                self.hide();
                return;
            }

            let sx = START_X.load(Ordering::Relaxed);
            let sy = START_Y.load(Ordering::Relaxed);
            let surface = palette.card;
            let sw = unsafe { GetSystemMetrics(SM_CXSCREEN) };
            let sh = unsafe { GetSystemMetrics(SM_CYSCREEN) };

            if elapsed_ms < HOLD_DELAY_MS + COUNTDOWN_MS {
                // Snappy, smooth eased radial countdown arc matching the active theme!
                let t = ((elapsed_ms - HOLD_DELAY_MS) as f32 / COUNTDOWN_MS as f32).clamp(0.0, 1.0);
                let eased = 1.0 - (1.0 - t).powi(3);
                let fade = (t * 4.5).clamp(0.0, 1.0);
                let d = 46;
                let c = d as f32 * 0.5;
                self.canvas.resize_if_needed(d, d);
                self.canvas.clear_transparent();
                self.canvas.fill_circle_aa(c, c, 19.0, surface, 0.78);
                self.canvas.stroke_circle_aa(c, c, 16.5, 2.0, palette.border, 0.8);
                self.canvas.stroke_arc_aa(c, c, 16.5, 2.6, eased, palette.accent, 1.0);
                self.dib.ensure(d, d);
                self.dib.copy_from_slice(self.canvas.pixels());
                let badge = if m == 1 { "A" } else { "C" };
                draw_text_glass(self.dib.bits, d, d, &mut self.mask_dib, self.fonts.small, badge, 0, 0, d, d, palette.text, Align::Center);
                self.present(sx + 16, sy + 16, d, d, (fade * 245.0).round() as u8);
            } else {
                // Clean, lightweight translucent 2-column keycap strip (NO big black background!).
                let fade = ((elapsed_ms - HOLD_DELAY_MS - COUNTDOWN_MS) as f32 / 140.0).clamp(0.0, 1.0);
                let cols = 2usize;
                let rows = items.len().div_ceil(cols);
                let col_w = 166i32;
                let row_h = 28i32;
                let pad = 10i32;
                let header_h = 24i32;
                let w = pad * 2 + col_w * cols as i32;
                let h = pad + header_h + rows as i32 * row_h + pad;

                self.canvas.resize_if_needed(w, h);
                self.canvas.clear_transparent();
                // Soft translucent tint matching theme, NOT an opaque black slab!
                let bg_alpha = if palette.is_dark { 0.72 } else { 0.82 };
                self.canvas.fill_squircle_alpha(0, 0, w, h, 14.0, surface, bg_alpha, Some((palette.border, 1.0)));

                let cap_bg = if palette.is_dark { Rgb::new(255, 255, 255) } else { Rgb::new(20, 20, 28) };
                for (i, (hk, _lbl, is_app)) in items.iter().enumerate() {
                    let col = (i % cols) as i32;
                    let row = (i / cols) as i32;
                    let rx = pad + col * col_w;
                    let ry = pad + header_h + row * row_h + 2;
                    let cap_w = (hk.len() as i32 * 6 + 14).clamp(48, 76);
                    if *is_app {
                        self.canvas.fill_squircle_alpha(rx, ry, cap_w, 22, 6.0, palette.accent, 0.22, Some((palette.accent, 0.75)));
                    } else {
                        self.canvas.fill_squircle_alpha(rx, ry, cap_w, 22, 6.0, cap_bg, 0.08, Some((palette.border, 0.9)));
                    }
                }

                self.dib.ensure(w, h);
                self.dib.copy_from_slice(self.canvas.pixels());
                draw_text_glass(self.dib.bits, w, h, &mut self.mask_dib, self.fonts.small, &format!("{mod_name} shortcuts"), pad + 2, pad - 1, w - pad * 2, header_h, palette.accent, Align::Left);
                for (i, (hk, lbl, is_app)) in items.iter().enumerate() {
                    let col = (i % cols) as i32;
                    let row = (i / cols) as i32;
                    let rx = pad + col * col_w;
                    let ry = pad + header_h + row * row_h + 2;
                    let cap_w = (hk.len() as i32 * 6 + 14).clamp(48, 76);
                    draw_text_glass(self.dib.bits, w, h, &mut self.mask_dib, self.fonts.small, hk, rx, ry, cap_w, 22, if *is_app { palette.accent } else { palette.text }, Align::Center);
                    draw_text_glass(self.dib.bits, w, h, &mut self.mask_dib, self.fonts.small, lbl, rx + cap_w + 8, ry, col_w - cap_w - 14, 22, palette.text_secondary, Align::Left);
                }
                let px = (sx + 16).min(sw - w - 12).max(12);
                let py = (sy + 16).min(sh - h - 12).max(12);
                self.present(px, py, w, h, (fade * 250.0).round() as u8);
            }
        }

        fn hide(&mut self) {
            if self.visible {
                unsafe { let _ = ShowWindow(self.hwnd, SW_HIDE); }
                self.visible = false;
            }
        }

        fn present(&mut self, x: i32, y: i32, w: i32, h: i32, alpha: u8) {
            let sdc = unsafe { GetDC(HWND::default()) };
            let dst = POINT { x, y };
            let sz = SIZE { cx: w, cy: h };
            let src = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: alpha, AlphaFormat: AC_SRC_ALPHA as u8 };
            unsafe {
                if !self.visible {
                    let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
                    self.visible = true;
                }
                let _ = UpdateLayeredWindow(self.hwnd, sdc, Some(&dst), Some(&sz), self.dib.hdc, Some(&src), COLORREF(0), Some(&blend), ULW_ALPHA);
                ReleaseDC(HWND::default(), sdc);
            }
        }
    }

    impl Drop for HoldGuide {
        fn drop(&mut self) {
            if let Some(h) = self.hook { unsafe { let _ = UnhookWindowsHookEx(h); } }
            if !self.hwnd.0.is_null() { unsafe { let _ = DestroyWindow(self.hwnd); } }
        }
    }

    thread_local! {
        pub static GUIDE: RefCell<Option<HoldGuide>> = const { RefCell::new(None) };
    }
}
