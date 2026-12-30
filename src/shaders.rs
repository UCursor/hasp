//! Fast pure-Rust procedural OLED glass & shader effects (zero GPU driver / WebView deps).
//! Runs strictly on targeted bands/cards for buttery 60–144 FPS with <1% CPU.

use crate::color_core::Rgb;
use crate::raster::Canvas;

/// Subtle diagonal glass sheen + bright top Fresnel specular edge across a squircle/header band.
#[allow(clippy::too_many_arguments)]
pub fn apply_glass_sheen(
    canvas: &mut Canvas,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    is_dark: bool,
    strength: f32,
) {
    if w <= 0 || h <= 0 || strength <= 0.001 {
        return;
    }
    let cw = canvas.width();
    let ch = canvas.height();
    let x0 = x.max(0);
    let y0 = y.max(0);
    let x1 = x.saturating_add(w).min(cw);
    let y1 = y.saturating_add(h).min(ch);
    let inv_h = 1.0 / h.max(1) as f32;
    let inv_w = 1.0 / w.max(1) as f32;
    let tint = if is_dark { 255.0_f32 } else { 255.0_f32 };
    let px = canvas.pixels_mut();

    for py in y0..y1 {
        let fy = (py - y) as f32 * inv_h;
        // Soft vertical Fresnel fade from top edge.
        let top_falloff = (1.0 - fy).powi(3);
        let row = py as usize * cw as usize * 4;
        for px_i in x0..x1 {
            let fx = (px_i - x) as f32 * inv_w;
            // Diagonal caustic sheen + crisp top micro-rim.
            let diag = 1.0 - ((fx * 0.8 + fy * 0.5) - 0.35).abs() * 2.1;
            let sheen = (diag.max(0.0) * 0.045 + top_falloff * 0.04) * strength;
            let dither = (((px_i.wrapping_mul(374_761_393) ^ py.wrapping_mul(668_265_263)) & 255) as f32 / 255.0 - 0.5) * 0.9;
            if sheen <= 0.002 && py != y0 {
                continue;
            }
            let add = (sheen * tint + dither).max(0.0);
            let i = row + px_i as usize * 4;
            px[i] = (px[i] as f32 + add).min(255.0) as u8;
            px[i + 1] = (px[i + 1] as f32 + add).min(255.0) as u8;
            px[i + 2] = (px[i + 2] as f32 + add).min(255.0) as u8;
        }
    }
}

/// Animated monochrome specular ribbon that sweeps quickly across a tab bar or active card.
#[allow(clippy::too_many_arguments)]
pub fn apply_liquid_sweep(
    canvas: &mut Canvas,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    progress: f32,
    accent: Rgb,
    intensity: f32,
) {
    if !(0.0..=1.0).contains(&progress) || w <= 0 || h <= 0 || intensity <= 0.001 {
        return;
    }
    let cw = canvas.width();
    let ch = canvas.height();
    let x0 = x.max(0);
    let y0 = y.max(0);
    let x1 = x.saturating_add(w).min(cw);
    let y1 = y.saturating_add(h).min(ch);
    let center = x as f32 + (w as f32 + 160.0) * progress - 80.0;
    let inv_band = 1.0 / 64.0_f32;
    let fade = (progress * std::f32::consts::PI).sin().clamp(0.0, 1.0) * intensity;

    for py in y0..y1 {
        let slant = (py - y) as f32 * 0.45;
        let bx0 = ((center - slant - 64.0).floor() as i32).max(x0);
        let bx1 = ((center - slant + 64.0).ceil() as i32).min(x1);
        for px in bx0..bx1 {
            let d = (px as f32 + slant - center).abs() * inv_band;
            if d < 1.0 {
                let u = (1.0 - d) * (1.0 - d);
                canvas.blend_px(px, py, accent, u * fade * 0.16);
            }
        }
    }
}

/// Subtle radial glass lens rim + faint chromatic dispersion edge for the HyperZoom circle.
pub fn apply_lens_optics(
    canvas: &mut Canvas,
    cx: f32,
    cy: f32,
    radius: f32,
    border: Rgb,
) {
    let w = canvas.width();
    let h = canvas.height();
    let px = canvas.pixels_mut();
    let outer_r = radius;
    let inner_r = (radius - 14.0).max(0.0);

    for y in 0..h {
        let dy = y as f32 + 0.5 - cy;
        for x in 0..w {
            let dx = x as f32 + 0.5 - cx;
            let dist = (dx * dx + dy * dy).sqrt();
            if dist > outer_r + 1.5 {
                continue;
            }
            let i = (y as usize * w as usize + x as usize) * 4;
            if dist > inner_r {
                // Optical Fresnel edge brightening + faint top-left glass specular arc.
                let edge_t = ((dist - inner_r) / (outer_r - inner_r).max(1.0)).clamp(0.0, 1.0);
                let rim = edge_t * edge_t;
                let nx = dx / dist.max(1.0);
                let ny = dy / dist.max(1.0);
                let light = ((-nx * 0.65 - ny * 0.76).max(0.0)).powi(3);
                let boost = rim * 26.0 + light * rim * 68.0;
                // Subtle cool/warm chromatic dispersion right on the outermost 2.5px glass bevel!
                let ca = if dist > outer_r - 3.0 { edge_t * 14.0 } else { 0.0 };
                px[i] = (px[i] as f32 + boost + ca).min(255.0) as u8;
                px[i + 1] = (px[i + 1] as f32 + boost).min(255.0) as u8;
                px[i + 2] = (px[i + 2] as f32 + boost + ca * 0.4).min(255.0) as u8;
            }
            // Crisp hairline glass ring border.
            let bd = (dist - (outer_r - 1.0)).abs() - 0.8;
            let bc = (0.5 - bd).clamp(0.0, 1.0);
            if bc > 0.01 {
                let a = bc * 0.88;
                px[i] = ((px[i] as f32 * (1.0 - a)) + border.b as f32 * a).min(255.0) as u8;
                px[i + 1] = ((px[i + 1] as f32 * (1.0 - a)) + border.g as f32 * a).min(255.0) as u8;
                px[i + 2] = ((px[i + 2] as f32 * (1.0 - a)) + border.r as f32 * a).min(255.0) as u8;
            }
        }
    }
}
