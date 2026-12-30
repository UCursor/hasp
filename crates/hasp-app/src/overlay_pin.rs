//! Minimal AI Element Pin overlay (`snag`-style UI feedback queue).
//!
//! Speed & accuracy architecture:
//! - True alpha-preserving `draw_text_glass` on layered windows (zero black box!)
//! - Background STA UIA worker thread (latest-wins channel): cursor, brackets,
//!   clicks, `Esc`, and bubble physics run at a silky 60fps with ZERO UI stall
//! - `ElementFromPoint` fast-path + smart outer-border visual fallback that
//!   skips tiny inner text/icon strokes so buttons wrap cleanly
//! - Physics white `CancelBubble` **hides the system cursor** while visible so
//!   your pointer literally morphs into the translucent white bubble
//! - Tiny `16px` circular `#1`/`#2` pin dots + compact bottom bar (`Copy` | `Cancel`)

use crate::look::Palette;
use crate::pin_core::PinDensity;

pub struct PinResult {
    pub count: usize,
    pub density: PinDensity,
}

#[cfg(windows)]
pub fn run_pin_picker(
    initial_density: PinDensity,
    save_crops: bool,
    palette: &Palette,
) -> Option<PinResult> {
    use crate::cancel_bubble::{BubbleEvent, CancelBubble};
    use crate::capture::{capture_virtual_screen, current_virtual_screen};
    use crate::clipboard::write_text;
    use crate::color_core::{Rgb, best_fg};
    use crate::pin_core::{
        PinBatch, PinItem, batch_file, clear_saved_pins, encode_uimap_from_bgra,
        format_agent_prompt, pins_dir, save_batch, write_crop_png_from_bgra,
    };
    use crate::raster::Canvas;
    use crate::shaders::apply_glass_sheen;
    use crate::text::win::{Align, CachedDib, Fonts, draw_text_glass};
    use crate::uia_probe::{InspectNode, win::UiaProbe};
    use std::cell::RefCell;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex, mpsc};
    use std::time::{Duration, Instant};
    use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
    use windows::Win32::Graphics::Gdi::{
        AC_SRC_ALPHA, AC_SRC_OVER, BLENDFUNCTION, GetDC, GetStockObject, HBRUSH, ReleaseDC,
        WHITE_BRUSH,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, GetKeyState, SetFocus, VK_BACK, VK_CONTROL, VK_ESCAPE, VK_RETURN, VK_TAB,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos,
        GetSystemMetrics, HCURSOR, IDC_CROSS, KillTimer, LWA_ALPHA, LoadCursorW, MSG, PeekMessageW,
        PM_REMOVE, RegisterClassW, SM_CXSCREEN, SM_CYSCREEN, SetCursor,
        SetForegroundWindow, SetLayeredWindowAttributes, SetTimer, ShowWindow, SW_HIDE, SW_SHOW,
        SW_SHOWNOACTIVATE, TranslateMessage, ULW_ALPHA, UpdateLayeredWindow, WNDCLASSW, WM_CHAR,
        WM_DESTROY, WM_KEYDOWN, WM_LBUTTONDOWN, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_QUIT,
        WM_RBUTTONDOWN, WM_SETCURSOR, WM_TIMER, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
        WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
    };
    use windows::core::PCWSTR;

    let frame = capture_virtual_screen().ok();
    let screen = frame.as_ref().map(|f| f.screen).or_else(current_virtual_screen)?;
    let mut pt = POINT::default();
    unsafe { let _ = GetCursorPos(&mut pt); }

    const BG_CLS: &str = "HaspPinBg";
    const LAYER_CLS: &str = "HaspPinLayer";
    const TIMER_ID: usize = 71;
    const HUD_W: i32 = 436;
    const HUD_H: i32 = 40;
    const BADGE_SZ: i32 = 16;
    const BUBBLE_SZ: i32 = 72;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn ctrl_down() -> bool {
        unsafe {
            (GetAsyncKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0
                || (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0
        }
    }

    fn col_diff(a: Rgb, b: Rgb) -> i32 {
        (a.r as i32 - b.r as i32).abs()
            + (a.g as i32 - b.g as i32).abs()
            + (a.b as i32 - b.b as i32).abs()
    }

    /// Multi-ray smart border finder that bridges across text/icon glyphs inside
    /// a button (no more half-button wraps!) using a consensus background vote
    /// and 5 parallel rays per direction.
    fn visual_box_at(f: &crate::capture::Frame, x: i32, y: i32) -> Option<InspectNode> {
        // Sample a wide ring around the cursor to lock onto the real button fill, not text.
        let mut bins: Vec<(Rgb, usize)> = Vec::new();
        for oy in [-12i32, -6, 0, 6, 12] {
            for ox in [-22i32, -12, -4, 4, 12, 22] {
                let c = f.sample(x + ox, y + oy);
                if let Some(slot) = bins.iter_mut().find(|(b, _)| col_diff(*b, c) <= 12) {
                    slot.1 += 1;
                } else if bins.len() < 24 {
                    bins.push((c, 1));
                }
            }
        }
        bins.sort_by(|a, b| b.1.cmp(&a.1));
        let base = bins.first().map(|b| b.0).unwrap_or_else(|| f.sample(x, y));

        let thresh = 22;
        let max_x = 380;
        let max_y = 180;
        // Bridge over glyphs/icons: only stop when we stay OUTSIDE the base fill for >=14px
        // OR hit a sharp boundary >=4px thick away from the cursor center.
        let scan_ray = |sx: i32, sy: i32, dx: i32, dy: i32, limit: i32| -> i32 {
            let mut d = 1;
            let mut out_run = 0;
            let mut last_in = 0;
            while d < limit {
                let nx = sx + dx * d;
                let ny = sy + dy * d;
                if nx < f.screen.x || ny < f.screen.y || nx >= f.screen.right() || ny >= f.screen.bottom() {
                    return last_in.max(1);
                }
                if col_diff(base, f.sample(nx, ny)) <= thresh {
                    last_in = d;
                    out_run = 0;
                } else {
                    out_run += 1;
                    // Real button edge vs thin letter/icon stroke: letters return to button fill quickly.
                    let bridge = if dx != 0 { 22 } else { 14 };
                    if out_run >= bridge {
                        return last_in.max(1);
                    }
                }
                d += 1;
            }
            last_in.max(1)
        };

        let mut ls = [
            scan_ray(x, y - 6, -1, 0, max_x),
            scan_ray(x, y - 3, -1, 0, max_x),
            scan_ray(x, y, -1, 0, max_x),
            scan_ray(x, y + 3, -1, 0, max_x),
            scan_ray(x, y + 6, -1, 0, max_x),
        ];
        let mut rs = [
            scan_ray(x, y - 6, 1, 0, max_x),
            scan_ray(x, y - 3, 1, 0, max_x),
            scan_ray(x, y, 1, 0, max_x),
            scan_ray(x, y + 3, 1, 0, max_x),
            scan_ray(x, y + 6, 1, 0, max_x),
        ];
        let mut us = [
            scan_ray(x - 12, y, 0, -1, max_y),
            scan_ray(x - 6, y, 0, -1, max_y),
            scan_ray(x, y, 0, -1, max_y),
            scan_ray(x + 6, y, 0, -1, max_y),
            scan_ray(x + 12, y, 0, -1, max_y),
        ];
        let mut ds = [
            scan_ray(x - 12, y, 0, 1, max_y),
            scan_ray(x - 6, y, 0, 1, max_y),
            scan_ray(x, y, 0, 1, max_y),
            scan_ray(x + 6, y, 0, 1, max_y),
            scan_ray(x + 12, y, 0, 1, max_y),
        ];
        ls.sort_unstable();
        rs.sort_unstable();
        us.sort_unstable();
        ds.sort_unstable();
        // Use upper-median (index 3 of 5) so rounded corners & centered icons don't clip the edge!
        let l = ls[3];
        let r = rs[3];
        let u = us[3];
        let d = ds[3];
        let w = l + r;
        let h = u + d;
        if (18..=560).contains(&w) && (16..=220).contains(&h) {
            Some(InspectNode {
                x: x - l,
                y: y - u,
                width: w,
                height: h,
                app_name: String::new(),
                control_type: "element".into(),
                class_name: String::new(),
                automation_id: String::new(),
                name: String::new(),
            })
        } else {
            None
        }
    }

    fn is_tight_enough(n: &InspectNode, screen: crate::capture::VirtualScreen) -> bool {
        let area = (n.width as i64) * (n.height as i64);
        let screen_area = ((screen.width as i64) * (screen.height as i64)).max(1);
        n.width >= 10 && n.height >= 10 && area * 100 <= screen_area * 55
    }

    fn present_layered(hwnd: HWND, x: i32, y: i32, w: i32, h: i32, hdc_src: windows::Win32::Graphics::Gdi::HDC) {
        let sdc = unsafe { GetDC(HWND::default()) };
        let dst = POINT { x, y };
        let sz = SIZE { cx: w, cy: h };
        let src = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        unsafe {
            let _ = UpdateLayeredWindow(
                hwnd, sdc, Some(&dst), Some(&sz), hdc_src, Some(&src), COLORREF(0), Some(&blend), ULW_ALPHA,
            );
            ReleaseDC(HWND::default(), sdc);
        }
    }

    // Background latest-wins STA UIA worker so probing NEVER stalls the overlay!
    struct ProbeReq {
        sx: i32,
        sy: i32,
        max_w: i32,
        max_h: i32,
        skip: Vec<isize>,
    }
    struct ProbeResp {
        sx: i32,
        sy: i32,
        chain: Vec<InspectNode>,
    }

    let uia_req: Arc<Mutex<Option<ProbeReq>>> = Arc::new(Mutex::new(None));
    let uia_stop = Arc::new(AtomicBool::new(false));
    let (resp_tx, resp_rx) = mpsc::channel::<ProbeResp>();
    let uia_thread = {
        let req_slot = Arc::clone(&uia_req);
        let stop = Arc::clone(&uia_stop);
        std::thread::spawn(move || {
            let mut probe = UiaProbe::new();
            while !stop.load(Ordering::Relaxed) {
                let maybe = req_slot.lock().ok().and_then(|mut g| g.take());
                if let Some(req) = maybe {
                    if let Some(ref mut u) = probe {
                        let chain = u.probe_chain(req.sx, req.sy, req.max_w, req.max_h, &req.skip);
                        let _ = resp_tx.send(ProbeResp { sx: req.sx, sy: req.sy, chain });
                    }
                } else {
                    std::thread::sleep(Duration::from_millis(12));
                }
            }
        })
    };

    struct LockAnim {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        alpha: f32,
    }

    struct PinState {
        hinst: HINSTANCE,
        layer_cls: Vec<u16>,
        bg_hwnd: HWND,
        box_hwnd: HWND,
        hud_hwnd: HWND,
        bubble_hwnd: HWND,
        pulse_hwnd: HWND,
        badge_hwnds: Vec<HWND>,
        hud_rect: (i32, i32, i32, i32),
        screen: crate::capture::VirtualScreen,
        frame: Option<crate::capture::Frame>,
        palette: Palette,
        fonts: Fonts,
        cursor: POINT,
        last_req_pt: POINT,
        last_req_at: Instant,
        uia_req: Arc<Mutex<Option<ProbeReq>>>,
        resp_rx: mpsc::Receiver<ProbeResp>,
        chain: Vec<InspectNode>,
        visual_node: Option<InspectNode>,
        depth_idx: usize,
        lock: LockAnim,
        cursor_hidden: bool,
        box_canvas: Canvas,
        box_dib: CachedDib,
        hud_canvas: Canvas,
        hud_dib: CachedDib,
        badge_canvas: Canvas,
        badge_dib: CachedDib,
        bubble_canvas: Canvas,
        bubble_dib: CachedDib,
        pulse_canvas: Canvas,
        pulse_dib: CachedDib,
        mask_dib: CachedDib,
        pulse_pt: Option<POINT>,
        pulse_age: f32,
        bubble: CancelBubble,
        pins: Vec<PinItem>,
        editing_note: bool,
        note_buf: String,
        density: PinDensity,
        save_crops: bool,
        last_tick: Instant,
        finished: bool,
        result: Option<PinResult>,
        dirty_hud: bool,
    }

    thread_local! {
        static PIN_STATE: RefCell<Option<PinState>> = const { RefCell::new(None) };
    }

    fn sync_cursor_visibility(st: &mut PinState) {
        let want_hidden = st.bubble.visible && st.bubble.alpha > 0.12;
        if want_hidden != st.cursor_hidden {
            st.cursor_hidden = want_hidden;
            unsafe {
                if want_hidden {
                    SetCursor(HCURSOR::default());
                } else if let Ok(c) = LoadCursorW(HINSTANCE::default(), IDC_CROSS) {
                    SetCursor(c);
                }
            }
        }
    }

    fn hud_origin() -> (i32, i32) {
        let sw = unsafe { GetSystemMetrics(SM_CXSCREEN) };
        let sh = unsafe { GetSystemMetrics(SM_CYSCREEN) };
        ((sw - HUD_W) / 2, (sh - HUD_H - 22).max(16))
    }

    fn queue_uia_probe(st: &mut PinState) {
        let now = Instant::now();
        let moved = (st.cursor.x - st.last_req_pt.x).abs() >= 4
            || (st.cursor.y - st.last_req_pt.y).abs() >= 4;
        if !moved || now.duration_since(st.last_req_at) < Duration::from_millis(35) {
            return;
        }
        st.last_req_pt = st.cursor;
        st.last_req_at = now;
        let mut skip: Vec<isize> = Vec::with_capacity(5 + st.badge_hwnds.len());
        skip.push(st.bg_hwnd.0 as isize);
        skip.push(st.box_hwnd.0 as isize);
        skip.push(st.hud_hwnd.0 as isize);
        skip.push(st.bubble_hwnd.0 as isize);
        skip.push(st.pulse_hwnd.0 as isize);
        for bh in &st.badge_hwnds {
            skip.push(bh.0 as isize);
        }
        if let Ok(mut g) = st.uia_req.try_lock() {
            *g = Some(ProbeReq {
                sx: st.cursor.x,
                sy: st.cursor.y,
                max_w: st.screen.width,
                max_h: st.screen.height,
                skip,
            });
        }
    }

    fn drain_uia_responses(st: &mut PinState) {
        let mut latest: Option<ProbeResp> = None;
        while let Ok(r) = st.resp_rx.try_recv() {
            latest = Some(r);
        }
        let Some(resp) = latest else { return; };
        // Ignore stale results if cursor has moved far away since request.
        if (resp.sx - st.cursor.x).abs() > 40 || (resp.sy - st.cursor.y).abs() > 40 {
            return;
        }
        let filtered: Vec<InspectNode> = resp
            .chain
            .into_iter()
            .filter(|n| is_tight_enough(n, st.screen))
            .collect();
        if !filtered.is_empty() {
            if let Some(ref vb) = st.visual_node {
                let va = (vb.width as i64) * (vb.height as i64);
                let ua = (filtered[0].width as i64) * (filtered[0].height as i64);
                if va * 10 < ua * 6 {
                    let mut merged = Vec::with_capacity(filtered.len() + 1);
                    let mut v = vb.clone();
                    v.app_name = filtered[0].app_name.clone();
                    merged.push(v);
                    merged.extend(filtered);
                    st.chain = merged;
                    st.depth_idx = 0;
                    return;
                }
            }
            st.chain = filtered;
            st.depth_idx = 0;
        }
    }

    fn update_visual_instant(st: &mut PinState) {
        if let Some(ref f) = st.frame {
            st.visual_node = visual_box_at(f, st.cursor.x, st.cursor.y);
            // Immediately show visual box before async UIA finishes so hovering feels 0ms!
            if let Some(ref v) = st.visual_node {
                st.chain = vec![v.clone()];
                st.depth_idx = 0;
            }
        }
    }

    fn spawn_badge(st: &mut PinState, pin: &PinItem) {
        let bx = (pin.x - 4).max(st.screen.x);
        let by = (pin.y - 4).max(st.screen.y);
        let Ok(hwnd) = (unsafe {
            CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
                PCWSTR(st.layer_cls.as_ptr()),
                PCWSTR::null(),
                WS_POPUP,
                bx, by, BADGE_SZ, BADGE_SZ,
                HWND::default(), None, st.hinst, None,
            )
        }) else {
            return;
        };
        st.badge_canvas.resize_if_needed(BADGE_SZ, BADGE_SZ);
        st.badge_canvas.clear_transparent();
        let accent = st.palette.accent;
        st.badge_canvas.fill_circle_aa(BADGE_SZ as f32 * 0.5, BADGE_SZ as f32 * 0.5, BADGE_SZ as f32 * 0.48, accent, 0.96);
        st.badge_canvas.premultiply_alpha();
        st.badge_dib.ensure(BADGE_SZ, BADGE_SZ);
        st.badge_dib.copy_from_slice(st.badge_canvas.pixels());
        draw_text_glass(
            st.badge_dib.bits, BADGE_SZ, BADGE_SZ, &mut st.mask_dib,
            st.fonts.small, &pin.index.to_string(),
            0, 0, BADGE_SZ, BADGE_SZ, best_fg(accent), Align::Center,
        );
        present_layered(hwnd, bx, by, BADGE_SZ, BADGE_SZ, st.badge_dib.hdc);
        unsafe { let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE); }
        st.badge_hwnds.push(hwnd);
    }

    fn undo_last_pin(st: &mut PinState) {
        if st.pins.pop().is_some() {
            if let Some(h) = st.badge_hwnds.pop() {
                unsafe { let _ = DestroyWindow(h); }
            }
            st.editing_note = false;
            st.note_buf.clear();
            st.dirty_hud = true;
        }
    }

    fn commit_note(st: &mut PinState) {
        if st.editing_note {
            if let Some(last) = st.pins.last_mut() {
                last.note = st.note_buf.trim().to_string();
            }
            st.editing_note = false;
            st.note_buf.clear();
            st.dirty_hud = true;
        }
    }

    fn cancel_exit(st: &mut PinState) {
        st.result = None;
        st.finished = true;
    }

    fn finish_and_copy(st: &mut PinState) {
        commit_note(st);
        let count = st.pins.len();
        if count > 0 {
            let batch = PinBatch { pins: st.pins.clone() };
            if let Some(bf) = batch_file() {
                let _ = save_batch(&bf, &batch);
            }
            let prompt = format_agent_prompt(&batch, st.density);
            if !prompt.is_empty() {
                let _ = write_text(&prompt);
            }
            st.result = Some(PinResult { count, density: st.density });
        }
        st.finished = true;
    }

    fn add_pin(st: &mut PinState) {
        commit_note(st);
        let Some(node) = st.chain.get(st.depth_idx).cloned().or_else(|| st.visual_node.clone()) else {
            return;
        };
        if !is_tight_enough(&node, st.screen) {
            return;
        }
        // Prevent duplicate pins when clicking the same element again.
        let already_pinned = st.pins.iter().any(|p| {
            (p.x - node.x).abs() <= 4
                && (p.y - node.y).abs() <= 4
                && (p.width - node.width).abs() <= 4
                && (p.height - node.height).abs() <= 4
        });
        if already_pinned {
            st.pulse_pt = Some(st.cursor);
            st.pulse_age = 0.0;
            return;
        }
        let index = st.pins.len() + 1;
        let screenshot_path = if st.save_crops {
            if let (Some(f), Some(dir)) = (&st.frame, pins_dir()) {
                let path = dir.join(format!("pin_{index}.png"));
                write_crop_png_from_bgra(
                    &path, &f.bytes, f.screen.width, f.screen.height,
                    f.screen.x, f.screen.y, node.x, node.y, node.width, node.height, 10,
                )
                .ok()
                .map(|p| p.to_string_lossy().to_string())
            } else {
                None
            }
        } else {
            None
        };

        let mut stack: Vec<String> = st
            .chain
            .iter()
            .skip(st.depth_idx)
            .take(4)
            .map(|n| n.stack_label())
            .collect();
        stack.reverse();

        let visual_map = st.frame.as_ref().and_then(|f| {
            let vm = encode_uimap_from_bgra(
                &f.bytes, f.screen.width, f.screen.height,
                f.screen.x, f.screen.y, node.x, node.y, node.width, node.height,
            )?;
            if st.save_crops && let Some(dir) = pins_dir() {
                let _ = std::fs::create_dir_all(&dir);
                let _ = std::fs::write(dir.join(format!("pin_{index}.uimap")), &vm);
            }
            Some(vm)
        });

        let item = PinItem {
            index,
            note: String::new(),
            app_name: node.app_name,
            control_type: node.control_type,
            class_name: node.class_name,
            automation_id: node.automation_id,
            name: node.name,
            stack,
            x: node.x,
            y: node.y,
            width: node.width,
            height: node.height,
            screenshot_path,
            visual_map,
        };
        spawn_badge(st, &item);
        st.pins.push(item);
        st.pulse_pt = Some(st.cursor);
        st.pulse_age = 0.0;
        st.dirty_hud = true;
    }

    fn handle_hud_click(st: &mut PinState, sx: i32, sy: i32) -> bool {
        let (hx, hy, hw, hh) = st.hud_rect;
        if sx < hx || sx >= hx + hw || sy < hy || sy >= hy + hh {
            return false;
        }
        let lx = sx - hx;
        if lx >= hw - 64 && lx < hw - 8 {
            cancel_exit(st);
            return true;
        }
        if lx >= hw - 124 && lx < hw - 70 && !st.pins.is_empty() {
            finish_and_copy(st);
            return true;
        }
        if lx >= hw - 182 && lx < hw - 130 {
            st.density = st.density.toggle();
            st.dirty_hud = true;
            return true;
        }
        true
    }

    fn render_hud(st: &mut PinState) {
        let (hx, hy) = hud_origin();
        st.hud_rect = (hx, hy, HUD_W, HUD_H);
        let p = &st.palette;
        let bg = if p.is_dark { Rgb::new(16, 16, 20) } else { p.card };
        let border = if p.is_dark { Rgb::new(58, 58, 68) } else { p.border };
        let muted = if p.is_dark { Rgb::new(162, 162, 172) } else { p.text_secondary };
        let btn_bg = if p.is_dark { Rgb::new(34, 34, 42) } else { p.card_alt };

        st.hud_canvas.resize_if_needed(HUD_W, HUD_H);
        st.hud_canvas.clear_transparent();
        st.hud_canvas.fill_squircle_alpha(
            0, 0, HUD_W, HUD_H, 12.0, bg, 0.88,
            Some((if st.editing_note { p.accent } else { border }, 1.0)),
        );
        if p.is_dark {
            apply_glass_sheen(&mut st.hud_canvas, 0, 0, HUD_W, HUD_H / 2, true, 0.14);
        }

        st.hud_canvas.fill_squircle_alpha(HUD_W - 182, 8, 52, 24, 6.0, btn_bg, 0.96, Some((border, 0.7)));
        let copy_col = if st.pins.is_empty() { btn_bg } else { p.accent };
        st.hud_canvas.fill_squircle_alpha(HUD_W - 124, 8, 54, 24, 6.0, copy_col, 0.96, None);
        st.hud_canvas.fill_squircle_alpha(HUD_W - 64, 8, 56, 24, 6.0, btn_bg, 0.96, Some((border, 0.7)));
        st.hud_canvas.premultiply_alpha();

        st.hud_dib.ensure(HUD_W, HUD_H);
        st.hud_dib.copy_from_slice(st.hud_canvas.pixels());

        let left_txt = if st.editing_note {
            let id = st.pins.len();
            if st.note_buf.is_empty() {
                format!("Note #{id}: type & Enter")
            } else {
                format!("#{id}: {}|", st.note_buf)
            }
        } else {
            match st.pins.len() {
                0 => "Click element · Esc exit".to_string(),
                1 => "1 pin · N note · Enter copy".to_string(),
                n => format!("{n} pins · N note · Enter copy"),
            }
        };
        let left_col = if st.editing_note && !st.note_buf.is_empty() { p.text } else { muted };
        draw_text_glass(st.hud_dib.bits, HUD_W, HUD_H, &mut st.mask_dib, st.fonts.small, &left_txt, 14, 0, HUD_W - 204, HUD_H, left_col, Align::Left);
        draw_text_glass(st.hud_dib.bits, HUD_W, HUD_H, &mut st.mask_dib, st.fonts.small, st.density.label(), HUD_W - 182, 8, 52, 24, p.text, Align::Center);
        draw_text_glass(st.hud_dib.bits, HUD_W, HUD_H, &mut st.mask_dib, st.fonts.small, "Copy", HUD_W - 124, 8, 54, 24, if st.pins.is_empty() { muted } else { best_fg(p.accent) }, Align::Center);
        draw_text_glass(st.hud_dib.bits, HUD_W, HUD_H, &mut st.mask_dib, st.fonts.small, "Cancel", HUD_W - 64, 8, 56, 24, p.text_secondary, Align::Center);
        present_layered(st.hud_hwnd, hx, hy, HUD_W, HUD_H, st.hud_dib.hdc);
        unsafe { let _ = ShowWindow(st.hud_hwnd, SW_SHOWNOACTIVATE); }
        st.dirty_hud = false;
    }

    fn render_bubble(st: &mut PinState) {
        if st.bubble.alpha <= 0.015 {
            unsafe { let _ = ShowWindow(st.bubble_hwnd, SW_HIDE); }
            return;
        }
        let a = st.bubble.alpha.clamp(0.0, 1.0);
        let cx = BUBBLE_SZ as f32 * 0.5;
        let cy = BUBBLE_SZ as f32 * 0.5;
        let (sx, sy) = st.bubble.squash();
        let r = CancelBubble::BASE_RADIUS * st.bubble.scale * ((sx + sy) * 0.5);

        st.bubble_canvas.resize_if_needed(BUBBLE_SZ, BUBBLE_SZ);
        st.bubble_canvas.clear_transparent();
        st.bubble_canvas.fill_circle_aa(cx, cy, r, Rgb::WHITE, 0.28 * a);
        st.bubble_canvas.stroke_circle_aa(cx, cy, r, 2.0, Rgb::WHITE, 0.90 * a);
        let rem = st.bubble.progress_remaining();
        let inner_r = (r - 4.5).max(3.0) * (0.4 + 0.6 * rem);
        if rem > 0.02 {
            st.bubble_canvas.stroke_circle_aa(cx, cy, inner_r, 1.4, Rgb::WHITE, 0.60 * a * rem);
        }
        let arm = (r * 0.28).max(3.0);
        st.bubble_canvas.draw_line_aa(cx - arm, cy - arm, cx + arm, cy + arm, 1.9, Rgb::WHITE, 0.96 * a);
        st.bubble_canvas.draw_line_aa(cx + arm, cy - arm, cx - arm, cy + arm, 1.9, Rgb::WHITE, 0.96 * a);
        st.bubble_canvas.premultiply_alpha();

        st.bubble_dib.ensure(BUBBLE_SZ, BUBBLE_SZ);
        st.bubble_dib.copy_from_slice(st.bubble_canvas.pixels());
        let bx = st.bubble.x.round() as i32 - BUBBLE_SZ / 2;
        let by = st.bubble.y.round() as i32 - BUBBLE_SZ / 2;
        present_layered(st.bubble_hwnd, bx, by, BUBBLE_SZ, BUBBLE_SZ, st.bubble_dib.hdc);
        unsafe { let _ = ShowWindow(st.bubble_hwnd, SW_SHOWNOACTIVATE); }
    }

    fn tick_and_render(st: &mut PinState) {
        let now = Instant::now();
        let dt = (now - st.last_tick).as_secs_f32().clamp(0.001, 0.05);
        st.last_tick = now;

        // Non-blocking drain of latest async UIA result + queue next request.
        drain_uia_responses(st);
        queue_uia_probe(st);

        let bev = st.bubble.tick(dt, st.cursor.x as f32, st.cursor.y as f32, st.pins.len(), st.editing_note);
        if bev == BubbleEvent::CancelNow {
            cancel_exit(st);
            return;
        }
        sync_cursor_visibility(st);
        render_bubble(st);

        let active_node = st.chain.get(st.depth_idx);
        let lock_k = 1.0 - (-dt / 0.045).exp();
        if let Some(node) = active_node {
            st.lock.x += (node.x as f32 - st.lock.x) * lock_k;
            st.lock.y += (node.y as f32 - st.lock.y) * lock_k;
            st.lock.w += (node.width as f32 - st.lock.w) * lock_k;
            st.lock.h += (node.height as f32 - st.lock.h) * lock_k;
            st.lock.alpha += (1.0 - st.lock.alpha) * lock_k;
        } else {
            st.lock.alpha += (0.0 - st.lock.alpha) * (1.0 - (-dt / 0.07).exp());
            if st.lock.alpha < 0.01 { st.lock.alpha = 0.0; }
        }

        // Alpha-preserving corner brackets + tiny label pill (ZERO black background!).
        if st.lock.alpha > 0.02 && st.bubble.alpha < 0.25 {
            let bx = st.lock.x.floor() as i32 - 3;
            let by = st.lock.y.floor() as i32 - 3;
            let bw = (st.lock.w.ceil() as i32 + 6).clamp(24, 1600);
            let bh = (st.lock.h.ceil() as i32 + 30).clamp(44, 1000);
            st.box_canvas.resize_if_needed(bw, bh);
            st.box_canvas.clear_transparent();

            let rx = 3.0f32;
            let ry = 3.0f32;
            let rw = st.lock.w.max(8.0);
            let rh = st.lock.h.max(8.0);
            let accent = st.palette.accent;
            st.box_canvas.fill_squircle_alpha(
                rx.round() as i32, ry.round() as i32, rw.round() as i32, rh.round() as i32,
                6.0, accent, 0.06 * st.lock.alpha, None,
            );
            st.box_canvas.draw_brackets_aa(rx, ry, rw, rh, 1.8, accent, 0.94 * st.lock.alpha);

            let label_text = active_node.and_then(|n| {
                let s = if !n.name.trim().is_empty() {
                    let t: String = n.name.trim().chars().take(18).collect();
                    if st.depth_idx > 0 { format!("{t} ↑{}", st.depth_idx) } else { t }
                } else if !n.control_type.trim().is_empty() {
                    if st.depth_idx > 0 { format!("{} ↑{}", n.control_type.trim(), st.depth_idx) } else { n.control_type.trim().to_string() }
                } else {
                    return None;
                };
                Some(s)
            });

            let pill_h = 18i32;
            let pill_x = 3i32;
            let pill_y = (ry + rh + 4.0).round() as i32;
            let pill_w = label_text
                .as_deref()
                .map(|t| (t.chars().count() as i32 * 6 + 14).clamp(42, (bw - 6).max(42)))
                .unwrap_or(0);
            if label_text.is_some() {
                st.box_canvas.fill_squircle_alpha(pill_x, pill_y, pill_w, pill_h, 5.0, accent, 0.92 * st.lock.alpha, None);
            }
            st.box_canvas.premultiply_alpha();
            st.box_dib.ensure(bw, bh);
            st.box_dib.copy_from_slice(st.box_canvas.pixels());
            if let Some(ref lbl) = label_text {
                draw_text_glass(
                    st.box_dib.bits, bw, bh, &mut st.mask_dib,
                    st.fonts.small, lbl, pill_x, pill_y, pill_w, pill_h,
                    best_fg(accent), Align::Center,
                );
            }
            present_layered(st.box_hwnd, bx, by, bw, bh, st.box_dib.hdc);
            unsafe { let _ = ShowWindow(st.box_hwnd, SW_SHOWNOACTIVATE); }
        } else {
            unsafe { let _ = ShowWindow(st.box_hwnd, SW_HIDE); }
        }

        if let Some(ppt) = st.pulse_pt {
            st.pulse_age += dt;
            if st.pulse_age >= 0.30 {
                st.pulse_pt = None;
                unsafe { let _ = ShowWindow(st.pulse_hwnd, SW_HIDE); }
            } else {
                let ps = 72i32;
                let t = (st.pulse_age / 0.30).clamp(0.0, 1.0);
                st.pulse_canvas.resize_if_needed(ps, ps);
                st.pulse_canvas.clear_transparent();
                st.pulse_canvas.draw_pulse_ring(ps as f32 * 0.5, ps as f32 * 0.5, t, 1.8, st.palette.accent, 0.9);
                st.pulse_canvas.premultiply_alpha();
                st.pulse_dib.ensure(ps, ps);
                st.pulse_dib.copy_from_slice(st.pulse_canvas.pixels());
                present_layered(st.pulse_hwnd, ppt.x - ps / 2, ppt.y - ps / 2, ps, ps, st.pulse_dib.hdc);
                unsafe { let _ = ShowWindow(st.pulse_hwnd, SW_SHOWNOACTIVATE); }
            }
        }

        if st.dirty_hud {
            render_hud(st);
        }
    }

    unsafe extern "system" fn layer_wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }

    unsafe extern "system" fn bg_wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        match msg {
            WM_SETCURSOR => {
                let hide = PIN_STATE.with(|s| {
                    s.try_borrow().ok().and_then(|g| g.as_ref().map(|st| st.cursor_hidden)).unwrap_or(false)
                });
                unsafe {
                    if hide {
                        SetCursor(HCURSOR::default());
                    } else if let Ok(c) = LoadCursorW(HINSTANCE::default(), IDC_CROSS) {
                        SetCursor(c);
                    }
                }
                LRESULT(1)
            }
            WM_MOUSEMOVE => {
                PIN_STATE.with(|s| {
                    if let Ok(mut g) = s.try_borrow_mut() && let Some(st) = g.as_mut() {
                        let mut p = POINT::default();
                        unsafe { let _ = GetCursorPos(&mut p); }
                        if (p.x - st.cursor.x).abs() >= 2 || (p.y - st.cursor.y).abs() >= 2 {
                            st.cursor = p;
                            update_visual_instant(st);
                        }
                    }
                });
                LRESULT(0)
            }
            WM_MOUSEWHEEL => {
                let delta = ((wparam.0 >> 16) as i16) as i32;
                PIN_STATE.with(|s| {
                    if let Ok(mut g) = s.try_borrow_mut() && let Some(st) = g.as_mut() {
                        if !st.chain.is_empty() {
                            if delta > 0 && st.depth_idx + 1 < st.chain.len() {
                                st.depth_idx += 1;
                            } else if delta < 0 && st.depth_idx > 0 {
                                st.depth_idx -= 1;
                            }
                        }
                    }
                });
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                PIN_STATE.with(|s| {
                    if let Ok(mut g) = s.try_borrow_mut() && let Some(st) = g.as_mut() {
                        let mut p = POINT::default();
                        unsafe { let _ = GetCursorPos(&mut p); }
                        st.cursor = p;
                        if handle_hud_click(st, p.x, p.y) {
                            return;
                        }
                        if st.bubble.on_click() == BubbleEvent::CancelNow {
                            cancel_exit(st);
                            return;
                        }
                        add_pin(st);
                    }
                });
                LRESULT(0)
            }
            WM_RBUTTONDOWN => {
                PIN_STATE.with(|s| {
                    if let Ok(mut g) = s.try_borrow_mut() && let Some(st) = g.as_mut() {
                        if st.editing_note {
                            st.editing_note = false;
                            st.note_buf.clear();
                            st.dirty_hud = true;
                        } else if !st.pins.is_empty() {
                            undo_last_pin(st);
                        } else {
                            cancel_exit(st);
                        }
                    }
                });
                LRESULT(0)
            }
            WM_CHAR => {
                PIN_STATE.with(|s| {
                    if let Ok(mut g) = s.try_borrow_mut() && let Some(st) = g.as_mut() {
                        if st.editing_note && !ctrl_down() {
                            if let Some(ch) = char::from_u32(wparam.0 as u32) {
                                if !ch.is_control() && st.note_buf.chars().count() < 80 {
                                    st.note_buf.push(ch);
                                    st.dirty_hud = true;
                                }
                            }
                        }
                    }
                });
                LRESULT(0)
            }
            WM_KEYDOWN => {
                let vk = wparam.0 as u16;
                let ctrl = ctrl_down();
                PIN_STATE.with(|s| {
                    if let Ok(mut g) = s.try_borrow_mut() && let Some(st) = g.as_mut() {
                        if vk == VK_ESCAPE.0 {
                            cancel_exit(st);
                        } else if vk == VK_RETURN.0 {
                            if st.editing_note {
                                commit_note(st);
                            } else if !st.pins.is_empty() {
                                finish_and_copy(st);
                            } else {
                                cancel_exit(st);
                            }
                        } else if !st.editing_note && vk == b'N' as u16 && !st.pins.is_empty() {
                            st.editing_note = true;
                            st.note_buf = st.pins.last().map(|p| p.note.clone()).unwrap_or_default();
                            st.dirty_hud = true;
                        } else if vk == VK_TAB.0 {
                            st.density = st.density.toggle();
                            st.dirty_hud = true;
                        } else if vk == VK_BACK.0 {
                            if st.editing_note {
                                st.note_buf.pop();
                                st.dirty_hud = true;
                            } else {
                                undo_last_pin(st);
                            }
                        } else if ctrl && vk == b'C' as u16 {
                            finish_and_copy(st);
                        } else if ctrl && vk == b'Z' as u16 {
                            undo_last_pin(st);
                        }
                    }
                });
                LRESULT(0)
            }
            WM_TIMER => {
                if wparam.0 == TIMER_ID {
                    PIN_STATE.with(|s| {
                        if let Ok(mut g) = s.try_borrow_mut() && let Some(st) = g.as_mut() {
                            if !st.finished {
                                tick_and_render(st);
                            }
                        }
                    });
                }
                LRESULT(0)
            }
            WM_DESTROY => LRESULT(0),
            _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
        }
    }

    if save_crops {
        if let Some(dir) = pins_dir() {
            clear_saved_pins(&dir);
        }
    }

    let Ok(hinst) = (unsafe { GetModuleHandleW(PCWSTR::null()) }) else {
        uia_stop.store(true, Ordering::Relaxed);
        let _ = uia_thread.join();
        return None;
    };
    let hinst: HINSTANCE = hinst.into();
    let bg_cls = wide(BG_CLS);
    let layer_cls = wide(LAYER_CLS);
    let cross = unsafe { LoadCursorW(HINSTANCE::default(), IDC_CROSS) }.ok();

    unsafe {
        let white = HBRUSH(GetStockObject(WHITE_BRUSH).0);
        let _ = RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(bg_wndproc),
            hInstance: hinst,
            hCursor: cross.unwrap_or_default(),
            hbrBackground: white,
            lpszClassName: PCWSTR(bg_cls.as_ptr()),
            ..Default::default()
        });
        let _ = RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(layer_wndproc),
            hInstance: hinst,
            lpszClassName: PCWSTR(layer_cls.as_ptr()),
            ..Default::default()
        });
    }

    let Ok(bg_hwnd) = (unsafe {
        CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED,
            PCWSTR(bg_cls.as_ptr()),
            PCWSTR::null(),
            WS_POPUP,
            screen.x, screen.y, screen.width, screen.height,
            HWND::default(), None, hinst, None,
        )
    }) else {
        uia_stop.store(true, Ordering::Relaxed);
        let _ = uia_thread.join();
        return None;
    };
    unsafe { let _ = SetLayeredWindowAttributes(bg_hwnd, COLORREF(0), 1, LWA_ALPHA); }

    let create_layer = |w: i32, h: i32| -> Option<HWND> {
        unsafe {
            CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
                PCWSTR(layer_cls.as_ptr()),
                PCWSTR::null(),
                WS_POPUP,
                0, 0, w, h,
                HWND::default(), None, hinst, None,
            )
            .ok()
        }
    };
    let (Some(box_hwnd), Some(hud_hwnd), Some(bubble_hwnd), Some(pulse_hwnd)) = (
        create_layer(64, 64),
        create_layer(HUD_W, HUD_H),
        create_layer(BUBBLE_SZ, BUBBLE_SZ),
        create_layer(72, 72),
    ) else {
        unsafe { let _ = DestroyWindow(bg_hwnd); }
        uia_stop.store(true, Ordering::Relaxed);
        let _ = uia_thread.join();
        return None;
    };

    let now = Instant::now();
    let initial_visual = frame.as_ref().and_then(|f| visual_box_at(f, pt.x, pt.y));
    let initial_chain = initial_visual.clone().into_iter().collect();
    let state = PinState {
        hinst,
        layer_cls,
        bg_hwnd,
        box_hwnd,
        hud_hwnd,
        bubble_hwnd,
        pulse_hwnd,
        badge_hwnds: Vec::new(),
        hud_rect: (0, 0, HUD_W, HUD_H),
        screen,
        frame,
        palette: palette.clone(),
        fonts: Fonts::new(&palette.font, 0.94),
        cursor: pt,
        last_req_pt: POINT { x: -99999, y: -99999 },
        last_req_at: now - Duration::from_secs(1),
        uia_req,
        resp_rx,
        chain: initial_chain,
        visual_node: initial_visual,
        depth_idx: 0,
        lock: LockAnim { x: pt.x as f32, y: pt.y as f32, w: 60.0, h: 32.0, alpha: 0.0 },
        cursor_hidden: false,
        box_canvas: Canvas::transparent(64, 64),
        box_dib: CachedDib::default(),
        hud_canvas: Canvas::transparent(HUD_W, HUD_H),
        hud_dib: CachedDib::default(),
        badge_canvas: Canvas::transparent(BADGE_SZ, BADGE_SZ),
        badge_dib: CachedDib::default(),
        bubble_canvas: Canvas::transparent(BUBBLE_SZ, BUBBLE_SZ),
        bubble_dib: CachedDib::default(),
        pulse_canvas: Canvas::transparent(72, 72),
        pulse_dib: CachedDib::default(),
        mask_dib: CachedDib::default(),
        pulse_pt: None,
        pulse_age: 0.0,
        bubble: CancelBubble::new(pt.x as f32, pt.y as f32),
        pins: Vec::new(),
        editing_note: false,
        note_buf: String::new(),
        density: initial_density,
        save_crops,
        last_tick: now,
        finished: false,
        result: None,
        dirty_hud: true,
    };

    PIN_STATE.with(|s| *s.borrow_mut() = Some(state));
    unsafe {
        let _ = ShowWindow(bg_hwnd, SW_SHOW);
        let _ = SetForegroundWindow(bg_hwnd);
        let _ = SetFocus(bg_hwnd);
        let _ = SetTimer(bg_hwnd, TIMER_ID, 16, None);
    }

    let mut msg = MSG::default();
    'pump: loop {
        if PIN_STATE.with(|s| s.try_borrow().ok().and_then(|g| g.as_ref().map(|st| st.finished)).unwrap_or(true)) {
            break 'pump;
        }
        while unsafe { PeekMessageW(&mut msg, HWND::default(), 0, 0, PM_REMOVE).as_bool() } {
            if msg.message == WM_QUIT {
                break 'pump;
            }
            unsafe {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            if PIN_STATE.with(|s| s.try_borrow().ok().and_then(|g| g.as_ref().map(|st| st.finished)).unwrap_or(true)) {
                break 'pump;
            }
        }
        std::thread::sleep(Duration::from_millis(8));
    }

    uia_stop.store(true, Ordering::Relaxed);
    let taken = PIN_STATE.with(|s| s.try_borrow_mut().ok().and_then(|mut g| g.take()));
    let st = taken?;
    unsafe {
        let _ = KillTimer(st.bg_hwnd, TIMER_ID);
        if let Ok(c) = LoadCursorW(HINSTANCE::default(), IDC_CROSS) {
            SetCursor(c);
        }
        for bh in &st.badge_hwnds {
            let _ = DestroyWindow(*bh);
        }
        let _ = DestroyWindow(st.pulse_hwnd);
        let _ = DestroyWindow(st.bubble_hwnd);
        let _ = DestroyWindow(st.hud_hwnd);
        let _ = DestroyWindow(st.box_hwnd);
        let _ = DestroyWindow(st.bg_hwnd);
    }
    let _ = uia_thread;
    st.result
}

#[cfg(not(windows))]
pub fn run_pin_picker(
    _initial_density: PinDensity,
    _save_crops: bool,
    _palette: &Palette,
) -> Option<PinResult> {
    None
}
