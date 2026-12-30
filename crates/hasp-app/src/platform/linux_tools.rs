//! Native Linux X11 interactive tools for `hasp`:
//! `--pick` (loupe color picker), `--measure` (crosshair screen ruler),
//! `--zoom` (smooth bilinear whole-screen zoom), and `--launch` (XDG fuzzy launcher).

#![cfg(target_os = "linux")]

use super::linux::{copy_text_linux, default_xdg_app_dirs, discover_apps_in_dirs};
use super::linux_x11::{
    CapturedFrame, KEYSYM_BACKSPACE, KEYSYM_DOWN, KEYSYM_ESCAPE, KEYSYM_KP_ENTER, KEYSYM_LEFT,
    KEYSYM_RETURN, KEYSYM_RIGHT, KEYSYM_TAB, KEYSYM_UP, OverlayWindow, X11Context, draw_line,
    draw_text, fill_rect, set_px, stroke_rect,
};
use hasp_core::color_core::{ColorFormat, Rgb, contrast_ratio};
use hasp_core::config::{Config, load_launch_entries};
use hasp_core::launch_spec::{LaunchEntry, LaunchKind, filter_entries};
use hasp_core::measure::{Point, Snap, Unit, format_angle, format_distance, format_measure_copy, measure};
use hasp_core::paths;
use std::process::Command;
use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::xproto::KeyButMask;

fn load_user_config() -> Config {
    paths::config_file()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .map(|raw| Config::from_toml_str(&raw))
        .unwrap_or_default()
}

/// Interactive X11 Color Picker (`--pick`):
/// Captures root framebuffer, renders magnifying loupe + live color format HUD,
/// supports wheel zoom (6x-24x), 1px arrow nudging, Tab format cycling,
/// click/Enter copy, and Esc/right-click cancel.
pub fn run_pick() -> Result<(), String> {
    let cfg = load_user_config();
    let ctx = X11Context::connect()?;
    let frame = ctx.capture_root()?;
    let overlay = OverlayWindow::create(&ctx, 0, 0, frame.width, frame.height)?;

    let mut format = cfg.parsed_format();
    let mut zoom: i32 = cfg.clamped_zoom() as i32;
    let (mut cx, mut cy) = ctx.query_pointer();
    let mut canvas = frame.bgrx.clone();

    render_pick_frame(&frame, &mut canvas, cx, cy, zoom, format);
    overlay.blit_bgrx(&canvas)?;

    loop {
        let ev = ctx
            .conn
            .wait_for_event()
            .map_err(|e| format!("X11 event error: {e}"))?;
        let mut dirty = false;
        match ev {
            Event::Expose(_) => dirty = true,
            Event::MotionNotify(e) => {
                cx = e.root_x as i32;
                cy = e.root_y as i32;
                dirty = true;
            }
            Event::ButtonPress(e) => match e.detail {
                1 => {
                    let color = frame.pixel(e.root_x as i32, e.root_y as i32);
                    let formatted = format.format(color);
                    let _ = copy_text_linux(&formatted);
                    println!("{formatted}");
                    return Ok(());
                }
                3 => return Ok(()),
                4 => {
                    zoom = (zoom + 2).min(24);
                    dirty = true;
                }
                5 => {
                    zoom = (zoom - 2).max(6);
                    dirty = true;
                }
                _ => {}
            },
            Event::KeyPress(e) => {
                let sym = ctx.lookup_keysym(e.detail, e.state);
                match sym {
                    KEYSYM_ESCAPE => return Ok(()),
                    KEYSYM_RETURN | KEYSYM_KP_ENTER => {
                        let color = frame.pixel(cx, cy);
                        let formatted = format.format(color);
                        let _ = copy_text_linux(&formatted);
                        println!("{formatted}");
                        return Ok(());
                    }
                    KEYSYM_TAB => {
                        format = format.cycle();
                        dirty = true;
                    }
                    KEYSYM_LEFT => {
                        cx = (cx - 1).max(0);
                        ctx.warp_pointer(cx, cy);
                        dirty = true;
                    }
                    KEYSYM_RIGHT => {
                        cx = (cx + 1).min(frame.width as i32 - 1);
                        ctx.warp_pointer(cx, cy);
                        dirty = true;
                    }
                    KEYSYM_UP => {
                        cy = (cy - 1).max(0);
                        ctx.warp_pointer(cx, cy);
                        dirty = true;
                    }
                    KEYSYM_DOWN => {
                        cy = (cy + 1).min(frame.height as i32 - 1);
                        ctx.warp_pointer(cx, cy);
                        dirty = true;
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        if dirty {
            render_pick_frame(&frame, &mut canvas, cx, cy, zoom, format);
            overlay.blit_bgrx(&canvas)?;
        }
    }
}

fn render_pick_frame(
    frame: &CapturedFrame,
    canvas: &mut [u8],
    cx: i32,
    cy: i32,
    zoom: i32,
    format: ColorFormat,
) {
    canvas.copy_from_slice(&frame.bgrx);
    let w = frame.width as usize;
    let h = frame.height as usize;

    let loupe_size = 132;
    let hud_h = 44;
    let box_w = 220;
    let box_h = loupe_size + hud_h + 12;

    let mut bx = cx + 22;
    let mut by = cy + 22;
    if bx + box_w > w as i32 - 8 {
        bx = (cx - box_w - 22).max(8);
    }
    if by + box_h > h as i32 - 8 {
        by = (cy - box_h - 22).max(8);
    }

    // Dark floating card
    fill_rect(canvas, w, h, bx, by, box_w, box_h, Rgb::new(16, 18, 24), 235);
    stroke_rect(canvas, w, h, bx, by, box_w, box_h, Rgb::new(82, 92, 118));

    // Magnifying pixel grid
    let lx = bx + 8;
    let ly = by + 8;
    let cells = (loupe_size / zoom.max(4)).max(5) | 1;
    let half = cells / 2;
    let cell_px = (loupe_size / cells).max(2);
    let grid_span = cells * cell_px;

    for dy in -half..=half {
        for dx in -half..=half {
            let p = frame.pixel(cx + dx, cy + dy);
            let px = lx + (dx + half) * cell_px;
            let py = ly + (dy + half) * cell_px;
            fill_rect(canvas, w, h, px, py, cell_px, cell_px, p, 255);
        }
    }
    stroke_rect(canvas, w, h, lx, ly, grid_span, grid_span, Rgb::new(120, 130, 155));
    // Highlight center pixel
    let mid_x = lx + half * cell_px;
    let mid_y = ly + half * cell_px;
    stroke_rect(canvas, w, h, mid_x, mid_y, cell_px, cell_px, Rgb::WHITE);

    let color = frame.pixel(cx, cy);
    let label = format.format(color);
    let cw = contrast_ratio(color, Rgb::WHITE);
    let cb = contrast_ratio(color, Rgb::BLACK);

    // Swatch + text readout
    let sw_x = lx + grid_span + 10;
    let sw_y = ly;
    fill_rect(canvas, w, h, sw_x, sw_y, 64, 40, color, 255);
    stroke_rect(canvas, w, h, sw_x, sw_y, 64, 40, Rgb::WHITE);
    draw_text(canvas, w, h, sw_x, sw_y + 48, &format!("{zoom}X"), Rgb::new(180, 195, 225), 1);
    draw_text(canvas, w, h, sw_x, sw_y + 62, &format!("W:{cw:.1}"), Rgb::new(220, 225, 235), 1);
    draw_text(canvas, w, h, sw_x, sw_y + 76, &format!("B:{cb:.1}"), Rgb::new(220, 225, 235), 1);

    let text_y = by + loupe_size + 14;
    draw_text(canvas, w, h, bx + 10, text_y, &label, Rgb::WHITE, 1);
    draw_text(
        canvas,
        w,
        h,
        bx + 10,
        text_y + 16,
        &format!("TAB:{} ESC:CANCEL", format.id()),
        Rgb::new(145, 160, 190),
        1,
    );
}

/// Interactive X11 Screen Ruler (`--measure`):
/// Full-screen crosshair overlay reusing `hasp_core::measure`, drag to measure,
/// Shift for axis lock, A for 45-deg snap, U to cycle units, release/Enter copies, Esc cancels.
pub fn run_measure() -> Result<(), String> {
    let cfg = load_user_config();
    let ctx = X11Context::connect()?;
    let frame = ctx.capture_root()?;
    let overlay = OverlayWindow::create(&ctx, 0, 0, frame.width, frame.height)?;

    let mut unit: Unit = cfg.parsed_unit();
    let mut angle_snap = cfg.ruler_angle_snap;
    let mut anchor: Option<Point> = None;
    let (mut cx, mut cy) = ctx.query_pointer();
    let mut shift_held = false;
    let mut canvas = frame.bgrx.clone();

    render_measure_frame(&frame, &mut canvas, anchor, Point::new(cx, cy), unit, angle_snap, shift_held);
    overlay.blit_bgrx(&canvas)?;

    loop {
        let ev = ctx
            .conn
            .wait_for_event()
            .map_err(|e| format!("X11 event error: {e}"))?;
        let mut dirty = false;
        match ev {
            Event::Expose(_) => dirty = true,
            Event::MotionNotify(e) => {
                cx = e.root_x as i32;
                cy = e.root_y as i32;
                shift_held = e.state.contains(KeyButMask::SHIFT);
                dirty = true;
            }
            Event::ButtonPress(e) => match e.detail {
                1 => {
                    cx = e.root_x as i32;
                    cy = e.root_y as i32;
                    anchor = Some(Point::new(cx, cy));
                    dirty = true;
                }
                3 => return Ok(()),
                _ => {}
            },
            Event::ButtonRelease(e) if e.detail == 1 => {
                if let Some(start) = anchor {
                    let opts = Snap {
                        lock_axis: e.state.contains(KeyButMask::SHIFT),
                        angle_step_deg: if angle_snap { Some(45) } else { None },
                    };
                    let m = measure(start, Point::new(e.root_x as i32, e.root_y as i32), opts);
                    let clip = format_measure_copy(m, 96, unit);
                    let _ = copy_text_linux(&clip);
                    println!("{clip}");
                    return Ok(());
                }
            }
            Event::KeyPress(e) => {
                let sym = ctx.lookup_keysym(e.detail, e.state);
                match sym {
                    KEYSYM_ESCAPE => return Ok(()),
                    KEYSYM_RETURN | KEYSYM_KP_ENTER => {
                        if let Some(start) = anchor {
                            let opts = Snap {
                                lock_axis: shift_held,
                                angle_step_deg: if angle_snap { Some(45) } else { None },
                            };
                            let m = measure(start, Point::new(cx, cy), opts);
                            let clip = format_measure_copy(m, 96, unit);
                            let _ = copy_text_linux(&clip);
                            println!("{clip}");
                        }
                        return Ok(());
                    }
                    0x61 | 0x41 => {
                        angle_snap = !angle_snap;
                        dirty = true;
                    }
                    0x75 | 0x55 => {
                        unit = unit.cycle();
                        dirty = true;
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        if dirty {
            render_measure_frame(&frame, &mut canvas, anchor, Point::new(cx, cy), unit, angle_snap, shift_held);
            overlay.blit_bgrx(&canvas)?;
        }
    }
}

fn render_measure_frame(
    frame: &CapturedFrame,
    canvas: &mut [u8],
    anchor: Option<Point>,
    cursor: Point,
    unit: Unit,
    angle_snap: bool,
    axis_lock: bool,
) {
    canvas.copy_from_slice(&frame.bgrx);
    let w = frame.width as usize;
    let h = frame.height as usize;

    // Crosshair lines through cursor
    let cross = Rgb::new(80, 190, 255);
    for x in 0..w as i32 {
        if (x - cursor.x).abs() > 6 {
            set_px(canvas, w, h, x, cursor.y, cross);
        }
    }
    for y in 0..h as i32 {
        if (y - cursor.y).abs() > 6 {
            set_px(canvas, w, h, cursor.x, y, cross);
        }
    }

    let hud_text = if let Some(start) = anchor {
        let opts = Snap {
            lock_axis: axis_lock,
            angle_step_deg: if angle_snap { Some(45) } else { None },
        };
        let m = measure(start, cursor, opts);
        let rx = m.start.x.min(m.end.x);
        let ry = m.start.y.min(m.end.y);
        let rw = (m.end.x - m.start.x).abs().max(1);
        let rh = (m.end.y - m.start.y).abs().max(1);
        fill_rect(canvas, w, h, rx, ry, rw, rh, Rgb::new(60, 150, 255), 40);
        stroke_rect(canvas, w, h, rx, ry, rw, rh, Rgb::new(110, 205, 255));
        draw_line(canvas, w, h, m.start.x, m.start.y, m.end.x, m.end.y, Rgb::new(255, 210, 70));
        format!(
            "{} X {} | D:{} | {}",
            format_distance(m.width as f64, 96, unit),
            format_distance(m.height as f64, 96, unit),
            format_distance(m.distance_px, 96, unit),
            format_angle(m.angle_deg)
        )
    } else {
        format!("DRAG TO MEASURE | X:{} Y:{} | U:{}", cursor.x, cursor.y, unit.id())
    };

    let hud_w = ((hud_text.len() as i32) * 6 + 20).clamp(180, w as i32 - 16);
    let mut hx = cursor.x + 16;
    let mut hy = cursor.y + 16;
    if hx + hud_w > w as i32 - 8 {
        hx = (cursor.x - hud_w - 16).max(8);
    }
    if hy + 28 > h as i32 - 8 {
        hy = (cursor.y - 36).max(8);
    }
    fill_rect(canvas, w, h, hx, hy, hud_w, 24, Rgb::new(16, 18, 24), 235);
    stroke_rect(canvas, w, h, hx, hy, hud_w, 24, Rgb::new(90, 110, 150));
    draw_text(canvas, w, h, hx + 8, hy + 8, &hud_text, Rgb::WHITE, 1);
}

/// Pure-Rust fixed-point bilinear / nearest-neighbor whole-screen zoom renderer.
pub fn render_zoom_buffer(
    src: &[u8],
    dst: &mut [u8],
    w: usize,
    h: usize,
    cx: i32,
    cy: i32,
    scale: u8,
    pixel_mode: bool,
) {
    if w == 0 || h == 0 || src.len() < w * h * 4 || dst.len() < w * h * 4 {
        return;
    }
    let s = (scale as i64).clamp(2, 12);
    let half_w = (w as i64) / 2;
    let half_h = (h as i64) / 2;
    let max_x = (w as i64 - 1) << 8;
    let max_y = (h as i64 - 1) << 8;
    let cx_fp = (cx as i64) << 8;
    let cy_fp = (cy as i64) << 8;

    for dy in 0..h {
        let sy_fp = (cy_fp + (((dy as i64 - half_h) << 8) / s)).clamp(0, max_y);
        let y0 = (sy_fp >> 8) as usize;
        let fy = (sy_fp & 0xff) as u32;
        let y1 = (y0 + 1).min(h - 1);
        let row0 = y0 * w * 4;
        let row1 = y1 * w * 4;
        let dst_row = dy * w * 4;

        for dx in 0..w {
            let sx_fp = (cx_fp + (((dx as i64 - half_w) << 8) / s)).clamp(0, max_x);
            let x0 = (sx_fp >> 8) as usize;
            let dst_i = dst_row + dx * 4;

            if pixel_mode {
                let si = row0 + x0 * 4;
                dst[dst_i] = src[si];
                dst[dst_i + 1] = src[si + 1];
                dst[dst_i + 2] = src[si + 2];
                dst[dst_i + 3] = 255;
            } else {
                let fx = (sx_fp & 0xff) as u32;
                let x1 = (x0 + 1).min(w - 1);
                let i00 = row0 + x0 * 4;
                let i10 = row0 + x1 * 4;
                let i01 = row1 + x0 * 4;
                let i11 = row1 + x1 * 4;
                let ifx = 256 - fx;
                let ify = 256 - fy;

                for c in 0..3 {
                    let top = src[i00 + c] as u32 * ifx + src[i10 + c] as u32 * fx;
                    let bot = src[i01 + c] as u32 * ifx + src[i11 + c] as u32 * fx;
                    dst[dst_i + c] = ((top * ify + bot * fy) >> 16) as u8;
                }
                dst[dst_i + 3] = 255;
            }
        }
    }
}

/// Interactive X11 Whole-Screen Smooth Zoom (`--zoom`):
/// Captures root framebuffer before mapping overlay (zero recursive flicker),
/// wheel or +/- adjusts scale (2x-12x), G toggles Smooth/Pixels, Esc/click closes.
pub fn run_zoom() -> Result<(), String> {
    let cfg = load_user_config();
    let ctx = X11Context::connect()?;
    let frame = ctx.capture_root()?;
    let overlay = OverlayWindow::create(&ctx, 0, 0, frame.width, frame.height)?;

    let mut scale: u8 = cfg.clamped_hyperzoom();
    let mut pixel_mode = false;
    let toggle_mode = cfg.is_zoom_toggle();
    let (mut cx, mut cy) = ctx.query_pointer();
    let mut canvas = vec![0u8; frame.bgrx.len()];

    let draw = |buf: &mut [u8], cx: i32, cy: i32, scale: u8, pixel_mode: bool| {
        let w = frame.width as usize;
        let h = frame.height as usize;
        render_zoom_buffer(&frame.bgrx, buf, w, h, cx, cy, scale, pixel_mode);
        let mode_label = if pixel_mode { "PIXELS" } else { "SMOOTH" };
        let zmode = if toggle_mode { "TOGGLE" } else { "HOLD" };
        let hud = format!("ZOOM {scale}X | {mode_label} | {zmode} | G:MODE ESC:CLOSE");
        let hw = (hud.len() as i32 * 6 + 16).min(w as i32 - 16);
        fill_rect(buf, w, h, 14, 14, hw, 24, Rgb::new(16, 18, 24), 225);
        stroke_rect(buf, w, h, 14, 14, hw, 24, Rgb::new(90, 110, 150));
        draw_text(buf, w, h, 22, 22, &hud, Rgb::WHITE, 1);
    };

    draw(&mut canvas, cx, cy, scale, pixel_mode);
    overlay.blit_bgrx(&canvas)?;

    loop {
        let ev = ctx
            .conn
            .wait_for_event()
            .map_err(|e| format!("X11 event error: {e}"))?;
        let mut dirty = false;
        match ev {
            Event::Expose(_) => dirty = true,
            Event::MotionNotify(e) => {
                cx = e.root_x as i32;
                cy = e.root_y as i32;
                dirty = true;
            }
            Event::ButtonPress(e) => match e.detail {
                1 | 3 => return Ok(()),
                4 => {
                    scale = (scale + 1).min(12);
                    dirty = true;
                }
                5 => {
                    scale = scale.saturating_sub(1).max(2);
                    dirty = true;
                }
                _ => {}
            },
            Event::KeyPress(e) => {
                let sym = ctx.lookup_keysym(e.detail, e.state);
                match sym {
                    KEYSYM_ESCAPE => return Ok(()),
                    0x2b | 0x3d => {
                        scale = (scale + 1).min(12);
                        dirty = true;
                    }
                    0x2d | 0x5f => {
                        scale = scale.saturating_sub(1).max(2);
                        dirty = true;
                    }
                    0x67 | 0x47 => {
                        pixel_mode = !pixel_mode;
                        dirty = true;
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        if dirty {
            draw(&mut canvas, cx, cy, scale, pixel_mode);
            overlay.blit_bgrx(&canvas)?;
        }
    }
}

/// Builds the launcher entry pool from user `launch.toml` (excluding URLs) plus XDG `.desktop` apps.
pub fn collect_linux_launch_entries() -> Vec<LaunchEntry> {
    let mut entries: Vec<LaunchEntry> = paths::launch_file()
        .map(|p| load_launch_entries(&p))
        .unwrap_or_default()
        .into_iter()
        .filter(|e| e.kind != LaunchKind::Url)
        .collect();

    for app in discover_apps_in_dirs(&default_xdg_app_dirs()) {
        if entries.iter().any(|e| e.title.eq_ignore_ascii_case(&app.title)) {
            continue;
        }
        entries.push(LaunchEntry {
            id: format!("xdg-{}", app.title.to_ascii_lowercase().replace(' ', "-")),
            title: app.title,
            kind: LaunchKind::Exe,
            target: app.path,
            args: Vec::new(),
            working_dir: None,
            hotkey: None,
        });
    }
    entries
}

fn spawn_linux_entry(entry: &LaunchEntry) -> Result<(), String> {
    let mut parts = entry.target.split_whitespace();
    let Some(bin) = parts.next() else {
        return Err("empty launch command".into());
    };
    let mut cmd = Command::new(bin);
    cmd.args(parts);
    cmd.args(&entry.args);
    if let Some(ref wd) = entry.working_dir {
        if !wd.trim().is_empty() {
            cmd.current_dir(wd);
        }
    }
    cmd.spawn().map(|_| ()).map_err(|e| format!("spawn failed: {e}"))
}

/// Interactive X11 Keyboard-Driven App Launcher (`--launch`):
/// Scans XDG `.desktop` files + user `launch.toml` (zero default entries or URLs),
/// fuzzy-ranks via `hasp_core::launch_spec::filter_entries`, launches selected app after closing.
pub fn run_launch() -> Result<(), String> {
    let entries = collect_linux_launch_entries();
    let ctx = X11Context::connect()?;

    let pop_w: u16 = 520.min(ctx.width.saturating_sub(20)).max(240);
    let pop_h: u16 = 340.min(ctx.height.saturating_sub(20)).max(160);
    let px = ((ctx.width as i32 - pop_w as i32) / 2).max(0) as i16;
    let py = ((ctx.height as i32 - pop_h as i32) / 4).max(0) as i16;

    let overlay = OverlayWindow::create(&ctx, px, py, pop_w, pop_h)?;
    let mut query = String::new();
    let mut selected: usize = 0;
    let mut canvas = vec![0u8; pop_w as usize * pop_h as usize * 4];
    let mut pending_launch: Option<LaunchEntry> = None;

    render_launcher_frame(&mut canvas, pop_w as usize, pop_h as usize, &query, &entries, selected);
    overlay.blit_bgrx(&canvas)?;

    loop {
        let ev = ctx
            .conn
            .wait_for_event()
            .map_err(|e| format!("X11 event error: {e}"))?;
        let mut dirty = false;
        match ev {
            Event::Expose(_) => dirty = true,
            Event::ButtonPress(e) if e.detail == 3 => break,
            Event::KeyPress(e) => {
                let sym = ctx.lookup_keysym(e.detail, e.state);
                match sym {
                    KEYSYM_ESCAPE => break,
                    KEYSYM_BACKSPACE => {
                        query.pop();
                        selected = 0;
                        dirty = true;
                    }
                    KEYSYM_UP => {
                        selected = selected.saturating_sub(1);
                        dirty = true;
                    }
                    KEYSYM_DOWN => {
                        let count = filter_entries(&entries, &query).len();
                        if count > 0 {
                            selected = (selected + 1).min(count - 1);
                        }
                        dirty = true;
                    }
                    KEYSYM_RETURN | KEYSYM_KP_ENTER => {
                        let ranked = filter_entries(&entries, &query);
                        if let Some(hit) = ranked.get(selected) {
                            pending_launch = Some(hit.1.clone());
                        }
                        break;
                    }
                    0x20..=0x7e => {
                        query.push(sym as u8 as char);
                        selected = 0;
                        dirty = true;
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        if dirty {
            render_launcher_frame(&mut canvas, pop_w as usize, pop_h as usize, &query, &entries, selected);
            overlay.blit_bgrx(&canvas)?;
        }
    }

    drop(overlay);
    if let Some(entry) = pending_launch {
        let _ = spawn_linux_entry(&entry);
    }
    Ok(())
}

fn render_launcher_frame(
    canvas: &mut [u8],
    w: usize,
    h: usize,
    query: &str,
    entries: &[LaunchEntry],
    selected: usize,
) {
    fill_rect(canvas, w, h, 0, 0, w as i32, h as i32, Rgb::new(18, 20, 26), 255);
    stroke_rect(canvas, w, h, 0, 0, w as i32, h as i32, Rgb::new(82, 96, 128));

    // Search input box
    fill_rect(canvas, w, h, 12, 12, w as i32 - 24, 30, Rgb::new(28, 32, 42), 255);
    stroke_rect(canvas, w, h, 12, 12, w as i32 - 24, 30, Rgb::new(105, 130, 185));
    let prompt = if query.is_empty() {
        "> TYPE TO SEARCH APPS (ESC TO CLOSE)".to_string()
    } else {
        format!("> {query}_")
    };
    draw_text(canvas, w, h, 20, 23, &prompt, Rgb::WHITE, 1);

    let ranked = filter_entries(entries, query);
    let max_rows = ((h as i32 - 64) / 28).max(1) as usize;
    if ranked.is_empty() {
        draw_text(
            canvas,
            w,
            h,
            20,
            64,
            "NO MATCHING APPS FOUND",
            Rgb::new(145, 155, 180),
            1,
        );
        return;
    }

    for (row_idx, hit) in ranked.iter().take(max_rows).enumerate() {
        let y = 52 + row_idx as i32 * 28;
        let is_sel = row_idx == selected;
        if is_sel {
            fill_rect(canvas, w, h, 12, y, w as i32 - 24, 24, Rgb::new(52, 86, 155), 255);
        }
        let e = hit.1;
        draw_text(
            canvas,
            w,
            h,
            20,
            y + 8,
            &e.title,
            if is_sel { Rgb::WHITE } else { Rgb::new(210, 218, 232) },
            1,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bilinear_and_pixel_zoom_buffers_preserve_solid_color() {
        let w = 8;
        let h = 8;
        let mut src = vec![0u8; w * h * 4];
        for px in src.chunks_exact_mut(4) {
            px[0] = 0x33;
            px[1] = 0x66;
            px[2] = 0x99;
            px[3] = 255;
        }
        let mut dst_smooth = vec![0u8; w * h * 4];
        render_zoom_buffer(&src, &mut dst_smooth, w, h, 4, 4, 4, false);
        assert_eq!(&dst_smooth[0..3], &[0x33, 0x66, 0x99]);

        let mut dst_px = vec![0u8; w * h * 4];
        render_zoom_buffer(&src, &mut dst_px, w, h, 4, 4, 6, true);
        assert_eq!(&dst_px[0..3], &[0x33, 0x66, 0x99]);
    }
}
