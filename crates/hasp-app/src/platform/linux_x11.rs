//! Minimal pure-Rust X11 capture, override-redirect overlay, software blitter,
//! and 5x7 bitmap HUD renderer for the Linux backend.

#![cfg(target_os = "linux")]

use hasp_core::color_core::Rgb;
use x11rb::connection::{Connection, RequestConnection};
use x11rb::protocol::xproto::{
    ConnectionExt, CreateGCAux, CreateWindowAux, EventMask, GrabMode, ImageFormat, KeyButMask,
    WindowClass,
};
use x11rb::rust_connection::RustConnection;
use x11rb::{COPY_DEPTH_FROM_PARENT, CURRENT_TIME, NONE};

pub const KEYSYM_ESCAPE: u32 = 0xff1b;
pub const KEYSYM_RETURN: u32 = 0xff0d;
pub const KEYSYM_KP_ENTER: u32 = 0xff8d;
pub const KEYSYM_BACKSPACE: u32 = 0xff08;
pub const KEYSYM_TAB: u32 = 0xff09;
pub const KEYSYM_LEFT: u32 = 0xff51;
pub const KEYSYM_UP: u32 = 0xff52;
pub const KEYSYM_RIGHT: u32 = 0xff53;
pub const KEYSYM_DOWN: u32 = 0xff54;

/// Captured root screen framebuffer in 32-bit BGRX pixel order.
pub struct CapturedFrame {
    pub width: u16,
    pub height: u16,
    pub bgrx: Vec<u8>,
}

impl CapturedFrame {
    pub fn pixel(&self, x: i32, y: i32) -> Rgb {
        if self.width == 0 || self.height == 0 {
            return Rgb::BLACK;
        }
        let cx = x.clamp(0, self.width as i32 - 1) as usize;
        let cy = y.clamp(0, self.height as i32 - 1) as usize;
        let idx = (cy * self.width as usize + cx) * 4;
        if idx + 2 >= self.bgrx.len() {
            return Rgb::BLACK;
        }
        Rgb::new(self.bgrx[idx + 2], self.bgrx[idx + 1], self.bgrx[idx])
    }
}

/// Active X11 connection and root screen geometry.
pub struct X11Context {
    pub conn: RustConnection,
    pub root: u32,
    pub width: u16,
    pub height: u16,
    pub depth: u8,
    min_keycode: u8,
    keysyms_per_keycode: u8,
    keysyms: Vec<u32>,
}

impl X11Context {
    pub fn connect() -> Result<Self, String> {
        let (conn, screen_num) =
            x11rb::connect(None).map_err(|e| format!("X11 connect failed: {e}"))?;
        let setup = conn.setup();
        let screen = setup
            .roots
            .get(screen_num)
            .ok_or_else(|| "X11 screen index out of range".to_string())?;
        let root = screen.root;
        let width = screen.width_in_pixels;
        let height = screen.height_in_pixels;
        let depth = screen.root_depth;
        let min_keycode = setup.min_keycode;
        let max_keycode = setup.max_keycode;
        let count = max_keycode.saturating_sub(min_keycode).saturating_add(1);
        let (keysyms_per_keycode, keysyms) = conn
            .get_keyboard_mapping(min_keycode, count)
            .ok()
            .and_then(|c| c.reply().ok())
            .map(|r| (r.keysyms_per_keycode, r.keysyms))
            .unwrap_or((0, Vec::new()));

        Ok(Self {
            conn,
            root,
            width,
            height,
            depth,
            min_keycode,
            keysyms_per_keycode,
            keysyms,
        })
    }

    pub fn capture_root(&self) -> Result<CapturedFrame, String> {
        let reply = self
            .conn
            .get_image(
                ImageFormat::Z_PIXMAP,
                self.root,
                0,
                0,
                self.width,
                self.height,
                !0,
            )
            .map_err(|e| format!("XGetImage send failed: {e}"))?
            .reply()
            .map_err(|e| format!("XGetImage reply failed: {e}"))?;

        let expected = self.width as usize * self.height as usize * 4;
        let mut bgrx = reply.data;
        if bgrx.len() < expected {
            bgrx.resize(expected, 0);
        }
        Ok(CapturedFrame {
            width: self.width,
            height: self.height,
            bgrx,
        })
    }

    pub fn query_pointer(&self) -> (i32, i32) {
        self.conn
            .query_pointer(self.root)
            .ok()
            .and_then(|c| c.reply().ok())
            .map(|r| (r.root_x as i32, r.root_y as i32))
            .unwrap_or((self.width as i32 / 2, self.height as i32 / 2))
    }

    pub fn warp_pointer(&self, x: i32, y: i32) {
        let cx = x.clamp(0, self.width as i32 - 1) as i16;
        let cy = y.clamp(0, self.height as i32 - 1) as i16;
        let _ = self.conn.warp_pointer(NONE, self.root, 0, 0, 0, 0, cx, cy);
        let _ = self.conn.flush();
    }

    pub fn lookup_keysym(&self, keycode: u8, state: KeyButMask) -> u32 {
        if self.keysyms_per_keycode == 0 || keycode < self.min_keycode {
            return 0;
        }
        let shifted = state.contains(KeyButMask::SHIFT);
        let base = (keycode - self.min_keycode) as usize * self.keysyms_per_keycode as usize;
        let shift_sym = if shifted && self.keysyms_per_keycode > 1 {
            self.keysyms.get(base + 1).copied().unwrap_or(0)
        } else {
            0
        };
        if shift_sym != 0 {
            return shift_sym;
        }
        let primary = self.keysyms.get(base).copied().unwrap_or(0);
        if shifted && (b'a' as u32..=b'z' as u32).contains(&primary) {
            primary - 32
        } else {
            primary
        }
    }
}

/// Topmost borderless override-redirect X11 overlay window with software blitting.
pub struct OverlayWindow<'a> {
    ctx: &'a X11Context,
    pub win: u32,
    gc: u32,
    pub width: u16,
    pub height: u16,
}

impl<'a> OverlayWindow<'a> {
    pub fn create(
        ctx: &'a X11Context,
        x: i16,
        y: i16,
        width: u16,
        height: u16,
    ) -> Result<Self, String> {
        let win = ctx
            .conn
            .generate_id()
            .map_err(|e| format!("generate_id(win): {e}"))?;
        let gc = ctx
            .conn
            .generate_id()
            .map_err(|e| format!("generate_id(gc): {e}"))?;

        let mask = EventMask::EXPOSURE
            | EventMask::KEY_PRESS
            | EventMask::KEY_RELEASE
            | EventMask::BUTTON_PRESS
            | EventMask::BUTTON_RELEASE
            | EventMask::POINTER_MOTION;

        let aux = CreateWindowAux::new()
            .override_redirect(1)
            .event_mask(mask);

        ctx.conn
            .create_window(
                COPY_DEPTH_FROM_PARENT,
                win,
                ctx.root,
                x,
                y,
                width,
                height,
                0,
                WindowClass::INPUT_OUTPUT,
                0,
                &aux,
            )
            .map_err(|e| format!("create_window: {e}"))?;

        ctx.conn
            .create_gc(gc, win, &CreateGCAux::new())
            .map_err(|e| format!("create_gc: {e}"))?;

        ctx.conn
            .map_window(win)
            .map_err(|e| format!("map_window: {e}"))?;

        // Best-effort input grabs so Escape / clicks work cleanly without WM focus stealing.
        let _ = ctx
            .conn
            .grab_keyboard(false, win, CURRENT_TIME, GrabMode::ASYNC, GrabMode::ASYNC);
        let _ = ctx.conn.grab_pointer(
            false,
            win,
            EventMask::BUTTON_PRESS | EventMask::BUTTON_RELEASE | EventMask::POINTER_MOTION,
            GrabMode::ASYNC,
            GrabMode::ASYNC,
            NONE,
            NONE,
            CURRENT_TIME,
        );
        ctx.conn.flush().map_err(|e| format!("flush: {e}"))?;

        Ok(Self {
            ctx,
            win,
            gc,
            width,
            height,
        })
    }

    /// Blits a full BGRX framebuffer to the overlay window in safe X11 request chunks.
    pub fn blit_bgrx(&self, buf: &[u8]) -> Result<(), String> {
        let row_bytes = self.width as usize * 4;
        if row_bytes == 0 || buf.len() < row_bytes * self.height as usize {
            return Ok(());
        }
        let max_bytes = self.ctx.conn.maximum_request_bytes().saturating_sub(64);
        let max_rows = (max_bytes / row_bytes).clamp(1, self.height as usize);
        let mut y = 0usize;
        while y < self.height as usize {
            let rows = (self.height as usize - y).min(max_rows);
            let start = y * row_bytes;
            let end = (y + rows) * row_bytes;
            self.ctx
                .conn
                .put_image(
                    ImageFormat::Z_PIXMAP,
                    self.win,
                    self.gc,
                    self.width,
                    rows as u16,
                    0,
                    y as i16,
                    0,
                    self.ctx.depth,
                    &buf[start..end],
                )
                .map_err(|e| format!("put_image: {e}"))?;
            y += rows;
        }
        self.ctx.conn.flush().map_err(|e| format!("flush: {e}"))
    }
}

impl Drop for OverlayWindow<'_> {
    fn drop(&mut self) {
        let _ = self.ctx.conn.ungrab_pointer(CURRENT_TIME);
        let _ = self.ctx.conn.ungrab_keyboard(CURRENT_TIME);
        let _ = self.ctx.conn.free_gc(self.gc);
        let _ = self.ctx.conn.destroy_window(self.win);
        let _ = self.ctx.conn.flush();
    }
}

// ---------------------------------------------------------------------------
// Minimal software drawing primitives on BGRX framebuffers (zero extra deps)
// ---------------------------------------------------------------------------

pub fn set_px(buf: &mut [u8], w: usize, h: usize, x: i32, y: i32, c: Rgb) {
    if x < 0 || y < 0 || x as usize >= w || y as usize >= h {
        return;
    }
    let i = (y as usize * w + x as usize) * 4;
    if i + 3 < buf.len() {
        buf[i] = c.b;
        buf[i + 1] = c.g;
        buf[i + 2] = c.r;
        buf[i + 3] = 255;
    }
}

pub fn blend_px(buf: &mut [u8], w: usize, h: usize, x: i32, y: i32, c: Rgb, alpha: u8) {
    if x < 0 || y < 0 || x as usize >= w || y as usize >= h {
        return;
    }
    let i = (y as usize * w + x as usize) * 4;
    if i + 3 >= buf.len() {
        return;
    }
    let a = alpha as u32;
    let inv = 255 - a;
    buf[i] = ((buf[i] as u32 * inv + c.b as u32 * a) / 255) as u8;
    buf[i + 1] = ((buf[i + 1] as u32 * inv + c.g as u32 * a) / 255) as u8;
    buf[i + 2] = ((buf[i + 2] as u32 * inv + c.r as u32 * a) / 255) as u8;
    buf[i + 3] = 255;
}

pub fn fill_rect(buf: &mut [u8], w: usize, h: usize, x: i32, y: i32, rw: i32, rh: i32, c: Rgb, alpha: u8) {
    let x0 = x.max(0);
    let y0 = y.max(0);
    let x1 = (x + rw).min(w as i32);
    let y1 = (y + rh).min(h as i32);
    for py in y0..y1 {
        for px in x0..x1 {
            if alpha == 255 {
                set_px(buf, w, h, px, py, c);
            } else {
                blend_px(buf, w, h, px, py, c, alpha);
            }
        }
    }
}

pub fn stroke_rect(buf: &mut [u8], w: usize, h: usize, x: i32, y: i32, rw: i32, rh: i32, c: Rgb) {
    if rw <= 0 || rh <= 0 {
        return;
    }
    for px in x..(x + rw) {
        set_px(buf, w, h, px, y, c);
        set_px(buf, w, h, px, y + rh - 1, c);
    }
    for py in y..(y + rh) {
        set_px(buf, w, h, x, py, c);
        set_px(buf, w, h, x + rw - 1, py, c);
    }
}

pub fn draw_line(buf: &mut [u8], w: usize, h: usize, mut x0: i32, mut y0: i32, x1: i32, y1: i32, c: Rgb) {
    let dx = (x1 - x0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let dy = -(y1 - y0).abs();
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    loop {
        set_px(buf, w, h, x0, y0, c);
        if x0 == x1 && y0 == y1 {
            break;
        }
        let e2 = 2 * err;
        if e2 >= dy {
            err += dy;
            x0 += sx;
        }
        if e2 <= dx {
            err += dx;
            y0 += sy;
        }
    }
}

/// Compact 5x7 ASCII bitmap font (uppercase/digits/punctuation; lowercase folds to uppercase).
fn glyph_5x7(ch: char) -> [u8; 7] {
    match ch.to_ascii_uppercase() {
        'A' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'B' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        'C' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
        'D' => [0x1C, 0x12, 0x11, 0x11, 0x11, 0x12, 0x1C],
        'E' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
        'F' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
        'G' => [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0F],
        'H' => [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'I' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        'J' => [0x07, 0x02, 0x02, 0x02, 0x12, 0x12, 0x0C],
        'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
        'M' => [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
        'N' => [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11],
        'O' => [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'P' => [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
        'Q' => [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D],
        'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
        'S' => [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
        'T' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04],
        'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x1B, 0x11],
        'X' => [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11],
        'Y' => [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04],
        'Z' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F],
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x06, 0x08, 0x10, 0x1F],
        '3' => [0x1E, 0x01, 0x01, 0x0E, 0x01, 0x01, 0x1E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '6' => [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
        '#' => [0x0A, 0x0A, 0x1F, 0x0A, 0x1F, 0x0A, 0x0A],
        ':' => [0x00, 0x04, 0x04, 0x00, 0x04, 0x04, 0x00],
        '.' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x0C, 0x0C],
        ',' => [0x00, 0x00, 0x00, 0x00, 0x04, 0x04, 0x08],
        '-' => [0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00],
        '+' => [0x00, 0x04, 0x04, 0x1F, 0x04, 0x04, 0x00],
        '/' => [0x01, 0x02, 0x02, 0x04, 0x08, 0x08, 0x10],
        '(' => [0x02, 0x04, 0x08, 0x08, 0x08, 0x04, 0x02],
        ')' => [0x08, 0x04, 0x02, 0x02, 0x02, 0x04, 0x08],
        '%' => [0x18, 0x19, 0x02, 0x04, 0x08, 0x13, 0x03],
        '_' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x1F],
        '>' => [0x10, 0x08, 0x04, 0x02, 0x04, 0x08, 0x10],
        _ => [0x00; 7],
    }
}

pub fn draw_text(buf: &mut [u8], w: usize, h: usize, x: i32, y: i32, text: &str, c: Rgb, scale: i32) {
    let s = scale.max(1);
    let mut cx = x;
    for ch in text.chars() {
        let rows = glyph_5x7(ch);
        for (ry, row) in rows.iter().enumerate() {
            for rx in 0..5 {
                if (row >> (4 - rx)) & 1 == 1 {
                    fill_rect(
                        buf,
                        w,
                        h,
                        cx + rx * s,
                        y + ry as i32 * s,
                        s,
                        s,
                        c,
                        255,
                    );
                }
            }
        }
        cx += 6 * s;
    }
}
