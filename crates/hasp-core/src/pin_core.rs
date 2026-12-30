//! Pure-Rust core for Element Pin (`snag`-style UI feedback queue) in toolbx+.
//!
//! Zero external crates and zero network calls:
//! - Structured `<ui_feedback>` prompt formatter for AI coding agents (`Lean` | `Style`)
//! - Batch JSON persistence under `%LOCALAPPDATA%\toolbx-plus\pins\`
//! - Minimal pure-Rust RGBA PNG encoder (stored RFC 1951 deflate blocks + CRC32 + Adler32)

use crate::paths::local_data_dir;
use crate::json_mini::{JsonValue, parse as json_parse, stringify as json_stringify};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PinDensity {
    Lean,
    Style,
}

impl PinDensity {
    pub fn id(self) -> &'static str {
        match self {
            PinDensity::Lean => "lean",
            PinDensity::Style => "style",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            PinDensity::Lean => "Lean",
            PinDensity::Style => "Style",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "lean" => PinDensity::Lean,
            _ => PinDensity::Style,
        }
    }

    pub fn toggle(self) -> Self {
        match self {
            PinDensity::Lean => PinDensity::Style,
            PinDensity::Style => PinDensity::Lean,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PinItem {
    pub index: usize,
    pub note: String,
    pub app_name: String,
    pub control_type: String,
    pub class_name: String,
    pub automation_id: String,
    pub name: String,
    pub stack: Vec<String>,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub screenshot_path: Option<String>,
    pub visual_map: Option<String>,
}

impl PinItem {
    pub fn selector(&self) -> String {
        if !self.automation_id.trim().is_empty() {
            format!("uia#{}", self.automation_id.trim())
        } else if !self.class_name.trim().is_empty() {
            format!("uia.{}", self.class_name.trim())
        } else if !self.control_type.trim().is_empty() {
            format!("uia.{}", self.control_type.trim())
        } else {
            "uia.Control".to_string()
        }
    }

    pub fn short_label(&self) -> String {
        let name = self.name.trim();
        let ctrl = self.control_type.trim();
        if !name.is_empty() {
            let trunc: String = name.chars().take(24).collect();
            let more = if name.chars().count() > 24 { "…" } else { "" };
            if !ctrl.is_empty() {
                format!("{ctrl} · {trunc}{more}")
            } else {
                format!("{trunc}{more}")
            }
        } else if !self.automation_id.trim().is_empty() {
            format!("#{}", self.automation_id.trim().chars().take(22).collect::<String>())
        } else if !self.class_name.trim().is_empty() {
            self.class_name.trim().chars().take(22).collect()
        } else if !ctrl.is_empty() {
            ctrl.to_string()
        } else {
            "Element".to_string()
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PinBatch {
    pub pins: Vec<PinItem>,
}

pub fn pins_dir() -> Option<PathBuf> {
    local_data_dir().map(|d| d.join("pins"))
}

pub fn batch_file() -> Option<PathBuf> {
    pins_dir().map(|d| d.join("pins.json"))
}

pub fn load_batch(path: &Path) -> PinBatch {
    let Ok(raw) = fs::read_to_string(path) else {
        return PinBatch::default();
    };
    let Ok(val) = json_parse(&raw) else {
        return PinBatch::default();
    };
    let Some(arr) = val.get("pins").and_then(JsonValue::as_array) else {
        return PinBatch::default();
    };
    let mut pins = Vec::with_capacity(arr.len());
    for item in arr {
        let gs = |k: &str| item.get(k).and_then(JsonValue::as_str).unwrap_or_default().to_string();
        let gi = |k: &str| item.get(k).and_then(JsonValue::as_i64).unwrap_or(0) as i32;
        let stack = item.get("stack").and_then(JsonValue::as_array)
            .map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect())
            .unwrap_or_default();
        pins.push(PinItem {
            index: item.get("index").and_then(JsonValue::as_i64).unwrap_or(0).max(0) as usize,
            note: gs("note"),
            app_name: gs("app_name"),
            control_type: gs("control_type"),
            class_name: gs("class_name"),
            automation_id: gs("automation_id"),
            name: gs("name"),
            stack,
            x: gi("x"),
            y: gi("y"),
            width: gi("width"),
            height: gi("height"),
            screenshot_path: item.get("screenshot_path").and_then(JsonValue::as_str).map(String::from),
            visual_map: item.get("visual_map").and_then(JsonValue::as_str).map(String::from),
        });
    }
    PinBatch { pins }
}

pub fn save_batch(path: &Path, batch: &PinBatch) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut pins_arr = Vec::with_capacity(batch.pins.len());
    for it in &batch.pins {
        let mut m = BTreeMap::new();
        m.insert("index".into(), JsonValue::Num(it.index as f64));
        m.insert("note".into(), JsonValue::Str(it.note.clone()));
        m.insert("app_name".into(), JsonValue::Str(it.app_name.clone()));
        m.insert("control_type".into(), JsonValue::Str(it.control_type.clone()));
        m.insert("class_name".into(), JsonValue::Str(it.class_name.clone()));
        m.insert("automation_id".into(), JsonValue::Str(it.automation_id.clone()));
        m.insert("name".into(), JsonValue::Str(it.name.clone()));
        m.insert("stack".into(), JsonValue::Array(it.stack.iter().cloned().map(JsonValue::Str).collect()));
        m.insert("x".into(), JsonValue::Num(it.x as f64));
        m.insert("y".into(), JsonValue::Num(it.y as f64));
        m.insert("width".into(), JsonValue::Num(it.width as f64));
        m.insert("height".into(), JsonValue::Num(it.height as f64));
        m.insert("screenshot_path".into(), it.screenshot_path.clone().map(JsonValue::Str).unwrap_or(JsonValue::Null));
        m.insert("visual_map".into(), it.visual_map.clone().map(JsonValue::Str).unwrap_or(JsonValue::Null));
        pins_arr.push(JsonValue::Object(m));
    }
    let mut root = BTreeMap::new();
    root.insert("pins".into(), JsonValue::Array(pins_arr));
    let json = json_stringify(&JsonValue::Object(root));
    crate::paths::atomic_write(path, json.as_bytes())
}

pub fn clear_saved_pins(dir: &Path) {
    let json = dir.join("pins.json");
    let _ = fs::remove_file(json);
    if let Ok(rd) = fs::read_dir(dir) {
        for entry in rd.flatten() {
            let p = entry.path();
            if p.is_file()
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with("pin_") && (n.ends_with(".png") || n.ends_with(".uimap")))
            {
                let _ = fs::remove_file(p);
            }
        }
    }
}

fn xml_attr_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn xml_text_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Compact structured prompt block ready to paste into any AI coding agent.
pub fn format_agent_prompt(batch: &PinBatch, density: PinDensity) -> String {
    if batch.pins.is_empty() {
        return String::new();
    }
    let mut out = String::new();
    out.push_str(&format!("<ui_feedback count=\"{}\">\n", batch.pins.len()));
    for pin in &batch.pins {
        out.push_str(&format!(
            "  <pin id=\"{}\" selector=\"{}\"",
            pin.index,
            xml_attr_escape(&pin.selector())
        ));
        if !pin.app_name.trim().is_empty() {
            out.push_str(&format!(" app=\"{}\"", xml_attr_escape(pin.app_name.trim())));
        }
        if !pin.control_type.trim().is_empty() {
            out.push_str(&format!(
                " type=\"{}\"",
                xml_attr_escape(pin.control_type.trim())
            ));
        }
        if matches!(density, PinDensity::Style) {
            out.push_str(&format!(
                " box=\"{}x{}@{},{}\"",
                pin.width.max(0),
                pin.height.max(0),
                pin.x,
                pin.y
            ));
        }
        out.push_str(">\n");

        let note = if pin.note.trim().is_empty() {
            "Fix visual or layout issue on this element."
        } else {
            pin.note.trim()
        };
        out.push_str(&format!("    <note>{}</note>\n", xml_text_escape(note)));

        if !pin.name.trim().is_empty() {
            out.push_str(&format!(
                "    <name>{}</name>\n",
                xml_text_escape(pin.name.trim())
            ));
        }
        if matches!(density, PinDensity::Style) && !pin.stack.is_empty() {
            out.push_str(&format!(
                "    <stack>{}</stack>\n",
                xml_text_escape(&pin.stack.join(" > "))
            ));
        }
        if let Some(ref shot) = pin.screenshot_path {
            if !shot.trim().is_empty() {
                out.push_str(&format!(
                    "    <screenshot>{}</screenshot>\n",
                    xml_text_escape(shot.trim())
                ));
            }
        }
        if matches!(density, PinDensity::Style) {
            if let Some(ref vm) = pin.visual_map {
                if !vm.trim().is_empty() {
                    for line in vm.lines() {
                        out.push_str("    ");
                        out.push_str(line);
                        out.push('\n');
                    }
                }
            }
        }
        out.push_str("  </pin>\n");
    }
    out.push_str("</ui_feedback>\n");
    out.push_str("Fix each pinned element above. Preserve unrelated layout and existing logic.");
    out
}

// ---------------------------------------------------------------------------
// Zero-dependency pure-Rust PNG encoder (8-bit RGBA, stored deflate blocks)
// ---------------------------------------------------------------------------

fn crc32(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            if crc & 1 != 0 {
                crc = (crc >> 1) ^ 0xEDB8_8320;
            } else {
                crc >>= 1;
            }
        }
    }
    !crc
}

fn adler32(data: &[u8]) -> u32 {
    const MOD: u32 = 65_521;
    let mut s1: u32 = 1;
    let mut s2: u32 = 0;
    for &b in data {
        s1 = (s1 + b as u32) % MOD;
        s2 = (s2 + s1) % MOD;
    }
    (s2 << 16) | s1
}

fn push_chunk(out: &mut Vec<u8>, chunk_type: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend_from_slice(chunk_type);
    out.extend_from_slice(data);
    let crc = crc32(&out[start..]);
    out.extend_from_slice(&crc.to_be_bytes());
}

/// Encodes a tight `width x height` top-down RGBA pixel buffer as a valid PNG.
pub fn encode_png_rgba(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, &'static str> {
    if width == 0 || height == 0 {
        return Err("empty image dimensions");
    }
    let row_bytes = (width as usize).checked_mul(4).ok_or("row overflow")?;
    let expected = row_bytes.checked_mul(height as usize).ok_or("size overflow")?;
    if rgba.len() < expected {
        return Err("rgba buffer too short");
    }

    // Build filtered scanlines (filter type 0 = None per row).
    let scanline_len = (row_bytes + 1).checked_mul(height as usize).ok_or("scanline overflow")?;
    let mut raw = Vec::with_capacity(scanline_len);
    for y in 0..height as usize {
        raw.push(0u8);
        let row_start = y * row_bytes;
        raw.extend_from_slice(&rgba[row_start..row_start + row_bytes]);
    }

    // Wrap in zlib stream using stored (uncompressed) RFC 1951 deflate blocks.
    let max_block = 65_535usize;
    let block_count = raw.len().div_ceil(max_block).max(1);
    let mut zlib = Vec::with_capacity(2 + raw.len() + block_count * 5 + 4);
    zlib.push(0x78); // CMF: deflate, 32K window
    zlib.push(0x01); // FLG: no dict, check bits valid ((0x78<<8 | 0x01) % 31 == 0)
    let mut offset = 0usize;
    while offset < raw.len() {
        let len = (raw.len() - offset).min(max_block);
        let is_final = offset + len == raw.len();
        zlib.push(if is_final { 0x01 } else { 0x00 });
        let l = len as u16;
        zlib.extend_from_slice(&l.to_le_bytes());
        zlib.extend_from_slice(&(!l).to_le_bytes());
        zlib.extend_from_slice(&raw[offset..offset + len]);
        offset += len;
    }
    zlib.extend_from_slice(&adler32(&raw).to_be_bytes());

    let mut png = Vec::with_capacity(8 + 25 + 12 + zlib.len() + 12);
    png.extend_from_slice(&[137, 80, 78, 71, 13, 10, 26, 10]); // PNG signature

    let mut ihdr = [0u8; 13];
    ihdr[0..4].copy_from_slice(&width.to_be_bytes());
    ihdr[4..8].copy_from_slice(&height.to_be_bytes());
    ihdr[8] = 8; // bit depth
    ihdr[9] = 6; // color type RGBA
    ihdr[10] = 0; // compression deflate
    ihdr[11] = 0; // filter adaptive
    ihdr[12] = 0; // interlace none
    push_chunk(&mut png, b"IHDR", &ihdr);
    push_chunk(&mut png, b"IDAT", &zlib);
    push_chunk(&mut png, b"IEND", &[]);
    Ok(png)
}

/// Crops a padded RGBA buffer from a top-down BGRA screen buffer and writes PNG.
pub fn write_crop_png_from_bgra(
    out_path: &Path,
    src_bgra: &[u8],
    src_w: i32,
    src_h: i32,
    origin_x: i32,
    origin_y: i32,
    box_x: i32,
    box_y: i32,
    box_w: i32,
    box_h: i32,
    pad: i32,
) -> std::io::Result<PathBuf> {
    if src_w <= 0 || src_h <= 0 || box_w <= 0 || box_h <= 0 {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "invalid crop bounds"));
    }
    let rx0 = (box_x - origin_x - pad).clamp(0, src_w - 1);
    let ry0 = (box_y - origin_y - pad).clamp(0, src_h - 1);
    let rx1 = (box_x - origin_x + box_w + pad).clamp(rx0 + 1, src_w);
    let ry1 = (box_y - origin_y + box_h + pad).clamp(ry0 + 1, src_h);
    let cw = (rx1 - rx0).min(1200);
    let ch = (ry1 - ry0).min(900);

    let mut rgba = Vec::with_capacity(cw as usize * ch as usize * 4);
    for dy in 0..ch {
        let sy = (ry0 + dy) as usize;
        for dx in 0..cw {
            let sx = (rx0 + dx) as usize;
            let idx = (sy * src_w as usize + sx) * 4;
            if idx + 3 < src_bgra.len() {
                rgba.push(src_bgra[idx + 2]);
                rgba.push(src_bgra[idx + 1]);
                rgba.push(src_bgra[idx]);
                rgba.push(255);
            } else {
                rgba.extend_from_slice(&[0, 0, 0, 255]);
            }
        }
    }
    let bytes = encode_png_rgba(cw as u32, ch as u32, &rgba)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    if let Some(parent) = out_path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(out_path, bytes)?;
    Ok(out_path.to_path_buf())
}

// ---------------------------------------------------------------------------
// AI-readable text visual format (`uimap/1`) - zero vision tokens needed!
// ---------------------------------------------------------------------------

fn quant_hex(r: u8, g: u8, b: u8) -> (u8, u8, u8) {
    ((r & 0xF8).saturating_add(4.min(255 - (r & 0xF8))),
     (g & 0xF8).saturating_add(4.min(255 - (g & 0xF8))),
     (b & 0xF8).saturating_add(4.min(255 - (b & 0xF8))))
}

fn color_dist(a: (u8, u8, u8), b: (u8, u8, u8)) -> i32 {
    (a.0 as i32 - b.0 as i32).abs()
        + (a.1 as i32 - b.1 as i32).abs()
        + (a.2 as i32 - b.2 as i32).abs()
}

fn rgb_hex(c: (u8, u8, u8)) -> String {
    format!("#{:02x}{:02x}{:02x}", c.0, c.1, c.2)
}

/// Encodes a tight element crop directly from top-down BGRA into a compact
/// `uimap/1` text wireframe containing exact hex colors, WCAG contrast ratio,
/// content padding (`left,top,right,bottom`), corner rounding cue, and a tiny
/// ASCII silhouette grid readable by any LLM without image input.
pub fn encode_uimap_from_bgra(
    src_bgra: &[u8],
    src_w: i32,
    src_h: i32,
    origin_x: i32,
    origin_y: i32,
    box_x: i32,
    box_y: i32,
    box_w: i32,
    box_h: i32,
) -> Option<String> {
    if src_w <= 0 || src_h <= 0 || box_w < 4 || box_h < 4 {
        return None;
    }
    let rx0 = (box_x - origin_x).clamp(0, src_w - 1);
    let ry0 = (box_y - origin_y).clamp(0, src_h - 1);
    let rx1 = (box_x - origin_x + box_w).clamp(rx0 + 1, src_w);
    let ry1 = (box_y - origin_y + box_h).clamp(ry0 + 1, src_h);
    let w = (rx1 - rx0) as usize;
    let h = (ry1 - ry0) as usize;
    if w < 4 || h < 4 {
        return None;
    }

    let sample = |dx: usize, dy: usize| -> (u8, u8, u8) {
        let idx = ((ry0 as usize + dy) * src_w as usize + (rx0 as usize + dx)) * 4;
        if idx + 2 < src_bgra.len() {
            (src_bgra[idx + 2], src_bgra[idx + 1], src_bgra[idx])
        } else {
            (0, 0, 0)
        }
    };

    // 1. Histogram quantized colors (coarse stride for speed) to detect dominant bg & fg.
    let step_x = (w / 48).max(1);
    let step_y = (h / 24).max(1);
    let mut bins: Vec<((u8, u8, u8), usize)> = Vec::new();
    for dy in (0..h).step_by(step_y) {
        for dx in (0..w).step_by(step_x) {
            let q = quant_hex(sample(dx, dy).0, sample(dx, dy).1, sample(dx, dy).2);
            if let Some(slot) = bins.iter_mut().find(|(c, _)| color_dist(*c, q) <= 24) {
                slot.1 += 1;
            } else if bins.len() < 48 {
                bins.push((q, 1));
            }
        }
    }
    bins.sort_by(|a, b| b.1.cmp(&a.1));
    let bg = bins.first().map(|b| b.0).unwrap_or((0, 0, 0));
    let outer = {
        let corners = [sample(0, 0), sample(w - 1, 0), sample(0, h - 1), sample(w - 1, h - 1)];
        corners[0]
    };
    let fg = bins
        .iter()
        .skip(1)
        .find(|(c, _)| color_dist(*c, bg) > 48 && color_dist(*c, outer) > 24)
        .or_else(|| bins.iter().skip(1).find(|(c, _)| color_dist(*c, bg) > 48))
        .map(|b| b.0)
        .unwrap_or(bg);

    let bg_rgb = crate::color_core::Rgb::new(bg.0, bg.1, bg.2);
    let fg_rgb = crate::color_core::Rgb::new(fg.0, fg.1, fg.2);
    let contrast = crate::color_core::contrast_ratio(bg_rgb, fg_rgb);

    // 2. Measure inner foreground content bounds (gives exact L,T,R,B padding!).
    let mut min_fx = w;
    let mut max_fx = 0usize;
    let mut min_fy = h;
    let mut max_fy = 0usize;
    let mut fg_hits = 0usize;
    for dy in 1..h.saturating_sub(1) {
        for dx in 1..w.saturating_sub(1) {
            let c = sample(dx, dy);
            if color_dist(c, bg) > 55 && color_dist(c, outer) > 40 {
                min_fx = min_fx.min(dx);
                max_fx = max_fx.max(dx);
                min_fy = min_fy.min(dy);
                max_fy = max_fy.max(dy);
                fg_hits += 1;
            }
        }
    }
    let pad_attr = if fg_hits > 0 && max_fx >= min_fx && max_fy >= min_fy {
        format!(
            " pad=\"{},{},{},{}\"",
            min_fx,
            min_fy,
            w.saturating_sub(max_fx + 1),
            h.saturating_sub(max_fy + 1)
        )
    } else {
        String::new()
    };

    // 3. Downsample to a crisp compact ASCII wireframe (max 24x7).
    let gw = w.clamp(6, 24);
    let aspect = (h as f32 / w as f32).clamp(0.12, 1.0);
    let gh = ((gw as f32 * aspect * 1.15).round() as usize).clamp(3, 7);
    let rounded = color_dist(outer, bg) > 28;

    let mut out = String::new();
    out.push_str(&format!(
        "<visual format=\"uimap/1\" grid=\"{gw}x{gh}\" bg=\"{}\" fg=\"{}\" contrast=\"{contrast:.1}:1\" outer=\"{}\"{pad_attr} legend=\"o=outer .=bg :=edge #=fg\">\n",
        rgb_hex(bg),
        rgb_hex(fg),
        rgb_hex(outer),
    ));

    for gy in 0..gh {
        let y0 = gy * h / gh;
        let y1 = (((gy + 1) * h) / gh).max(y0 + 1).min(h);
        for gx in 0..gw {
            let x0 = gx * w / gw;
            let x1 = (((gx + 1) * w) / gw).max(x0 + 1).min(w);
            let mut n_fg = 0usize;
            let mut n_out = 0usize;
            let mut n_tot = 0usize;
            for sy in y0..y1 {
                for sx in x0..x1 {
                    let c = sample(sx, sy);
                    if rounded && color_dist(c, outer) <= 28 && color_dist(c, bg) > 28 {
                        n_out += 1;
                    } else if color_dist(c, bg) > 52 {
                        n_fg += 1;
                    }
                    n_tot += 1;
                }
            }
            let ch = if n_tot == 0 {
                '.'
            } else if n_out * 2 >= n_tot {
                'o'
            } else if n_fg * 10 >= n_tot * 3 {
                '#'
            } else if n_fg > 0 {
                ':'
            } else {
                '.'
            };
            out.push(ch);
        }
        out.push('\n');
    }
    out.push_str("</visual>");
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_pin(idx: usize, note: &str) -> PinItem {
        PinItem {
            index: idx,
            note: note.to_string(),
            app_name: "DemoApp".to_string(),
            control_type: "Button".to_string(),
            class_name: "Chrome_RenderWidgetHostHWND".to_string(),
            automation_id: "saveBtn".to_string(),
            name: "Save Changes".to_string(),
            stack: vec!["Window".into(), "Toolbar".into(), "Button#saveBtn".into()],
            x: 120,
            y: 44,
            width: 96,
            height: 32,
            screenshot_path: Some(format!("C:\\pins\\pin_{idx}.png")),
            visual_map: None,
        }
    }

    #[test]
    fn lean_prompt_omits_box_and_stack() {
        let batch = PinBatch { pins: vec![sample_pin(1, "too small")] };
        let txt = format_agent_prompt(&batch, PinDensity::Lean);
        assert!(txt.contains("<ui_feedback count=\"1\">"));
        assert!(txt.contains("selector=\"uia#saveBtn\""));
        assert!(txt.contains("<note>too small</note>"));
        assert!(!txt.contains("box=\"96x32@120,44\""));
        assert!(!txt.contains("<stack>"));
        assert!(txt.contains("<screenshot>C:\\pins\\pin_1.png</screenshot>"));
    }

    #[test]
    fn style_prompt_includes_box_stack_and_escapes() {
        let mut p = sample_pin(2, "align <right> & \"pad\"");
        p.name = "A & B".into();
        let batch = PinBatch { pins: vec![p] };
        let txt = format_agent_prompt(&batch, PinDensity::Style);
        assert!(txt.contains("box=\"96x32@120,44\""));
        assert!(txt.contains("<stack>Window &gt; Toolbar &gt; Button#saveBtn</stack>"));
        assert!(txt.contains("<note>align &lt;right&gt; &amp; \"pad\"</note>"));
        assert!(txt.contains("<name>A &amp; B</name>"));
    }

    #[test]
    fn empty_batch_formats_empty() {
        assert_eq!(format_agent_prompt(&PinBatch::default(), PinDensity::Style), "");
    }

    #[test]
    fn png_encoder_emits_valid_signature_and_chunks() {
        let rgba = [
            255, 0, 0, 255,   0, 255, 0, 255,
            0, 0, 255, 255,   255, 255, 255, 255,
        ];
        let png = encode_png_rgba(2, 2, &rgba).expect("encode 2x2 png");
        assert_eq!(&png[0..8], &[137, 80, 78, 71, 13, 10, 26, 10]);
        assert_eq!(&png[12..16], b"IHDR");
        assert_eq!(u32::from_be_bytes([png[16], png[17], png[18], png[19]]), 2);
        assert_eq!(u32::from_be_bytes([png[20], png[21], png[22], png[23]]), 2);
        // Verify trailing IEND chunk and zlib header check
        let tail = &png[png.len() - 12..];
        assert_eq!(&tail[4..8], b"IEND");
        let idat_len = u32::from_be_bytes([png[33], png[34], png[35], png[36]]) as usize;
        assert_eq!(&png[37..41], b"IDAT");
        let cmf = png[41] as u16;
        let flg = png[42] as u16;
        assert_eq!((cmf << 8 | flg) % 31, 0);
        assert_eq!(png.len(), 8 + 25 + 12 + idat_len + 12);
    }

    #[test]
    fn crop_png_swaps_bgra_to_rgba_and_clamps() {
        let dir = std::env::temp_dir().join("toolbx_pin_core_test");
        let _ = fs::remove_dir_all(&dir);
        let out = dir.join("pin_1.png");
        // 4x4 BGRA with pure blue (B=255, G=0, R=0, A=255)
        let mut bgra = vec![0u8; 4 * 4 * 4];
        for px in bgra.chunks_exact_mut(4) {
            px.copy_from_slice(&[255, 0, 0, 255]);
        }
        write_crop_png_from_bgra(&out, &bgra, 4, 4, 10, 20, 11, 21, 2, 2, 8).expect("write crop");
        let data = fs::read(&out).expect("read png");
        assert_eq!(&data[0..8], &[137, 80, 78, 71, 13, 10, 26, 10]);
        assert_eq!(u32::from_be_bytes([data[16], data[17], data[18], data[19]]), 4);
        assert_eq!(u32::from_be_bytes([data[20], data[21], data[22], data[23]]), 4);
        // First pixel in stored deflate block: header(8)+IHDR(25)+IDAT hdr(8)+zlib hdr(2)+block hdr(5)+filter(1) = 49
        assert_eq!(&data[49..53], &[0, 0, 255, 255]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn short_label_and_selector_prefer_readable_metadata() {
        let mut p = sample_pin(1, "");
        assert_eq!(p.selector(), "uia#saveBtn");
        assert_eq!(p.short_label(), "Button · Save Changes");
        p.automation_id.clear();
        assert_eq!(p.selector(), "uia.Chrome_RenderWidgetHostHWND");
        p.name.clear();
        assert_eq!(p.short_label(), "Chrome_RenderWidgetHos");
    }

    #[test]
    fn uimap_encodes_colors_contrast_padding_and_grid() {
        // 40x12 blue button with centered dark text bar and white rounded corner pixel.
        let (w, h) = (40usize, 12usize);
        let mut bgra = vec![0u8; w * h * 4];
        for y in 0..h {
            for x in 0..w {
                let is_corner = (x == 0 || x == w - 1) && (y == 0 || y == h - 1);
                let is_text = (12..28).contains(&x) && (4..8).contains(&y);
                let px = if is_corner {
                    [255, 255, 255, 255]
                } else if is_text {
                    [15, 15, 20, 255]
                } else {
                    [245, 149, 92, 255] // BGRA for #5c95f5
                };
                let i = (y * w + x) * 4;
                bgra[i..i + 4].copy_from_slice(&px);
            }
        }
        let map = encode_uimap_from_bgra(&bgra, w as i32, h as i32, 0, 0, 0, 0, w as i32, h as i32)
            .expect("uimap generated");
        assert!(map.contains("format=\"uimap/1\""));
        assert!(map.contains("bg=\"#"));
        assert!(map.contains("fg=\"#"));
        assert!(map.contains("contrast=\""));
        assert!(map.contains("pad=\"12,4,12,4\""));
        assert!(map.contains('#'));
        assert!(map.contains('.'));
        assert!(map.contains("</visual>"));
    }
}
