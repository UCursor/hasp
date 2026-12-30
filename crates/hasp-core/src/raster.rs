//! Fast pure-Rust SDF rasterizer with corner-only squircles, interior scanline fast paths,
//! crisp 2x supersampled geometric icons, and monochrome border beams.
//! Portions adapted from mrpicker (c) 2026 MrNizzy, MIT.

use crate::color_core::Rgb;

/// Top-down 32-bit BGRA pixel buffer (straight alpha).
#[derive(Debug, Clone)]
pub struct Canvas {
    width: i32,
    height: i32,
    pixels: Vec<u8>,
}

#[inline(always)]
fn cov(distance: f32) -> f32 {
    (0.5 - distance).clamp(0.0, 1.0)
}

/// Fast Euclidean rounded-box SDF (zero `powf` calls).
#[inline(always)]
fn rounded_rect_sdf(px: f32, py: f32, cx: f32, cy: f32, hw: f32, hh: f32, r: f32) -> f32 {
    let qx = (px - cx).abs() - (hw - r);
    let qy = (py - cy).abs() - (hh - r);
    if qx <= 0.0 && qy <= 0.0 {
        return qx.max(qy) - r;
    }
    let ox = qx.max(0.0);
    let oy = qy.max(0.0);
    (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - r
}

/// Ultra-fast smooth squircle SDF approximation using pure multiplication (`sqrt` only in corners).
#[inline(always)]
fn squircle_sdf(px: f32, py: f32, cx: f32, cy: f32, hw: f32, hh: f32, r: f32) -> f32 {
    let r = r.clamp(0.0, hw.min(hh));
    if r <= 0.5 {
        return rounded_rect_sdf(px, py, cx, cy, hw, hh, 0.0);
    }
    let dx = (px - cx).abs() - (hw - r);
    let dy = (py - cy).abs() - (hh - r);
    if dx <= 0.0 || dy <= 0.0 {
        return dx.max(dy) - r;
    }
    // Blend Euclidean L2 and L4 using fast multiplication + single sqrt (matches continuous squircle!).
    let d2 = dx * dx + dy * dy;
    let l2 = d2.sqrt();
    let x4 = (dx * dx) * (dx * dx);
    let y4 = (dy * dy) * (dy * dy);
    let l4 = (x4 + y4).sqrt().sqrt();
    (l2 * 0.45 + l4 * 0.55) - r
}

#[inline(always)]
fn segment_dist(px: f32, py: f32, x0: f32, y0: f32, x1: f32, y1: f32) -> f32 {
    let vx = x1 - x0;
    let vy = y1 - y0;
    let wx = px - x0;
    let wy = py - y0;
    let len2 = vx * vx + vy * vy;
    if len2 <= 1e-6 {
        return (wx * wx + wy * wy).sqrt();
    }
    let t = ((wx * vx + wy * vy) / len2).clamp(0.0, 1.0);
    let dx = wx - vx * t;
    let dy = wy - vy * t;
    (dx * dx + dy * dy).sqrt()
}

/// Mathematically exact premultiplied Porter-Duff `source-over`.
/// Zero un-premultiply halos or weird outlines on translucent Mica/Acrylic/Glass!
#[inline(always)]
fn blend_premul(dst: [u8; 4], sb: f32, sg: f32, sr: f32, sa: f32) -> [u8; 4] {
    if sa <= 0.001 {
        return dst;
    }
    if sa >= 0.999 {
        return [
            sb.clamp(0.0, 255.0) as u8,
            sg.clamp(0.0, 255.0) as u8,
            sr.clamp(0.0, 255.0) as u8,
            255,
        ];
    }
    let inv = 1.0 - sa;
    let da = dst[3] as f32;
    let out_a = sa * 255.0 + da * inv;
    [
        (sb + dst[0] as f32 * inv).clamp(0.0, 255.0) as u8,
        (sg + dst[1] as f32 * inv).clamp(0.0, 255.0) as u8,
        (sr + dst[2] as f32 * inv).clamp(0.0, 255.0) as u8,
        out_a.clamp(0.0, 255.0) as u8,
    ]
}

impl Canvas {
    pub fn new(width: i32, height: i32, bg: Rgb) -> Self {
        let w = width.max(0);
        let h = height.max(0);
        let mut pixels = vec![0u8; w as usize * h as usize * 4];
        let pat = [bg.b, bg.g, bg.r, 255];
        for px in pixels.as_chunks_mut::<4>().0 {
            *px = pat;
        }
        Self { width: w, height: h, pixels }
    }

    pub fn transparent(width: i32, height: i32) -> Self {
        let w = width.max(0);
        let h = height.max(0);
        Self {
            width: w,
            height: h,
            pixels: vec![0u8; w as usize * h as usize * 4],
        }
    }

    pub fn clear(&mut self, bg: Rgb) {
        let pat = [bg.b, bg.g, bg.r, 255];
        for px in self.pixels.as_chunks_mut::<4>().0 {
            *px = pat;
        }
    }

    /// Fills the whole canvas with an exact premultiplied BGRA color (for DWM Mica/Acrylic glass).
    pub fn clear_rgba(&mut self, bg: Rgb, alpha: u8) {
        let a = alpha as u32;
        let pat = [
            ((bg.b as u32 * a + 127) / 255) as u8,
            ((bg.g as u32 * a + 127) / 255) as u8,
            ((bg.r as u32 * a + 127) / 255) as u8,
            alpha,
        ];
        for px in self.pixels.as_chunks_mut::<4>().0 {
            *px = pat;
        }
    }

    /// Sets a rectangular region directly to an exact premultiplied BGRA color (for sidebar/content zones).
    pub fn set_rect_rgba(&mut self, x: i32, y: i32, w: i32, h: i32, color: Rgb, alpha: u8) {
        if w <= 0 || h <= 0 {
            return;
        }
        let x0 = x.max(0);
        let y0 = y.max(0);
        let x1 = x.saturating_add(w).min(self.width);
        let y1 = y.saturating_add(h).min(self.height);
        let a = alpha as u32;
        let pat = [
            ((color.b as u32 * a + 127) / 255) as u8,
            ((color.g as u32 * a + 127) / 255) as u8,
            ((color.r as u32 * a + 127) / 255) as u8,
            alpha,
        ];
        for py in y0..y1 {
            let row = py as usize * self.width as usize * 4;
            for px in x0..x1 {
                let i = row + px as usize * 4;
                self.pixels[i..i + 4].copy_from_slice(&pat);
            }
        }
    }

    pub fn clear_transparent(&mut self) {
        self.pixels.fill(0);
    }

    pub fn resize_if_needed(&mut self, width: i32, height: i32) {
        let w = width.max(0);
        let h = height.max(0);
        if self.width != w || self.height != h {
            self.width = w;
            self.height = h;
            self.pixels.resize(w as usize * h as usize * 4, 0);
        }
    }

    pub fn width(&self) -> i32 {
        self.width
    }

    pub fn height(&self) -> i32 {
        self.height
    }

    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    pub fn pixels_mut(&mut self) -> &mut [u8] {
        &mut self.pixels
    }

    pub fn into_pixels(self) -> Vec<u8> {
        self.pixels
    }

    #[inline(always)]
    pub fn set_opaque(&mut self, x: i32, y: i32, c: Rgb) {
        if x < 0 || y < 0 || x >= self.width || y >= self.height {
            return;
        }
        let idx = (y as usize * self.width as usize + x as usize) * 4;
        self.pixels[idx] = c.b;
        self.pixels[idx + 1] = c.g;
        self.pixels[idx + 2] = c.r;
        self.pixels[idx + 3] = 255;
    }

    #[inline(always)]
    pub fn blend_px(&mut self, x: i32, y: i32, color: Rgb, alpha: f32) {
        if alpha <= 0.001 || x < 0 || y < 0 || x >= self.width || y >= self.height {
            return;
        }
        let a = alpha.clamp(0.0, 1.0);
        let idx = (y as usize * self.width as usize + x as usize) * 4;
        let dst = [
            self.pixels[idx],
            self.pixels[idx + 1],
            self.pixels[idx + 2],
            self.pixels[idx + 3],
        ];
        let out = blend_premul(
            dst,
            color.b as f32 * a,
            color.g as f32 * a,
            color.r as f32 * a,
            a,
        );
        self.pixels[idx..idx + 4].copy_from_slice(&out);
    }

    pub fn premultiply_alpha(&mut self) {
        for px in self.pixels.as_chunks_mut::<4>().0 {
            let a = px[3] as u32;
            if a == 255 {
                continue;
            }
            if a == 0 {
                px[0] = 0;
                px[1] = 0;
                px[2] = 0;
            } else {
                px[0] = ((px[0] as u32 * a + 127) / 255) as u8;
                px[1] = ((px[1] as u32 * a + 127) / 255) as u8;
                px[2] = ((px[2] as u32 * a + 127) / 255) as u8;
            }
        }
    }

    pub fn fill_rect(&mut self, x: i32, y: i32, w: i32, h: i32, color: Rgb) {
        if w <= 0 || h <= 0 {
            return;
        }
        let x0 = x.max(0);
        let y0 = y.max(0);
        let x1 = x.saturating_add(w).min(self.width);
        let y1 = y.saturating_add(h).min(self.height);
        let pat = [color.b, color.g, color.r, 255];
        for py in y0..y1 {
            let row = py as usize * self.width as usize * 4;
            for px in x0..x1 {
                let i = row + px as usize * 4;
                self.pixels[i..i + 4].copy_from_slice(&pat);
            }
        }
    }

    pub fn fill_rect_alpha(&mut self, x: i32, y: i32, w: i32, h: i32, color: Rgb, alpha: f32) {
        if w <= 0 || h <= 0 || alpha <= 0.001 {
            return;
        }
        if alpha >= 0.999 {
            self.fill_rect(x, y, w, h, color);
            return;
        }
        let x0 = x.max(0) as usize;
        let y0 = y.max(0) as usize;
        let x1 = x.saturating_add(w).min(self.width).max(0) as usize;
        let y1 = y.saturating_add(h).min(self.height).max(0) as usize;
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        // Fast integer Porter-Duff source-over hoisted out of inner loop.
        let sa = (alpha.clamp(0.0, 1.0) * 255.0).round() as u32;
        let inv = 255 - sa;
        let sb = color.b as u32 * sa;
        let sg = color.g as u32 * sa;
        let sr = color.r as u32 * sa;
        let stride = self.width as usize * 4;
        for py in y0..y1 {
            let row = py * stride;
            let row_slice = &mut self.pixels[row + x0 * 4..row + x1 * 4];
            for px in row_slice.as_chunks_mut::<4>().0 {
                px[0] = ((sb + px[0] as u32 * inv + 127) / 255) as u8;
                px[1] = ((sg + px[1] as u32 * inv + 127) / 255) as u8;
                px[2] = ((sr + px[2] as u32 * inv + 127) / 255) as u8;
                px[3] = ((sa * 255 + px[3] as u32 * inv + 127) / 255) as u8;
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn fill_squircle(
        &mut self,
        left: i32,
        top: i32,
        width: i32,
        height: i32,
        radius: f32,
        fill: Rgb,
        border: Option<(Rgb, f32)>,
    ) {
        self.fill_squircle_alpha(left, top, width, height, radius, fill, 1.0, border);
    }

    /// Ultra-fast squircle fill: solid scanline fill in interior, SDF only along border/corners!
    #[allow(clippy::too_many_arguments)]
    pub fn fill_squircle_alpha(
        &mut self,
        left: i32,
        top: i32,
        width: i32,
        height: i32,
        radius: f32,
        fill: Rgb,
        fill_alpha: f32,
        border: Option<(Rgb, f32)>,
    ) {
        if width <= 0 || height <= 0 {
            return;
        }
        let hw = width as f32 * 0.5;
        let hh = height as f32 * 0.5;
        let cx = left as f32 + hw;
        let cy = top as f32 + hh;
        let r = radius.max(0.0).min(hw.min(hh));
        let bw = border.map(|(_, w)| w.max(0.0)).unwrap_or(0.0);
        let inset = (r.ceil() as i32 + bw.ceil() as i32 + 1).min(width / 2).min(height / 2);

        let x0 = left.max(0);
        let y0 = top.max(0);
        let x1 = left.saturating_add(width).min(self.width);
        let y1 = top.saturating_add(height).min(self.height);
        let fa_clamped = fill_alpha.clamp(0.0, 1.0);
        let pat = [fill.b, fill.g, fill.r, 255];

        let safe_x0 = (left + inset).max(x0);
        let safe_x1 = (left + width - inset).min(x1);
        let safe_y0 = (top + inset).max(y0);
        let safe_y1 = (top + height - inset).min(y1);

        let is_opaque = fa_clamped >= 0.999;
        let eval = |canvas: &mut Canvas, x: i32, y: i32| {
            let d = squircle_sdf(x as f32 + 0.5, y as f32 + 0.5, cx, cy, hw, hh, r);
            let outer = cov(d);
            if outer <= 0.001 {
                return;
            }
            match border {
                Some((bc, bwid)) if bwid > 0.0 => {
                    let inner = cov(d + bwid).min(outer);
                    let ring = (outer - inner).max(0.0);
                    let fa = inner * fa_clamped;
                    let out_a = ring + fa;
                    if out_a <= 0.001 {
                        return;
                    }
                    let idx = (y as usize * canvas.width as usize + x as usize) * 4;
                    let dst = [
                        canvas.pixels[idx],
                        canvas.pixels[idx + 1],
                        canvas.pixels[idx + 2],
                        canvas.pixels[idx + 3],
                    ];
                    let out = blend_premul(
                        dst,
                        bc.b as f32 * ring + fill.b as f32 * fa,
                        bc.g as f32 * ring + fill.g as f32 * fa,
                        bc.r as f32 * ring + fill.r as f32 * fa,
                        out_a,
                    );
                    canvas.pixels[idx..idx + 4].copy_from_slice(&out);
                }
                _ => canvas.blend_px(x, y, fill, outer * fa_clamped),
            }
        };

        for y in y0..y1 {
            if y >= safe_y0 && y < safe_y1 && safe_x0 < safe_x1 {
                // Fast scanline edges + straight interior blit!
                for x in x0..safe_x0 {
                    eval(self, x, y);
                }
                if is_opaque {
                    let row = y as usize * self.width as usize * 4;
                    for x in safe_x0..safe_x1 {
                        let i = row + x as usize * 4;
                        self.pixels[i..i + 4].copy_from_slice(&pat);
                    }
                } else {
                    for x in safe_x0..safe_x1 {
                        self.blend_px(x, y, fill, fa_clamped);
                    }
                }
                for x in safe_x1..x1 {
                    eval(self, x, y);
                }
            } else {
                for x in x0..x1 {
                    eval(self, x, y);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn stroke_squircle(
        &mut self,
        left: i32,
        top: i32,
        width: i32,
        height: i32,
        radius: f32,
        border_width: f32,
        color: Rgb,
        alpha: f32,
    ) {
        if width <= 0 || height <= 0 || border_width <= 0.0 || alpha <= 0.001 {
            return;
        }
        let hw = width as f32 * 0.5;
        let hh = height as f32 * 0.5;
        let cx = left as f32 + hw;
        let cy = top as f32 + hh;
        let r = radius.max(0.0).min(hw.min(hh));
        let inset = (r.ceil() as i32 + border_width.ceil() as i32 + 2).min(width / 2).min(height / 2);
        let x0 = left.max(0);
        let y0 = top.max(0);
        let x1 = left.saturating_add(width).min(self.width);
        let y1 = top.saturating_add(height).min(self.height);
        let sx0 = (left + inset).max(x0);
        let sx1 = (left + width - inset).min(x1);
        let sy0 = (top + inset).max(y0);
        let sy1 = (top + height - inset).min(y1);

        for y in y0..y1 {
            if y >= sy0 && y < sy1 && sx0 < sx1 {
                for x in (x0..sx0).chain(sx1..x1) {
                    let d = squircle_sdf(x as f32 + 0.5, y as f32 + 0.5, cx, cy, hw, hh, r);
                    let ring = (cov(d) - cov(d + border_width)).max(0.0);
                    if ring > 0.001 {
                        self.blend_px(x, y, color, ring * alpha);
                    }
                }
            } else {
                for x in x0..x1 {
                    let d = squircle_sdf(x as f32 + 0.5, y as f32 + 0.5, cx, cy, hw, hh, r);
                    let ring = (cov(d) - cov(d + border_width)).max(0.0);
                    if ring > 0.001 {
                        self.blend_px(x, y, color, ring * alpha);
                    }
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn stroke_squircle_beam(
        &mut self,
        left: i32,
        top: i32,
        width: i32,
        height: i32,
        radius: f32,
        phase: f32,
        color: Rgb,
        peak_alpha: f32,
    ) {
        if width <= 0 || height <= 0 || peak_alpha <= 0.001 {
            return;
        }
        let hw = width as f32 * 0.5;
        let hh = height as f32 * 0.5;
        let cx = left as f32 + hw;
        let cy = top as f32 + hh;
        let r = radius.max(0.0).min(hw.min(hh));
        let inset = (r.ceil() as i32 + 3).min(width / 2).min(height / 2);
        let x0 = left.max(0);
        let y0 = top.max(0);
        let x1 = left.saturating_add(width).min(self.width);
        let y1 = top.saturating_add(height).min(self.height);
        let sx0 = (left + inset).max(x0);
        let sx1 = (left + width - inset).min(x1);
        let sy0 = (top + inset).max(y0);
        let sy1 = (top + height - inset).min(y1);
        let tau = std::f32::consts::TAU;
        let head = phase.rem_euclid(1.0) * tau;

        let mut eval = |x: i32, y: i32| {
            let py = y as f32 + 0.5;
            let px = x as f32 + 0.5;
            let d = squircle_sdf(px, py, cx, cy, hw, hh, r);
            let ring = (cov(d) - cov(d + 1.5)).max(0.0);
            if ring <= 0.001 {
                return;
            }
            let ang = (py - cy).atan2(px - cx).rem_euclid(tau);
            let diff = (head - ang).rem_euclid(tau);
            if diff < 1.35 {
                let u = 1.0 - diff / 1.35;
                self.blend_px(x, y, color, ring * u * u * peak_alpha);
            }
        };

        for y in y0..y1 {
            if y >= sy0 && y < sy1 && sx0 < sx1 {
                for x in (x0..sx0).chain(sx1..x1) {
                    eval(x, y);
                }
            } else {
                for x in x0..x1 {
                    eval(x, y);
                }
            }
        }
    }

    pub fn fill_circle_aa(&mut self, cx: f32, cy: f32, radius: f32, color: Rgb, alpha: f32) {
        if radius <= 0.0 || alpha <= 0.001 {
            return;
        }
        let x0 = (cx - radius - 1.5).floor().max(0.0) as i32;
        let y0 = (cy - radius - 1.5).floor().max(0.0) as i32;
        let x1 = (cx + radius + 1.5).ceil().min(self.width as f32) as i32;
        let y1 = (cy + radius + 1.5).ceil().min(self.height as f32) as i32;
        for y in y0..y1 {
            let dy = (y as f32 + 0.5) - cy;
            for x in x0..x1 {
                let dx = (x as f32 + 0.5) - cx;
                let c = cov((dx * dx + dy * dy).sqrt() - radius);
                if c > 0.001 {
                    self.blend_px(x, y, color, c * alpha);
                }
            }
        }
    }

    pub fn stroke_circle_aa(
        &mut self,
        cx: f32,
        cy: f32,
        radius: f32,
        thickness: f32,
        color: Rgb,
        alpha: f32,
    ) {
        if radius <= 0.0 || thickness <= 0.0 || alpha <= 0.001 {
            return;
        }
        let ht = thickness * 0.5;
        let x0 = (cx - radius - ht - 1.5).floor().max(0.0) as i32;
        let y0 = (cy - radius - ht - 1.5).floor().max(0.0) as i32;
        let x1 = (cx + radius + ht + 1.5).ceil().min(self.width as f32) as i32;
        let y1 = (cy + radius + ht + 1.5).ceil().min(self.height as f32) as i32;
        for y in y0..y1 {
            let dy = (y as f32 + 0.5) - cy;
            for x in x0..x1 {
                let dx = (x as f32 + 0.5) - cx;
                let d = ((dx * dx + dy * dy).sqrt() - radius).abs() - ht;
                let c = cov(d);
                if c > 0.001 {
                    self.blend_px(x, y, color, c * alpha);
                }
            }
        }
    }

    /// Smooth clockwise circular arc (starting at 12 o'clock / `-PI/2`).
    #[allow(clippy::too_many_arguments)]
    pub fn stroke_arc_aa(
        &mut self,
        cx: f32,
        cy: f32,
        radius: f32,
        thickness: f32,
        fraction: f32,
        color: Rgb,
        alpha: f32,
    ) {
        let f = fraction.clamp(0.0, 1.0);
        if f <= 0.001 || radius <= 0.0 || alpha <= 0.001 {
            return;
        }
        let ht = thickness * 0.5;
        let x0 = (cx - radius - ht - 1.5).floor().max(0.0) as i32;
        let y0 = (cy - radius - ht - 1.5).floor().max(0.0) as i32;
        let x1 = (cx + radius + ht + 1.5).ceil().min(self.width as f32) as i32;
        let y1 = (cy + radius + ht + 1.5).ceil().min(self.height as f32) as i32;
        let sweep = f * std::f32::consts::TAU;
        for y in y0..y1 {
            let dy = (y as f32 + 0.5) - cy;
            for x in x0..x1 {
                let dx = (x as f32 + 0.5) - cx;
                let d = ((dx * dx + dy * dy).sqrt() - radius).abs() - ht;
                let c = cov(d);
                if c <= 0.001 {
                    continue;
                }
                let ang = (dy.atan2(dx) + std::f32::consts::FRAC_PI_2).rem_euclid(std::f32::consts::TAU);
                if ang <= sweep {
                    self.blend_px(x, y, color, c * alpha);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_line_aa(
        &mut self,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        thickness: f32,
        color: Rgb,
        alpha: f32,
    ) {
        if thickness <= 0.0 || alpha <= 0.001 {
            return;
        }
        let ht = thickness * 0.5;
        let min_x = (x0.min(x1) - ht - 1.5).floor().max(0.0) as i32;
        let min_y = (y0.min(y1) - ht - 1.5).floor().max(0.0) as i32;
        let max_x = (x0.max(x1) + ht + 1.5).ceil().min(self.width as f32) as i32;
        let max_y = (y0.max(y1) + ht + 1.5).ceil().min(self.height as f32) as i32;
        for y in min_y..max_y {
            let py = y as f32 + 0.5;
            for x in min_x..max_x {
                let px = x as f32 + 0.5;
                let d = segment_dist(px, py, x0, y0, x1, y1) - ht;
                let c = cov(d);
                if c > 0.001 {
                    self.blend_px(x, y, color, c * alpha);
                }
            }
        }
    }

    /// Draws a glossy frosted-glass squircle badge matching the `hasp` main logo style:
    /// vertical color gradient, subtle diagonal sheen, glossy white rim highlight,
    /// and a soft embossed translucent white tool glyph centered inside.
    pub fn draw_hasp_badge(
        &mut self,
        x: i32,
        y: i32,
        size: i32,
        kind: IconKind,
        top_col: Rgb,
        bot_col: Rgb,
    ) {
        if size <= 4 {
            return;
        }
        let w = size as f32;
        let h = size as f32;
        let r = (w * 0.27).max(2.5);
        let cx = x as f32 + w * 0.5;
        let cy = y as f32 + h * 0.5;
        let hw = w * 0.5;
        let hh = h * 0.5;

        let min_x = (x - 1).max(0);
        let min_y = (y - 1).max(0);
        let max_x = (x + size + 1).min(self.width);
        let max_y = (y + size + 1).min(self.height);

        for py in min_y..max_y {
            let fy = py as f32 + 0.5;
            let ty = ((fy - y as f32) / h).clamp(0.0, 1.0);
            let row_base = Rgb::new(
                (top_col.r as f32 + (bot_col.r as f32 - top_col.r as f32) * ty).round() as u8,
                (top_col.g as f32 + (bot_col.g as f32 - top_col.g as f32) * ty).round() as u8,
                (top_col.b as f32 + (bot_col.b as f32 - top_col.b as f32) * ty).round() as u8,
            );
            for px in min_x..max_x {
                let fx = px as f32 + 0.5;
                let tx = ((fx - x as f32) / w).clamp(0.0, 1.0);
                let d = squircle_sdf(fx, fy, cx, cy, hw, hh, r);
                let fill_a = cov(d);
                if fill_a > 0.001 {
                    // Subtle glossy sheen toward top-left (matches `hasp` SVG feel).
                    let sheen = ((1.0 - (tx * 0.55 + ty * 0.85)).max(0.0)).powf(1.8) * 0.16;
                    let col = crate::color_core::blend_over_rgb(row_base, Rgb::WHITE, sheen);
                    self.blend_px(px, py, col, fill_a);

                    // Diagonal glossy rim highlight along the inner 1px edge.
                    let rim = cov((d + 0.55).abs() - 0.55);
                    if rim > 0.001 {
                        let rim_diag = (1.0 - (tx * 0.55 + ty * 0.55)).clamp(0.12, 1.0);
                        self.blend_px(px, py, Rgb::WHITE, rim * fill_a * 0.55 * rim_diag);
                    }
                }
            }
        }

        // Embossed frosted-white glyph inside (tiny soft shadow for depth).
        let glyph_sz = (w * 0.56).max(9.0);
        self.draw_icon(kind, cx + 0.45, cy + 0.65, glyph_sz, Rgb::BLACK, 0.14);
        self.draw_icon(kind, cx, cy, glyph_sz, Rgb::WHITE, 0.92);
    }

    /// Razor-sharp geometric icons with balanced stroke weight and clean premultiplied AA.
    pub fn draw_icon(&mut self, kind: IconKind, cx: f32, cy: f32, size: f32, color: Rgb, alpha: f32) {
        let s = size * 0.5;
        let t = (size * 0.095).max(1.1);
        match kind {
            IconKind::Picker => {
                // Classic unmistakable angled pipette / eyedropper:
                // rubber bulb top-right, collar bar, slender tube, sharp tip bottom-left.
                self.fill_circle_aa(cx + s * 0.44, cy - s * 0.44, s * 0.30, color, alpha);
                self.draw_line_aa(cx + s * 0.08, cy - s * 0.52, cx + s * 0.52, cy - s * 0.08, t * 1.15, color, alpha);
                self.draw_line_aa(cx + s * 0.24, cy - s * 0.24, cx - s * 0.46, cy + s * 0.46, t * 1.35, color, alpha);
                self.draw_line_aa(cx - s * 0.46, cy + s * 0.46, cx - s * 0.72, cy + s * 0.72, t * 0.78, color, alpha);
                self.fill_circle_aa(cx - s * 0.72, cy + s * 0.72, t * 0.42, color, alpha);
            }
            IconKind::Ruler => {
                // Crisp horizontal ruler body with balanced top ticks.
                let l = (cx - s * 0.76).round() as i32;
                let tp = (cy - s * 0.34).round() as i32;
                let rw = (s * 1.52).round() as i32;
                let rh = (s * 0.68).round() as i32;
                self.stroke_squircle(l, tp, rw, rh, 2.2, t, color, alpha);
                let top_y = cy - s * 0.34;
                self.draw_line_aa(cx - s * 0.42, top_y, cx - s * 0.42, top_y + s * 0.30, t * 0.9, color, alpha);
                self.draw_line_aa(cx, top_y, cx, top_y + s * 0.40, t * 0.95, color, alpha);
                self.draw_line_aa(cx + s * 0.42, top_y, cx + s * 0.42, top_y + s * 0.30, t * 0.9, color, alpha);
            }
            IconKind::Zoom => {
                // Crisp magnifier lens with centered `+` plus handle.
                let lx = cx - s * 0.14;
                let ly = cy - s * 0.14;
                self.stroke_circle_aa(lx, ly, s * 0.56, t, color, alpha);
                let arm = s * 0.24;
                self.draw_line_aa(lx - arm, ly, lx + arm, ly, t * 0.9, color, alpha);
                self.draw_line_aa(lx, ly - arm, lx, ly + arm, t * 0.9, color, alpha);
                self.draw_line_aa(lx + s * 0.40, ly + s * 0.40, cx + s * 0.78, cy + s * 0.78, t * 1.2, color, alpha);
            }
            IconKind::Pin => {
                // Crisp angled pushpin glyph (unmistakable at 14px-18px everywhere).
                self.fill_circle_aa(cx + s * 0.36, cy - s * 0.36, s * 0.28, color, alpha);
                self.draw_line_aa(cx + s * 0.02, cy - s * 0.44, cx + s * 0.44, cy - s * 0.02, t * 1.15, color, alpha);
                self.draw_line_aa(cx - s * 0.14, cy - s * 0.16, cx + s * 0.16, cy + s * 0.14, t * 1.05, color, alpha);
                self.draw_line_aa(cx, cy, cx - s * 0.66, cy + s * 0.66, t * 1.15, color, alpha);
            }
            IconKind::Info => {
                self.stroke_circle_aa(cx, cy, s * 0.70, t, color, alpha);
                self.fill_circle_aa(cx, cy - s * 0.28, (t * 0.58).max(0.9), color, alpha);
                self.draw_line_aa(cx, cy - s * 0.02, cx, cy + s * 0.36, t, color, alpha);
            }
            IconKind::Palette => {
                let l = (cx - s * 0.62).round() as i32;
                let tp = (cy - s * 0.62).round() as i32;
                let sz = (s * 1.24).round() as i32;
                self.stroke_squircle(l, tp, sz, sz, 2.5, t, color, alpha);
                self.fill_circle_aa(cx - s * 0.22, cy - s * 0.18, s * 0.14, color, alpha);
                self.fill_circle_aa(cx + s * 0.22, cy - s * 0.18, s * 0.14, color, alpha * 0.72);
                self.fill_circle_aa(cx - s * 0.22, cy + s * 0.20, s * 0.14, color, alpha * 0.55);
                self.fill_circle_aa(cx + s * 0.22, cy + s * 0.20, s * 0.14, color, alpha * 0.92);
            }
            IconKind::Tools => {
                let l = (cx - s * 0.68).round() as i32;
                let tp = (cy - s * 0.68).round() as i32;
                let q = (s * 0.56).round() as i32;
                let gap = (s * 0.80).round() as i32;
                self.stroke_squircle(l, tp, q, q, 1.5, t, color, alpha);
                self.stroke_squircle(l + gap, tp, q, q, 1.5, t, color, alpha);
                self.stroke_squircle(l, tp + gap, q, q, 1.5, t, color, alpha);
                self.stroke_squircle(l + gap, tp + gap, q, q, 1.5, t, color, alpha);
            }
            IconKind::Launcher => {
                // Crisp bolt / command shortcut chevron.
                self.draw_line_aa(cx - s * 0.62, cy - s * 0.46, cx - s * 0.05, cy, t, color, alpha);
                self.draw_line_aa(cx - s * 0.62, cy + s * 0.46, cx - s * 0.05, cy, t, color, alpha);
                self.draw_line_aa(cx + s * 0.08, cy + s * 0.46, cx + s * 0.68, cy + s * 0.46, t, color, alpha);
            }
            IconKind::History => {
                self.stroke_circle_aa(cx, cy, s * 0.68, t, color, alpha);
                self.draw_line_aa(cx, cy - s * 0.36, cx, cy, t * 0.95, color, alpha);
                self.draw_line_aa(cx, cy, cx + s * 0.30, cy + s * 0.22, t * 0.95, color, alpha);
            }
            IconKind::Settings => {
                for (i, knob) in [-0.36_f32, 0.38, -0.08].iter().enumerate() {
                    let y = cy + (i as f32 - 1.0) * s * 0.56;
                    self.draw_line_aa(cx - s * 0.72, y, cx + s * 0.72, y, t * 0.8, color, alpha * 0.5);
                    self.fill_circle_aa(cx + knob * s, y, t * 1.12, color, alpha);
                }
            }
            IconKind::Search => {
                self.stroke_circle_aa(cx - s * 0.14, cy - s * 0.14, s * 0.52, t, color, alpha);
                self.draw_line_aa(cx + s * 0.24, cy + s * 0.24, cx + s * 0.74, cy + s * 0.74, t * 1.1, color, alpha);
            }
            IconKind::Trash => {
                self.draw_line_aa(cx - s * 0.62, cy - s * 0.42, cx + s * 0.62, cy - s * 0.42, t, color, alpha);
                self.draw_line_aa(cx - s * 0.44, cy - s * 0.42, cx - s * 0.34, cy + s * 0.64, t * 0.9, color, alpha);
                self.draw_line_aa(cx + s * 0.44, cy - s * 0.42, cx + s * 0.34, cy + s * 0.64, t * 0.9, color, alpha);
                self.draw_line_aa(cx - s * 0.34, cy + s * 0.64, cx + s * 0.34, cy + s * 0.64, t * 0.9, color, alpha);
            }
            IconKind::Folder => {
                let l = (cx - s * 0.74).round() as i32;
                let tp = (cy - s * 0.42).round() as i32;
                self.stroke_squircle(l, tp, (s * 1.48).round() as i32, (s * 1.0).round() as i32, 2.2, t * 0.9, color, alpha);
                self.draw_line_aa(cx - s * 0.64, cy - s * 0.42, cx - s * 0.10, cy - s * 0.42, t * 1.45, color, alpha);
            }
            IconKind::Globe => {
                self.stroke_circle_aa(cx, cy, s * 0.68, t * 0.9, color, alpha);
                self.draw_line_aa(cx - s * 0.64, cy, cx + s * 0.64, cy, t * 0.75, color, alpha);
                self.draw_line_aa(cx, cy - s * 0.64, cx, cy + s * 0.64, t * 0.75, color, alpha);
            }
            IconKind::App => {
                let l = (cx - s * 0.64).round() as i32;
                let tp = (cy - s * 0.64).round() as i32;
                let w = (s * 1.28).round() as i32;
                self.stroke_squircle(l, tp, w, w, 3.0, t * 0.95, color, alpha);
                self.fill_circle_aa(cx, cy, t * 0.9, color, alpha);
            }
            IconKind::Close => {
                self.draw_line_aa(cx - s * 0.56, cy - s * 0.56, cx + s * 0.56, cy + s * 0.56, t * 0.95, color, alpha);
                self.draw_line_aa(cx + s * 0.56, cy - s * 0.56, cx - s * 0.56, cy + s * 0.56, t * 0.95, color, alpha);
            }
            IconKind::Minimize => {
                self.draw_line_aa(cx - s * 0.58, cy + s * 0.12, cx + s * 0.58, cy + s * 0.12, t * 0.95, color, alpha);
            }
            IconKind::Clock => {
                self.stroke_circle_aa(cx, cy, s * 0.70, t * 0.95, color, alpha);
                self.draw_line_aa(cx, cy - s * 0.36, cx, cy, t * 0.95, color, alpha);
                self.draw_line_aa(cx, cy, cx + s * 0.28, cy + s * 0.14, t * 0.95, color, alpha);
            }
            IconKind::Code => {
                self.draw_line_aa(cx - s * 0.70, cy, cx - s * 0.30, cy - s * 0.42, t * 0.95, color, alpha);
                self.draw_line_aa(cx - s * 0.70, cy, cx - s * 0.30, cy + s * 0.42, t * 0.95, color, alpha);
                self.draw_line_aa(cx + s * 0.70, cy, cx + s * 0.30, cy - s * 0.42, t * 0.95, color, alpha);
                self.draw_line_aa(cx + s * 0.70, cy, cx + s * 0.30, cy + s * 0.42, t * 0.95, color, alpha);
            }
            IconKind::Image => {
                let l = (cx - s * 0.72).round() as i32;
                let tp = (cy - s * 0.58).round() as i32;
                self.stroke_squircle(l, tp, (s * 1.44).round() as i32, (s * 1.16).round() as i32, 2.5, t * 0.9, color, alpha);
                self.fill_circle_aa(cx - s * 0.30, cy - s * 0.18, s * 0.16, color, alpha);
                self.draw_line_aa(cx - s * 0.48, cy + s * 0.38, cx + s * 0.08, cy - s * 0.08, t * 0.9, color, alpha);
                self.draw_line_aa(cx + s * 0.08, cy - s * 0.08, cx + s * 0.52, cy + s * 0.38, t * 0.9, color, alpha);
            }
        }
    }

    /// Corner brackets (faithful port of React Bits `<Crosshair />` target lock!).
    #[allow(clippy::too_many_arguments)]
    pub fn draw_brackets_aa(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        thickness: f32,
        color: Rgb,
        alpha: f32,
    ) {
        let arm = 14.0_f32.min(w / 3.0).min(h / 3.0).max(4.0);
        let t = thickness.max(1.5);
        self.draw_line_aa(x, y + arm, x, y, t, color, alpha);
        self.draw_line_aa(x, y, x + arm, y, t, color, alpha);
        self.draw_line_aa(x + w - arm, y, x + w, y, t, color, alpha);
        self.draw_line_aa(x + w, y, x + w, y + arm, t, color, alpha);
        self.draw_line_aa(x + w, y + h - arm, x + w, y + h, t, color, alpha);
        self.draw_line_aa(x + w, y + h, x + w - arm, y + h, t, color, alpha);
        self.draw_line_aa(x + arm, y + h, x, y + h, t, color, alpha);
        self.draw_line_aa(x, y + h, x, y + h - arm, t, color, alpha);
    }

    /// Expanding ease-out click pulse ring (faithful port of React Bits `<Crosshair />` clickPulse!).
    pub fn draw_pulse_ring(&mut self, cx: f32, cy: f32, age_norm: f32, thickness: f32, color: Rgb, opacity: f32) {
        if !(0.0..=1.0).contains(&age_norm) {
            return;
        }
        let eased = 1.0 - (1.0 - age_norm).powi(3);
        let r = 3.0 + 34.0 * eased;
        let a = (1.0 - age_norm).powi(2) * opacity;
        self.stroke_circle_aa(cx, cy, r, thickness.max(1.2), color, a);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IconKind {
    Picker,
    Ruler,
    Zoom,
    Pin,
    Launcher,
    History,
    Settings,
    Search,
    Trash,
    Folder,
    Globe,
    App,
    Info,
    Palette,
    Tools,
    Close,
    Minimize,
    Clock,
    Code,
    Image,
}
