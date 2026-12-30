//! DPI-aware Screen Ruler with faithful React Bits `<Crosshair />` port:
//! - Smooth trailing crosshair lines (`smoothing = 0.35`; hold **`Ctrl`** = freestyle mode, `0.0` lag)
//! - Line styles: press `S` to cycle `solid` -> `dashed` -> `dotted`, optional pointer gap & edge fade
//! - Edge coordinate pill tags along top/left viewport edges
//! - Animated target-lock corner brackets + `W × H` tag from live contrast edge finder (`Space`)
//! - Expanding `clickPulse` rings on clicks + `play_finish_pulse` micro-animation on finish
//! - Box + diagonal measurement (`px`/`dip`/`in`/`cm`/`rem`), `Shift` axis lock, `A` 45° snap,
//!   `M` compare, `G`/`Shift+G` pinned guides, `C` clear, `Enter` copy.

use crate::look::Palette;
use crate::measure::{
    GuideOrientation, Measure, Point, Snap, Unit, format_angle, format_box_line,
    format_distance, format_measure_copy, measure,
};

pub struct RulerResult {
    pub summary: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LineStyle {
    Solid,
    Dashed,
    Dotted,
}

impl LineStyle {
    fn cycle(self) -> Self {
        match self {
            LineStyle::Solid => LineStyle::Dashed,
            LineStyle::Dashed => LineStyle::Dotted,
            LineStyle::Dotted => LineStyle::Solid,
        }
    }
    fn label(self) -> &'static str {
        match self {
            LineStyle::Solid => "solid",
            LineStyle::Dashed => "dashed",
            LineStyle::Dotted => "dotted",
        }
    }
}

fn gcd(mut a: i64, mut b: i64) -> i64 {
    a = a.abs();
    b = b.abs();
    while b != 0 {
        let t = a % b;
        a = b;
        b = t;
    }
    a.max(1)
}

fn aspect_ratio_label(w: i64, h: i64) -> String {
    if w <= 0 || h <= 0 {
        return "-".into();
    }
    let g = gcd(w, h);
    let rw = w / g;
    let rh = h / g;
    if rw <= 32 && rh <= 32 {
        format!("{rw}:{rh}")
    } else {
        format!("{:.2}:1", w as f64 / h as f64)
    }
}

#[cfg(windows)]
pub fn run_ruler(
    initial_unit: Unit,
    angle_snap_default: bool,
    palette: &Palette,
) -> Option<RulerResult> {
    use crate::capture::{capture_virtual_screen, current_virtual_screen, dpi_at_point};
    use crate::color_core::{Rgb, best_fg};
    use crate::raster::Canvas;
    use crate::shaders::apply_glass_sheen;
    use crate::text::win::{Align, CachedDib, Fonts, draw_text, fix_alpha_opaque};
    use std::cell::RefCell;
    use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
    use windows::Win32::Graphics::Gdi::{
        AC_SRC_ALPHA, AC_SRC_OVER, BLENDFUNCTION, GetDC, GetStockObject, HBRUSH, ReleaseDC,
        WHITE_BRUSH,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, ReleaseCapture, SetCapture, SetFocus, VK_CONTROL, VK_DOWN, VK_ESCAPE,
        VK_LEFT, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_SPACE, VK_UP,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos,
        IDC_CROSS, KillTimer, LWA_ALPHA, LoadCursorW, MSG, PeekMessageW, PM_REMOVE, PostQuitMessage,
        RegisterClassW, SetCursor, SetCursorPos, SetLayeredWindowAttributes, SetTimer,
        SetWindowPos, ShowWindow, SW_HIDE, SW_SHOW, SW_SHOWNOACTIVATE, SWP_NOACTIVATE,
        SWP_NOZORDER, TranslateMessage, ULW_ALPHA, UpdateLayeredWindow, WNDCLASSW, WM_DESTROY,
        WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_QUIT,
        WM_RBUTTONDOWN, WM_SETCURSOR, WM_TIMER, WS_EX_LAYERED, WS_EX_NOACTIVATE,
        WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
    };
    use windows::core::PCWSTR;

    let frame = capture_virtual_screen().ok();
    let screen = frame.as_ref().map(|f| f.screen).or_else(current_virtual_screen)?;
    let mut pt = POINT::default();
    unsafe { let _ = GetCursorPos(&mut pt); }

    const OVERLAY_CLS: &str = "ToolbxPlusRulerBg";
    const HUD_CLS: &str = "ToolbxPlusRulerHud";
    const LINE_CLS: &str = "ToolbxPlusRulerLine";
    const TIMER_ID: usize = 61;
    const HUD_W: i32 = 356;
    const HUD_H: i32 = 128;
    const TAG_W: i32 = 64;
    const TAG_H: i32 = 18;
    const CROSS_GAP: i32 = 6;
    const BASE_SMOOTHING: f32 = 0.35;

    fn col_diff(a: Rgb, b: Rgb) -> i32 {
        (a.r as i32 - b.r as i32).abs()
            + (a.g as i32 - b.g as i32).abs()
            + (a.b as i32 - b.b as i32).abs()
    }

    /// Shoots 4 rays from `(x, y)` to find nearest high-contrast UI bounds.
    fn find_edges(f: &crate::capture::Frame, x: i32, y: i32) -> (i32, i32, i32, i32) {
        let base = f.sample(x, y);
        let thresh = 24;
        let max_scan = 900;
        let mut left = 0;
        for d in 1..max_scan {
            if x - d < f.screen.x { left = d; break; }
            if col_diff(base, f.sample(x - d, y)) > thresh { left = d; break; }
            left = d;
        }
        let mut right = 0;
        for d in 1..max_scan {
            if x + d >= f.screen.right() { right = d; break; }
            if col_diff(base, f.sample(x + d, y)) > thresh { right = d; break; }
            right = d;
        }
        let mut up = 0;
        for d in 1..max_scan {
            if y - d < f.screen.y { up = d; break; }
            if col_diff(base, f.sample(x, y - d)) > thresh { up = d; break; }
            up = d;
        }
        let mut down = 0;
        for d in 1..max_scan {
            if y + d >= f.screen.bottom() { down = d; break; }
            if col_diff(base, f.sample(x, y + d)) > thresh { down = d; break; }
            down = d;
        }
        (left, right, up, down)
    }

    struct Pulse {
        x: i32,
        y: i32,
        age: f32,
    }

    struct LockBox {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        alpha: f32,
    }

    struct RulerState {
        screen: crate::capture::VirtualScreen,
        frame: Option<crate::capture::Frame>,
        palette: Palette,
        fonts: Fonts,
        unit: Unit,
        use_rem: bool,
        angle_snap: bool,
        spacing_mode: bool,
        line_style: LineStyle,
        guide_orient: GuideOrientation,
        guide_hwnds: Vec<HWND>,
        hinst: windows::Win32::Foundation::HMODULE,
        line_cls: Vec<u16>,
        start: Option<Point>,
        prev_measure: Option<Measure>,
        uia: Option<crate::uia_probe::win::UiaProbe>,
        cached_comp: Option<crate::uia_probe::ComponentBounds>,
        last_probe_pt: Point,
        cursor: Point,
        smooth_x: f32,
        smooth_y: f32,
        lock: LockBox,
        pulses: Vec<Pulse>,
        dragging: bool,
        last_measure: Option<Measure>,
        result: Option<RulerResult>,
        finish_pt: Option<Point>,
        cancelled: bool,
        last_tick: std::time::Instant,
        hud_hwnd: HWND,
        hline_l_hwnd: HWND,
        hline_r_hwnd: HWND,
        vline_t_hwnd: HWND,
        vline_b_hwnd: HWND,
        xtag_hwnd: HWND,
        ytag_hwnd: HWND,
        box_hwnd: HWND,
        pulse_hwnd: HWND,
        hud_canvas: Canvas,
        hud_dib: CachedDib,
        box_canvas: Canvas,
        box_dib: CachedDib,
        tag_canvas: Canvas,
        tag_dib: CachedDib,
        pulse_canvas: Canvas,
        pulse_dib: CachedDib,
    }

    thread_local! {
        static RULER_STATE: RefCell<Option<RulerState>> = const { RefCell::new(None) };
    }

    fn shift_down() -> bool {
        unsafe { (GetAsyncKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0 }
    }

    fn ctrl_down() -> bool {
        unsafe { (GetAsyncKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0 }
    }

    fn format_val(px: f64, dpi: u32, unit: Unit, use_rem: bool) -> String {
        if use_rem {
            format!("{:.2} rem", px / 16.0)
        } else {
            format_distance(px, dpi, unit)
        }
    }

    fn spawn_guide(st: &mut RulerState, orient: GuideOrientation, pos: i32) {
        let (x, y, w, h) = match orient {
            GuideOrientation::Horizontal => (st.screen.x, pos, st.screen.width, 1),
            GuideOrientation::Vertical => (pos, st.screen.y, 1, st.screen.height),
        };
        if let Ok(hwnd) = unsafe {
            CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
                PCWSTR(st.line_cls.as_ptr()),
                PCWSTR::null(),
                WS_POPUP,
                x, y, w, h,
                HWND::default(), None, st.hinst, None,
            )
        } {
            unsafe {
                let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 210, LWA_ALPHA);
                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            }
            st.guide_hwnds.push(hwnd);
        }
    }

    fn clear_guides(st: &mut RulerState) {
        for h in st.guide_hwnds.drain(..) {
            unsafe { let _ = DestroyWindow(h); }
        }
    }

    fn push_tag(hwnd: HWND, x: i32, y: i32, label: &str, fill: Rgb, canvas: &mut Canvas, dib: &mut CachedDib, font: windows::Win32::Graphics::Gdi::HFONT) {
        canvas.resize_if_needed(TAG_W, TAG_H);
        canvas.clear_transparent();
        canvas.fill_squircle(0, 0, TAG_W, TAG_H, 4.0, fill, None);
        dib.ensure(TAG_W, TAG_H);
        dib.copy_from_slice(canvas.pixels());
        draw_text(dib.hdc, font, label, 0, 0, TAG_W, TAG_H, best_fg(fill), Align::Center);
        fix_alpha_opaque(dib.bits, TAG_W, TAG_H);
        let sdc = unsafe { GetDC(HWND::default()) };
        let dst = POINT { x, y };
        let sz = SIZE { cx: TAG_W, cy: TAG_H };
        let src = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 235, AlphaFormat: AC_SRC_ALPHA as u8 };
        unsafe {
            let _ = UpdateLayeredWindow(hwnd, sdc, Some(&dst), Some(&sz), dib.hdc, Some(&src), COLORREF(0), Some(&blend), ULW_ALPHA);
            ReleaseDC(HWND::default(), sdc);
        }
    }

    fn tick_and_render(st: &mut RulerState) {
        let now = std::time::Instant::now();
        let dt = (now - st.last_tick).as_secs_f32().clamp(0.001, 0.05);
        st.last_tick = now;

        // React Bits `<Crosshair />` smoothing. Holding Ctrl drops smoothing to 0.0 (freestyle).
        let freestyle = ctrl_down();
        let smoothing = if freestyle { 0.0 } else { BASE_SMOOTHING };
        let follow = if smoothing <= 0.001 {
            1.0
        } else {
            1.0 - (-dt / (0.008 + smoothing * 0.16)).exp()
        };
        st.smooth_x += (st.cursor.x as f32 - st.smooth_x) * follow;
        st.smooth_y += (st.cursor.y as f32 - st.smooth_y) * follow;

        let cx = st.smooth_x.round() as i32;
        let cy = st.smooth_y.round() as i32;

        let line_c = if st.palette.is_dark { Rgb::WHITE } else { Rgb::new(20, 20, 24) };
        let accent = st.palette.accent;
        let bg = if st.palette.is_dark { Rgb::BLACK } else { st.palette.card };
        let border = if st.palette.is_dark { Rgb::new(56, 56, 62) } else { st.palette.border };
        let muted = if st.palette.is_dark { Rgb::new(150, 150, 156) } else { st.palette.text_secondary };

        let snap = Snap {
            lock_axis: shift_down() && !freestyle,
            angle_step_deg: if st.angle_snap && !freestyle { Some(45) } else { None },
        };
        let dpi = dpi_at_point(st.cursor.x, st.cursor.y);
        let swatch = st.frame.as_ref().map(|f| f.sample(st.cursor.x, st.cursor.y)).unwrap_or(Rgb::BLACK);

        // 4 split crosshair hairlines with center gap (React Bits `gap` prop!).
        let gap = CROSS_GAP;
        let h_alpha: u8 = match st.line_style { LineStyle::Solid => 145, LineStyle::Dashed => 115, LineStyle::Dotted => 85 };
        unsafe {
            let lw = (cx - gap - st.screen.x).max(0);
            let rx = cx + gap;
            let rw = (st.screen.right() - rx).max(0);
            let th = (cy - gap - st.screen.y).max(0);
            let by = cy + gap;
            let bh = (st.screen.bottom() - by).max(0);
            let _ = SetWindowPos(st.hline_l_hwnd, HWND::default(), st.screen.x, cy, lw.max(1), 1, SWP_NOZORDER | SWP_NOACTIVATE);
            let _ = SetWindowPos(st.hline_r_hwnd, HWND::default(), rx, cy, rw.max(1), 1, SWP_NOZORDER | SWP_NOACTIVATE);
            let _ = SetWindowPos(st.vline_t_hwnd, HWND::default(), cx, st.screen.y, 1, th.max(1), SWP_NOZORDER | SWP_NOACTIVATE);
            let _ = SetWindowPos(st.vline_b_hwnd, HWND::default(), cx, by, 1, bh.max(1), SWP_NOZORDER | SWP_NOACTIVATE);
            let _ = SetLayeredWindowAttributes(st.hline_l_hwnd, COLORREF(0), h_alpha, LWA_ALPHA);
            let _ = SetLayeredWindowAttributes(st.hline_r_hwnd, COLORREF(0), h_alpha, LWA_ALPHA);
            let _ = SetLayeredWindowAttributes(st.vline_t_hwnd, COLORREF(0), h_alpha, LWA_ALPHA);
            let _ = SetLayeredWindowAttributes(st.vline_b_hwnd, COLORREF(0), h_alpha, LWA_ALPHA);
        }

        // Edge coordinate pill tags (React Bits `showCoordinates`!).
        let xtag_x = (cx - TAG_W / 2).clamp(st.screen.x + 4, st.screen.right() - TAG_W - 4);
        let ytag_y = (cy - TAG_H / 2).clamp(st.screen.y + 4, st.screen.bottom() - TAG_H - 4);
        push_tag(st.xtag_hwnd, xtag_x, st.screen.y + 8, &format!("{}", st.cursor.x - st.screen.x), accent, &mut st.tag_canvas, &mut st.tag_dib, st.fonts.mono);
        push_tag(st.ytag_hwnd, st.screen.x + 8, ytag_y, &format!("{}", st.cursor.y - st.screen.y), accent, &mut st.tag_canvas, &mut st.tag_dib, st.fonts.mono);

        // Live UI component wrapping (ON by default! Press Space to toggle, hold Ctrl for freestyle!).
        let mut spacing_label: Option<String> = None;
        let goal = if st.start.is_none() && st.spacing_mode && !freestyle {
            let moved = (st.cursor.x - st.last_probe_pt.x).abs() >= 2
                || (st.cursor.y - st.last_probe_pt.y).abs() >= 2;
            if moved {
                st.last_probe_pt = st.cursor;
                let skip = [
                    st.hud_hwnd.0 as isize,
                    st.hline_l_hwnd.0 as isize,
                    st.hline_r_hwnd.0 as isize,
                    st.vline_t_hwnd.0 as isize,
                    st.vline_b_hwnd.0 as isize,
                    st.xtag_hwnd.0 as isize,
                    st.ytag_hwnd.0 as isize,
                    st.box_hwnd.0 as isize,
                    st.pulse_hwnd.0 as isize,
                ];
                st.cached_comp = st.uia.as_mut().and_then(|u| {
                    u.probe(st.cursor.x, st.cursor.y, st.screen.width, st.screen.height, &skip)
                });
            }
            if let Some(ref cb) = st.cached_comp {
                // Also compare against contrast-ray box and prefer the tighter visual control!
                let (use_x, use_y, use_w, use_h, lbl) = if let Some(ref f) = st.frame {
                    let (l, r, u, d) = find_edges(f, st.cursor.x, st.cursor.y);
                    let ew = l + r;
                    let eh = u + d;
                    let e_area = (ew as i64) * (eh as i64);
                    let u_area = (cb.width as i64) * (cb.height as i64);
                    if ew >= 10 && eh >= 10 && ew <= 900 && eh <= 500 && e_area * 10 < u_area * 7 {
                        (st.cursor.x - l, st.cursor.y - u, ew, eh, format!("{ew} × {eh} px"))
                    } else {
                        let t = if cb.name.trim().is_empty() {
                            format!("{} × {} px", cb.width, cb.height)
                        } else {
                            format!("{} ({} × {})", cb.name.chars().take(22).collect::<String>(), cb.width, cb.height)
                        };
                        (cb.x, cb.y, cb.width, cb.height, t)
                    }
                } else {
                    (cb.x, cb.y, cb.width, cb.height, format!("{} × {} px", cb.width, cb.height))
                };
                spacing_label = Some(lbl);
                Some((use_x as f32, use_y as f32, use_w.max(10) as f32, use_h.max(10) as f32))
            } else if let Some(ref f) = st.frame {
                let (l, r, u, d) = find_edges(f, st.cursor.x, st.cursor.y);
                spacing_label = Some(format!("←{l}px  →{r}px  ↑{u}px  ↓{d}px"));
                Some(((st.cursor.x - l) as f32, (st.cursor.y - u) as f32, (l + r).max(12) as f32, (u + d).max(12) as f32))
            } else {
                None
            }
        } else {
            None
        };
        let lock_k = 1.0 - (-dt / 0.065).exp();
        if let Some((gx, gy, gw, gh)) = goal {
            st.lock.x += (gx - st.lock.x) * lock_k;
            st.lock.y += (gy - st.lock.y) * lock_k;
            st.lock.w += (gw - st.lock.w) * lock_k;
            st.lock.h += (gh - st.lock.h) * lock_k;
            st.lock.alpha += (1.0 - st.lock.alpha) * lock_k;
        } else {
            st.lock.alpha += (0.0 - st.lock.alpha) * (1.0 - (-dt / 0.09).exp());
            if st.lock.alpha < 0.01 { st.lock.alpha = 0.0; }
        }

        // Render box overlay (measurement box OR target-lock corner brackets).
        if let Some(start) = st.start {
            let m = measure(start, st.cursor, snap);
            st.last_measure = Some(m);
            let pad = 12i32;
            let bx = start.x.min(m.end.x) - pad;
            let by = start.y.min(m.end.y) - pad;
            let bw = (m.width as i32 + pad * 2).clamp(28, 4096);
            let bh = (m.height as i32 + pad * 2).clamp(28, 4096);
            st.box_canvas.resize_if_needed(bw, bh);
            st.box_canvas.clear_transparent();
            let x0 = start.x - bx;
            let y0 = start.y - by;
            let x1 = m.end.x - bx;
            let y1 = m.end.y - by;
            let rx = x0.min(x1);
            let ry = y0.min(y1);
            let rw = (x1 - x0).abs().max(1);
            let rh = (y1 - y0).abs().max(1);
            if rw > 2 && rh > 2 {
                st.box_canvas.fill_rect_alpha(rx, ry, rw, rh, accent, 0.08);
                st.box_canvas.draw_brackets_aa(rx as f32, ry as f32, rw as f32, rh as f32, 1.8, line_c, 0.92);
            }
            // Diagonal measurement line with style (solid / dashed / dotted).
            draw_styled_line(&mut st.box_canvas, x0 as f32, y0 as f32, x1 as f32, y1 as f32, 1.8, accent, st.line_style);
            st.box_canvas.fill_circle_aa(x0 as f32, y0 as f32, 3.8, accent, 1.0);
            st.box_canvas.fill_circle_aa(x1 as f32, y1 as f32, 3.8, accent, 1.0);
            st.box_canvas.premultiply_alpha();
            st.box_dib.ensure(bw, bh);
            st.box_dib.copy_from_slice(st.box_canvas.pixels());
            present_layered(st.box_hwnd, bx, by, bw, bh, st.box_dib.hdc);
        } else if st.lock.alpha > 0.02 {
            let bx = st.lock.x.floor() as i32 - 4;
            let by = st.lock.y.floor() as i32 - 4;
            let bw = (st.lock.w.ceil() as i32 + 8).clamp(24, 4096);
            let bh = (st.lock.h.ceil() as i32 + 28).clamp(44, 4096);
            st.box_canvas.resize_if_needed(bw, bh);
            st.box_canvas.clear_transparent();
            st.box_canvas.draw_brackets_aa(4.0, 4.0, st.lock.w, st.lock.h, 2.0, accent, st.lock.alpha * 0.95);
            let lx = (4.0 + st.lock.w * 0.5) as i32;
            let ly = (4.0 + st.lock.h * 0.5) as i32;
            // Subtle center crosshair ticks inside locked target.
            st.box_canvas.fill_rect_alpha(4, ly, st.lock.w as i32, 1, accent, st.lock.alpha * 0.45);
            st.box_canvas.fill_rect_alpha(lx, 4, 1, st.lock.h as i32, accent, st.lock.alpha * 0.45);
            let tw = 88.min(bw - 8).max(48);
            st.box_canvas.fill_squircle((bw - tw) / 2, st.lock.h.ceil() as i32 + 6, tw, 18, 4.0, accent, None);
            st.box_canvas.premultiply_alpha();
            st.box_dib.ensure(bw, bh);
            st.box_dib.copy_from_slice(st.box_canvas.pixels());
            let dim = format!("{} × {}", st.lock.w.max(0.0).round() as i32, st.lock.h.max(0.0).round() as i32);
            draw_text(st.box_dib.hdc, st.fonts.mono, &dim, (bw - tw) / 2, st.lock.h.ceil() as i32 + 6, tw, 18, best_fg(accent), Align::Center);
            present_layered(st.box_hwnd, bx, by, bw, bh, st.box_dib.hdc);
        } else {
            st.last_measure = None;
            unsafe { let _ = ShowWindow(st.box_hwnd, SW_HIDE); }
        }

        // Expanding `clickPulse` ring overlay (React Bits `clickPulse`!).
        st.pulses.retain_mut(|p| { p.age += dt; p.age < 0.55 });
        if let Some(p) = st.pulses.last() {
            let pd = 84i32;
            st.pulse_canvas.resize_if_needed(pd, pd);
            st.pulse_canvas.clear_transparent();
            st.pulse_canvas.draw_pulse_ring(pd as f32 * 0.5, pd as f32 * 0.5, (p.age / 0.55).clamp(0.0, 1.0), 1.8, accent, 0.92);
            st.pulse_canvas.premultiply_alpha();
            st.pulse_dib.ensure(pd, pd);
            st.pulse_dib.copy_from_slice(st.pulse_canvas.pixels());
            present_layered(st.pulse_hwnd, p.x - pd / 2, p.y - pd / 2, pd, pd, st.pulse_dib.hdc);
        } else {
            unsafe { let _ = ShowWindow(st.pulse_hwnd, SW_HIDE); }
        }

        // Glass HUD card.
        st.hud_canvas.clear(bg);
        st.hud_canvas.fill_squircle(0, 0, HUD_W, HUD_H, 14.0, bg, Some((border, 1.1)));
        apply_glass_sheen(&mut st.hud_canvas, 0, 0, HUD_W, 44, st.palette.is_dark, 0.72);
        st.hud_canvas.fill_squircle(HUD_W - 36, 12, 22, 22, 6.0, swatch, Some((border, 1.0)));

        st.hud_dib.ensure(HUD_W, HUD_H);
        st.hud_dib.copy_from_slice(st.hud_canvas.pixels());

        let mode_badge = if freestyle { "FREESTYLE" } else { st.line_style.label() };
        if let Some(m) = st.last_measure {
            let primary = format_box_line(m.width, m.height);
            let dist = format_val(m.distance_px, dpi, st.unit, st.use_rem);
            let ang = format_angle(m.angle_deg);
            let ratio = aspect_ratio_label(m.width, m.height);
            let area = m.width.saturating_mul(m.height);
            let l2 = format!("d {dist} · {ang} · {ratio} · {area} px²");
            let l3 = if let Some(pm) = st.prev_measure {
                format!("vs prev {}×{} (Δ {:+}×{:+})", pm.width, pm.height, m.width - pm.width, m.height - pm.height)
            } else {
                format!("{} · {} DPI · {} · {} guides", swatch.to_hex_lower(), dpi, mode_badge, st.guide_hwnds.len())
            };
            draw_text(st.hud_dib.hdc, st.fonts.mono_lg, &primary, 14, 10, HUD_W - 56, 24, line_c, Align::Left);
            draw_text(st.hud_dib.hdc, st.fonts.mono, &l2, 14, 38, HUD_W - 28, 20, muted, Align::Left);
            draw_text(st.hud_dib.hdc, st.fonts.small, &l3, 14, 62, HUD_W - 28, 18, muted, Align::Left);
        } else if let Some(ref sp) = spacing_label {
            draw_text(st.hud_dib.hdc, st.fonts.mono_lg, "Target Lock / Gaps", 14, 10, HUD_W - 56, 24, line_c, Align::Left);
            draw_text(st.hud_dib.hdc, st.fonts.mono, sp, 14, 40, HUD_W - 28, 22, accent, Align::Left);
            draw_text(st.hud_dib.hdc, st.fonts.small, "Space toggle · Enter copy · Drag box", 14, 64, HUD_W - 28, 18, muted, Align::Left);
        } else {
            let pos = format!("x {}  y {}  ·  {} DPI", st.cursor.x - st.screen.x, st.cursor.y - st.screen.y, dpi);
            let sub = format!("{} · {} · {} guides · {}", if st.use_rem { "rem" } else { st.unit.label() }, mode_badge, st.guide_hwnds.len(), swatch.to_hex_lower());
            draw_text(st.hud_dib.hdc, st.fonts.mono_lg, &pos, 14, 10, HUD_W - 56, 24, line_c, Align::Left);
            draw_text(st.hud_dib.hdc, st.fonts.small, &sub, 14, 40, HUD_W - 28, 20, muted, Align::Left);
            draw_text(st.hud_dib.hdc, st.fonts.small, "Drag measure · Hold Ctrl freestyle · Space lock", 14, 63, HUD_W - 28, 18, muted, Align::Left);
        }

        draw_text(
            st.hud_dib.hdc,
            st.fonts.small,
            "S style · Space lock · M cmp · G guide · U unit · A 45°",
            10, HUD_H - 26, HUD_W - 20, 18, muted, Align::Center,
        );
        fix_alpha_opaque(st.hud_dib.bits, HUD_W, HUD_H);

        let mut hx = st.cursor.x + 22;
        let mut hy = st.cursor.y + 22;
        if hx + HUD_W > st.screen.right() { hx = st.cursor.x - HUD_W - 22; }
        if hy + HUD_H > st.screen.bottom() { hy = st.cursor.y - HUD_H - 22; }
        hx = hx.max(st.screen.x);
        hy = hy.max(st.screen.y);
        present_layered(st.hud_hwnd, hx, hy, HUD_W, HUD_H, st.hud_dib.hdc);
    }

    fn draw_styled_line(canvas: &mut Canvas, x0: f32, y0: f32, x1: f32, y1: f32, thick: f32, col: Rgb, style: LineStyle) {
        if style == LineStyle::Solid {
            canvas.draw_line_aa(x0, y0, x1, y1, thick, col, 0.96);
            return;
        }
        let dx = x1 - x0;
        let dy = y1 - y0;
        let len = (dx * dx + dy * dy).sqrt();
        if len < 1.0 { return; }
        let (dash, gap) = match style {
            LineStyle::Dashed => (thick * 6.0, thick * 4.5),
            LineStyle::Dotted => (1.5, thick * 3.8),
            LineStyle::Solid => (len, 0.0),
        };
        let mut d = 0.0_f32;
        while d < len {
            let d_end = (d + dash).min(len);
            let t0 = d / len;
            let t1 = d_end / len;
            if style == LineStyle::Dotted {
                canvas.fill_circle_aa(x0 + dx * t0, y0 + dy * t0, thick * 0.72, col, 0.95);
            } else {
                canvas.draw_line_aa(x0 + dx * t0, y0 + dy * t0, x0 + dx * t1, y0 + dy * t1, thick, col, 0.95);
            }
            d += dash + gap;
        }
    }

    fn present_layered(hwnd: HWND, x: i32, y: i32, w: i32, h: i32, hdc_src: windows::Win32::Graphics::Gdi::HDC) {
        let sdc = unsafe { GetDC(HWND::default()) };
        let dst = POINT { x, y };
        let sz = SIZE { cx: w, cy: h };
        let src = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            let _ = UpdateLayeredWindow(hwnd, sdc, Some(&dst), Some(&sz), hdc_src, Some(&src), COLORREF(0), Some(&blend), ULW_ALPHA);
            ReleaseDC(HWND::default(), sdc);
        }
    }

    unsafe extern "system" fn bg_wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        match msg {
            WM_SETCURSOR => {
                if let Ok(cur) = unsafe { LoadCursorW(HINSTANCE::default(), IDC_CROSS) } {
                    unsafe { let _ = SetCursor(cur); }
                }
                LRESULT(1)
            }
            WM_TIMER => {
                RULER_STATE.with(|s| {
                    if let Ok(mut g) = s.try_borrow_mut() && let Some(st) = g.as_mut() {
                        tick_and_render(st);
                    }
                });
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                let mut pt = POINT::default();
                unsafe { let _ = GetCursorPos(&mut pt); }
                let done = RULER_STATE.with(|s| {
                    if let Ok(mut g) = s.try_borrow_mut() && let Some(st) = g.as_mut() {
                        st.cursor = Point { x: pt.x, y: pt.y };
                        st.pulses.push(Pulse { x: pt.x, y: pt.y, age: 0.0 });
                        if st.start.is_none() {
                            // Always allow drag point-to-point measurement! Quick click (<4px) copies wrapped component on mouse-up.
                            st.start = Some(st.cursor);
                            st.dragging = true;
                            return false;
                        } else {
                            let dpi = dpi_at_point(st.cursor.x, st.cursor.y);
                            if let Some(m) = st.last_measure {
                                st.result = Some(RulerResult { summary: format_measure_copy(m, dpi, st.unit) });
                            }
                            st.finish_pt = Some(st.cursor);
                            return true;
                        }
                    }
                    false
                });
                if done {
                    unsafe { let _ = ReleaseCapture(); PostQuitMessage(0); }
                }
                LRESULT(0)
            }
            WM_LBUTTONUP => {
                let done = RULER_STATE.with(|s| {
                    if let Ok(mut g) = s.try_borrow_mut() && let Some(st) = g.as_mut() && st.dragging {
                        st.dragging = false;
                        if let Some(m) = st.last_measure && (m.width >= 4 || m.height >= 4) {
                            let dpi = dpi_at_point(st.cursor.x, st.cursor.y);
                            st.result = Some(RulerResult { summary: format_measure_copy(m, dpi, st.unit) });
                            st.finish_pt = Some(st.cursor);
                            return true;
                        }
                        // Quick single click on a wrapped component copies its exact bounds!
                        if st.spacing_mode && !ctrl_down() && let Some(ref cb) = st.cached_comp {
                            st.result = Some(RulerResult { summary: format!("{}×{} px", cb.width, cb.height) });
                            st.finish_pt = Some(st.cursor);
                            return true;
                        }
                    }
                    false
                });
                if done {
                    unsafe { let _ = ReleaseCapture(); PostQuitMessage(0); }
                }
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                let mut pt = POINT::default();
                unsafe { let _ = GetCursorPos(&mut pt); }
                RULER_STATE.with(|s| {
                    if let Ok(mut g) = s.try_borrow_mut() && let Some(st) = g.as_mut() {
                        st.cursor = Point { x: pt.x, y: pt.y };
                    }
                });
                LRESULT(0)
            }
            WM_RBUTTONDOWN => {
                let exit = RULER_STATE.with(|s| {
                    if let Ok(mut g) = s.try_borrow_mut() && let Some(st) = g.as_mut() {
                        if st.start.is_some() {
                            st.start = None;
                            st.dragging = false;
                            return false;
                        }
                        st.cancelled = true;
                        return true;
                    }
                    false
                });
                if exit { unsafe { let _ = ReleaseCapture(); PostQuitMessage(0); } }
                LRESULT(0)
            }
            WM_KEYDOWN | WM_KEYUP => {
                let vk = wparam.0 as u16;
                let mut exit = false;
                RULER_STATE.with(|s| {
                    if let Ok(mut g) = s.try_borrow_mut() && let Some(st) = g.as_mut() {
                        if msg == WM_KEYUP { return; }
                        match vk {
                            x if x == VK_ESCAPE.0 => { st.cancelled = true; exit = true; }
                            x if x == VK_RETURN.0 => {
                                if let Some(m) = st.last_measure {
                                    let dpi = dpi_at_point(st.cursor.x, st.cursor.y);
                                    st.result = Some(RulerResult { summary: format_measure_copy(m, dpi, st.unit) });
                                    st.finish_pt = Some(st.cursor);
                                } else if st.spacing_mode && let Some(ref f) = st.frame {
                                    let (l, r, u, d) = find_edges(f, st.cursor.x, st.cursor.y);
                                    st.result = Some(RulerResult { summary: format!("L:{l}px R:{r}px T:{u}px B:{d}px") });
                                    st.finish_pt = Some(st.cursor);
                                }
                                exit = true;
                            }
                            x if x == VK_SPACE.0 => {
                                st.spacing_mode = !st.spacing_mode;
                                if st.spacing_mode { st.start = None; }
                            }
                            x if x == b'S' as u16 => { st.line_style = st.line_style.cycle(); }
                            x if x == b'U' as u16 => {
                                if !st.use_rem && st.unit == Unit::Cm {
                                    st.use_rem = true;
                                } else if st.use_rem {
                                    st.use_rem = false;
                                    st.unit = Unit::Px;
                                } else {
                                    st.unit = st.unit.cycle();
                                }
                            }
                            x if x == b'A' as u16 => { st.angle_snap = !st.angle_snap; }
                            x if x == b'M' as u16 => {
                                if let Some(m) = st.last_measure {
                                    st.prev_measure = Some(m);
                                    st.start = None;
                                    st.dragging = false;
                                }
                            }
                            x if x == b'G' as u16 => {
                                if shift_down() {
                                    st.guide_orient = match st.guide_orient {
                                        GuideOrientation::Horizontal => GuideOrientation::Vertical,
                                        GuideOrientation::Vertical => GuideOrientation::Horizontal,
                                    };
                                }
                                let orient = st.guide_orient;
                                let pos = match orient {
                                    GuideOrientation::Horizontal => st.cursor.y,
                                    GuideOrientation::Vertical => st.cursor.x,
                                };
                                spawn_guide(st, orient, pos);
                            }
                            x if x == b'C' as u16 => { clear_guides(st); st.prev_measure = None; }
                            x if x == VK_LEFT.0 => { st.cursor.x = (st.cursor.x - 1).max(st.screen.x); unsafe { let _ = SetCursorPos(st.cursor.x, st.cursor.y); } }
                            x if x == VK_RIGHT.0 => { st.cursor.x = (st.cursor.x + 1).min(st.screen.right() - 1); unsafe { let _ = SetCursorPos(st.cursor.x, st.cursor.y); } }
                            x if x == VK_UP.0 => { st.cursor.y = (st.cursor.y - 1).max(st.screen.y); unsafe { let _ = SetCursorPos(st.cursor.x, st.cursor.y); } }
                            x if x == VK_DOWN.0 => { st.cursor.y = (st.cursor.y + 1).min(st.screen.bottom() - 1); unsafe { let _ = SetCursorPos(st.cursor.x, st.cursor.y); } }
                            _ => {}
                        }
                    }
                });
                if exit { unsafe { let _ = ReleaseCapture(); PostQuitMessage(0); } }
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
    let bg_cls: Vec<u16> = OVERLAY_CLS.encode_utf16().chain(std::iter::once(0)).collect();
    let hud_cls: Vec<u16> = HUD_CLS.encode_utf16().chain(std::iter::once(0)).collect();
    let line_cls: Vec<u16> = LINE_CLS.encode_utf16().chain(std::iter::once(0)).collect();
    let white_brush = unsafe { GetStockObject(WHITE_BRUSH) };
    let cross_cur = unsafe { LoadCursorW(HINSTANCE::default(), IDC_CROSS).unwrap_or_default() };
    unsafe {
        let _ = RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(bg_wndproc), hInstance: hinst.into(), lpszClassName: PCWSTR(bg_cls.as_ptr()), hCursor: cross_cur, ..Default::default() });
        let _ = RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(plain_wndproc), hInstance: hinst.into(), lpszClassName: PCWSTR(hud_cls.as_ptr()), ..Default::default() });
        let _ = RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(plain_wndproc), hInstance: hinst.into(), lpszClassName: PCWSTR(line_cls.as_ptr()), hbrBackground: HBRUSH(white_brush.0), ..Default::default() });
    }

    let bg_hwnd = unsafe { CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED, PCWSTR(bg_cls.as_ptr()), PCWSTR::null(), WS_POPUP, screen.x, screen.y, screen.width, screen.height, HWND::default(), None, hinst, None) }.ok()?;
    unsafe { let _ = SetLayeredWindowAttributes(bg_hwnd, COLORREF(0), 24, LWA_ALPHA); }

    let make_line = |x, y, w, h| unsafe {
        CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT, PCWSTR(line_cls.as_ptr()), PCWSTR::null(), WS_POPUP, x, y, w, h, HWND::default(), None, hinst, None)
    };
    let hline_l_hwnd = make_line(screen.x, pt.y, 1, 1).ok()?;
    let hline_r_hwnd = make_line(pt.x, pt.y, 1, 1).ok()?;
    let vline_t_hwnd = make_line(pt.x, screen.y, 1, 1).ok()?;
    let vline_b_hwnd = make_line(pt.x, pt.y, 1, 1).ok()?;

    let make_layered = |w, h| unsafe {
        CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT, PCWSTR(hud_cls.as_ptr()), PCWSTR::null(), WS_POPUP, 0, 0, w, h, HWND::default(), None, hinst, None)
    };
    let xtag_hwnd = make_layered(TAG_W, TAG_H).ok()?;
    let ytag_hwnd = make_layered(TAG_W, TAG_H).ok()?;
    let box_hwnd = make_layered(24, 24).ok()?;
    let pulse_hwnd = make_layered(84, 84).ok()?;
    let hud_hwnd = make_layered(HUD_W, HUD_H).ok()?;

    let st = RulerState {
        screen,
        frame,
        palette: palette.clone(),
        fonts: Fonts::new(&palette.font, palette.text_scale),
        unit: initial_unit,
        use_rem: false,
        angle_snap: angle_snap_default,
        spacing_mode: true,
        line_style: LineStyle::Solid,
        guide_orient: GuideOrientation::Horizontal,
        guide_hwnds: Vec::new(),
        hinst,
        line_cls,
        start: None,
        prev_measure: None,
        uia: crate::uia_probe::win::UiaProbe::new(),
        cached_comp: None,
        last_probe_pt: Point { x: i32::MIN, y: i32::MIN },
        cursor: Point { x: pt.x, y: pt.y },
        smooth_x: pt.x as f32,
        smooth_y: pt.y as f32,
        lock: LockBox { x: pt.x as f32 - 10.0, y: pt.y as f32 - 10.0, w: 20.0, h: 20.0, alpha: 0.0 },
        pulses: Vec::new(),
        dragging: false,
        last_measure: None,
        result: None,
        finish_pt: None,
        cancelled: false,
        last_tick: std::time::Instant::now(),
        hud_hwnd,
        hline_l_hwnd,
        hline_r_hwnd,
        vline_t_hwnd,
        vline_b_hwnd,
        xtag_hwnd,
        ytag_hwnd,
        box_hwnd,
        pulse_hwnd,
        hud_canvas: Canvas::new(HUD_W, HUD_H, Rgb::BLACK),
        hud_dib: CachedDib::default(),
        box_canvas: Canvas::transparent(24, 24),
        box_dib: CachedDib::default(),
        tag_canvas: Canvas::transparent(TAG_W, TAG_H),
        tag_dib: CachedDib::default(),
        pulse_canvas: Canvas::transparent(84, 84),
        pulse_dib: CachedDib::default(),
    };

    RULER_STATE.with(|s| *s.borrow_mut() = Some(st));
    RULER_STATE.with(|s| { if let Some(st) = s.borrow_mut().as_mut() { tick_and_render(st); } });

    unsafe {
        let _ = ShowWindow(bg_hwnd, SW_SHOW);
        let _ = SetFocus(bg_hwnd);
        let _ = ShowWindow(hline_l_hwnd, SW_SHOWNOACTIVATE);
        let _ = ShowWindow(hline_r_hwnd, SW_SHOWNOACTIVATE);
        let _ = ShowWindow(vline_t_hwnd, SW_SHOWNOACTIVATE);
        let _ = ShowWindow(vline_b_hwnd, SW_SHOWNOACTIVATE);
        let _ = ShowWindow(xtag_hwnd, SW_SHOWNOACTIVATE);
        let _ = ShowWindow(ytag_hwnd, SW_SHOWNOACTIVATE);
        let _ = ShowWindow(hud_hwnd, SW_SHOWNOACTIVATE);
        let _ = SetTimer(bg_hwnd, TIMER_ID, 12, None);
        SetCapture(bg_hwnd);
    }

    let mut msg = MSG::default();
    unsafe {
        loop {
            if PeekMessageW(&mut msg, HWND::default(), 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_QUIT { break; }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            } else {
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
        }
        let _ = KillTimer(bg_hwnd, TIMER_ID);
        let _ = ReleaseCapture();
    }

    let out = RULER_STATE.with(|s| {
        s.borrow_mut().take().map(|mut st| {
            clear_guides(&mut st);
            for h in [hud_hwnd, pulse_hwnd, box_hwnd, xtag_hwnd, ytag_hwnd, hline_l_hwnd, hline_r_hwnd, vline_t_hwnd, vline_b_hwnd, bg_hwnd] {
                unsafe { let _ = ShowWindow(h, SW_HIDE); let _ = DestroyWindow(h); }
            }
            if st.cancelled { (None, None) } else { (st.finish_pt, st.result) }
        })
    });

    if let Some((Some(fp), Some(res))) = out {
        let _ = crate::clipboard::write_text(&res.summary);
        crate::overlay_pick::play_finish_pulse(fp.x, fp.y, palette.accent);
        Some(res)
    } else if let Some((_, Some(res))) = out {
        let _ = crate::clipboard::write_text(&res.summary);
        Some(res)
    } else {
        None
    }
}

#[cfg(not(windows))]
pub fn run_ruler(_initial_unit: Unit, _angle_snap_default: bool, _palette: &Palette) -> Option<RulerResult> {
    None
}
