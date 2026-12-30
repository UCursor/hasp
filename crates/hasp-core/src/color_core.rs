//! Pure-Rust color primitives for the color picker: sRGB hex parsing and
//! formatting, HSL/HSV/OKLCH conversion, alpha blending, and WCAG contrast.
//!
//! This module intentionally depends on `std` only.

/// An 8-bit-per-channel sRGB color.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    pub const BLACK: Self = Self::new(0, 0, 0);
    pub const WHITE: Self = Self::new(255, 255, 255);

    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    /// Formats as lowercase `#rrggbb`.
    pub fn to_hex_lower(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }

    /// Formats as uppercase `#RRGGBB`.
    pub fn to_hex_upper(self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }
}

/// Clipboard/display formats offered by the picker.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ColorFormat {
    #[default]
    HexLower,
    HexUpper,
    RgbCss,
    HslCss,
    HsvCss,
    OklchCss,
    RustHex,
    RustRgb,
}

impl ColorFormat {
    pub const ALL: [ColorFormat; 8] = [
        Self::HexLower,
        Self::HexUpper,
        Self::RgbCss,
        Self::HslCss,
        Self::HsvCss,
        Self::OklchCss,
        Self::RustHex,
        Self::RustRgb,
    ];

    /// Stable identifier used for persistence and lookup.
    pub fn id(self) -> &'static str {
        match self {
            Self::HexLower => "hex",
            Self::HexUpper => "HEX",
            Self::RgbCss => "rgb",
            Self::HslCss => "hsl",
            Self::HsvCss => "hsv",
            Self::OklchCss => "oklch",
            Self::RustHex => "rust-hex",
            Self::RustRgb => "rust-rgb",
        }
    }

    /// Human-readable label for menus and tooltips.
    pub fn label(self) -> &'static str {
        match self {
            Self::HexLower => "Hex lowercase",
            Self::HexUpper => "HEX uppercase",
            Self::RgbCss => "CSS rgb()",
            Self::HslCss => "CSS hsl()",
            Self::HsvCss => "CSS hsv()",
            Self::OklchCss => "CSS oklch()",
            Self::RustHex => "Rust 0x hex",
            Self::RustRgb => "Rust Rgb",
        }
    }

    /// Parses an identifier or alias case-insensitively.
    ///
    /// `"HEX"` (the exact id of [`ColorFormat::HexUpper`]) maps to uppercase
    /// so that every [`ColorFormat::id`] round-trips through `parse_id`;
    /// `"hex"`, `"hex_lower"`, and other casings of `hex` map to lowercase.
    /// Use `"hex_upper"` / `"hex-upper"` as unambiguous uppercase aliases.
    pub fn parse_id(s: &str) -> Option<ColorFormat> {
        let trimmed = s.trim();
        if trimmed == "HEX" {
            return Some(Self::HexUpper);
        }
        match trimmed.to_ascii_lowercase().as_str() {
            "hex" | "hex_lower" | "hex-lower" | "hexlower" | "lower" => Some(Self::HexLower),
            "hex_upper" | "hex-upper" | "hexupper" | "upper" => Some(Self::HexUpper),
            "rgb" | "rgb_css" | "rgb-css" | "css-rgb" | "css_rgb" => Some(Self::RgbCss),
            "hsl" | "hsl_css" | "hsl-css" | "css-hsl" | "css_hsl" => Some(Self::HslCss),
            "hsv" | "hsv_css" | "hsv-css" | "css-hsv" | "css_hsv" => Some(Self::HsvCss),
            "oklch" | "oklch_css" | "oklch-css" | "css-oklch" | "css_oklch" => {
                Some(Self::OklchCss)
            }
            "rust-hex" | "rust_hex" | "rusthex" | "0x" => Some(Self::RustHex),
            "rust-rgb" | "rust_rgb" | "rustrgb" => Some(Self::RustRgb),
            _ => None,
        }
    }

    /// Returns the next format in [`ColorFormat::ALL`], wrapping around.
    pub fn cycle(self) -> ColorFormat {
        let idx = Self::ALL.iter().position(|&f| f == self).unwrap_or(0);
        Self::ALL[(idx + 1) % Self::ALL.len()]
    }

    /// Formats `c` in this format.
    pub fn format(self, c: Rgb) -> String {
        match self {
            Self::HexLower => c.to_hex_lower(),
            Self::HexUpper => c.to_hex_upper(),
            Self::RgbCss => format!("rgb({}, {}, {})", c.r, c.g, c.b),
            Self::HslCss => {
                let (h, s, l) = rgb_to_hsl(c);
                format!("hsl({h}, {s}%, {l}%)")
            }
            Self::HsvCss => {
                let (h, s, v) = rgb_to_hsv(c);
                format!("hsv({h}, {s}%, {v}%)")
            }
            Self::OklchCss => {
                let (l, chroma, h) = rgb_to_oklch(c);
                let hue = if chroma < 1e-4 { 0.0 } else { h };
                format!("oklch({:.1}% {:.3} {:.1})", l * 100.0, chroma, hue)
            }
            Self::RustHex => format!("0x{:02X}{:02X}{:02X}", c.r, c.g, c.b),
            Self::RustRgb => format!("Rgb {{ r: {}, g: {}, b: {} }}", c.r, c.g, c.b),
        }
    }
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn hex_byte(hi: u8, lo: u8) -> Option<u8> {
    Some(hex_nibble(hi)? * 16 + hex_nibble(lo)?)
}

fn parse_hex_digits(digits: &str, allow_short: bool) -> Option<Rgb> {
    let b = digits.as_bytes();
    match b.len() {
        3 if allow_short => {
            let r = hex_nibble(b[0])?;
            let g = hex_nibble(b[1])?;
            let bl = hex_nibble(b[2])?;
            Some(Rgb::new(r * 17, g * 17, bl * 17))
        }
        6 => Some(Rgb::new(
            hex_byte(b[0], b[1])?,
            hex_byte(b[2], b[3])?,
            hex_byte(b[4], b[5])?,
        )),
        _ => None,
    }
}

/// Parses `#rgb`, `rgb`, `#rrggbb`, `rrggbb`, or `0xRRGGBB` (surrounding
/// whitespace ignored, case-insensitive).
pub fn parse_hex(input: &str) -> Option<Rgb> {
    let s = input.trim();
    if let Some(rest) = s.strip_prefix('#') {
        parse_hex_digits(rest, true)
    } else if let Some(rest) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        parse_hex_digits(rest, false)
    } else {
        parse_hex_digits(s, true)
    }
}

/// Parses `#rrggbb` (opaque, alpha 255) or `#rrggbbaa` (alpha last, matching
/// the rustyfiles `look.json` spec). Returns `(color, alpha)`.
pub fn parse_color_rgba_hex(input: &str) -> Option<(Rgb, u8)> {
    let digits = input.trim().strip_prefix('#')?;
    let b = digits.as_bytes();
    if b.len() != 6 && b.len() != 8 {
        return None;
    }
    let rgb = Rgb::new(
        hex_byte(b[0], b[1])?,
        hex_byte(b[2], b[3])?,
        hex_byte(b[4], b[5])?,
    );
    let alpha = if b.len() == 8 {
        hex_byte(b[6], b[7])?
    } else {
        255
    };
    Some((rgb, alpha))
}

/// Straight-alpha source-over blend of `src` (with `alpha` in `0.0..=1.0`)
/// onto an opaque `dst`.
pub fn blend_over_rgb(dst: Rgb, src: Rgb, alpha: f32) -> Rgb {
    let a = if alpha.is_nan() {
        0.0
    } else {
        alpha.clamp(0.0, 1.0) as f64
    };
    let channel = |d: u8, s: u8| -> u8 {
        let mixed = d as f64 * (1.0 - a) + s as f64 * a;
        mixed.round().clamp(0.0, 255.0) as u8
    };
    Rgb::new(
        channel(dst.r, src.r),
        channel(dst.g, src.g),
        channel(dst.b, src.b),
    )
}

fn srgb_to_linear(v: u8) -> f64 {
    let s = v as f64 / 255.0;
    if s <= 0.04045 {
        s / 12.92
    } else {
        ((s + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_to_srgb(v: f64) -> f64 {
    if v <= 0.0031308 {
        12.92 * v
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

/// WCAG 2.1 relative luminance of an sRGB color (`0.0..=1.0`).
pub fn relative_luminance(c: Rgb) -> f64 {
    let r = srgb_to_linear(c.r);
    let g = srgb_to_linear(c.g);
    let b = srgb_to_linear(c.b);
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// WCAG 2.1 contrast ratio between two colors, clamped to `1.0..=21.0`.
pub fn contrast_ratio(a: Rgb, b: Rgb) -> f64 {
    let la = relative_luminance(a);
    let lb = relative_luminance(b);
    let (lighter, darker) = if la >= lb { (la, lb) } else { (lb, la) };
    ((lighter + 0.05) / (darker + 0.05)).clamp(1.0, 21.0)
}

/// Returns black or white, whichever has higher contrast against `bg`.
pub fn best_fg(bg: Rgb) -> Rgb {
    let black = contrast_ratio(bg, Rgb::BLACK);
    let white = contrast_ratio(bg, Rgb::WHITE);
    if black >= white {
        Rgb::BLACK
    } else {
        Rgb::WHITE
    }
}

fn hue_degrees(r: f64, g: f64, b: f64, max: f64, delta: f64) -> f64 {
    if delta <= 0.0 {
        return 0.0;
    }
    let sector = if max == r {
        ((g - b) / delta).rem_euclid(6.0)
    } else if max == g {
        (b - r) / delta + 2.0
    } else {
        (r - g) / delta + 4.0
    };
    let deg = (sector * 60.0).rem_euclid(360.0);
    if deg >= 360.0 { 0.0 } else { deg }
}

fn hue_u16(deg: f64) -> u16 {
    if !deg.is_finite() {
        return 0;
    }
    (deg.round() as i64).rem_euclid(360) as u16
}

fn pct_u8(v: f64) -> u8 {
    if !v.is_finite() {
        return 0;
    }
    (v * 100.0).round().clamp(0.0, 100.0) as u8
}

/// Converts sRGB to `(hue 0..=359 degrees, saturation 0..=100, lightness 0..=100)`.
pub fn rgb_to_hsl(c: Rgb) -> (u16, u8, u8) {
    let r = c.r as f64 / 255.0;
    let g = c.g as f64 / 255.0;
    let b = c.b as f64 / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let delta = max - min;
    let l = (max + min) / 2.0;
    let s = if delta <= 0.0 {
        0.0
    } else {
        delta / (1.0 - (2.0 * l - 1.0).abs())
    };
    let h = hue_degrees(r, g, b, max, delta);
    (hue_u16(h), pct_u8(s), pct_u8(l))
}

/// Converts sRGB to `(hue 0..=359 degrees, saturation 0..=100, value 0..=100)`.
pub fn rgb_to_hsv(c: Rgb) -> (u16, u8, u8) {
    let r = c.r as f64 / 255.0;
    let g = c.g as f64 / 255.0;
    let b = c.b as f64 / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let delta = max - min;
    let s = if max <= 0.0 { 0.0 } else { delta / max };
    let h = hue_degrees(r, g, b, max, delta);
    (hue_u16(h), pct_u8(s), pct_u8(max))
}

/// Converts sRGB to OKLCH using Björn Ottosson's OKLab matrices.
///
/// Returns `(L, C, h)` with `L` in `0.0..=1.0`, `C >= 0.0`, and `h` in
/// `0.0..360.0` degrees. Near-neutral colors (`C < 1e-4`) report hue `0.0`.
pub fn rgb_to_oklch(c: Rgb) -> (f64, f64, f64) {
    let r = srgb_to_linear(c.r);
    let g = srgb_to_linear(c.g);
    let b = srgb_to_linear(c.b);

    let l = 0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b;
    let m = 0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b;
    let s = 0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b;

    let l_ = l.cbrt();
    let m_ = m.cbrt();
    let s_ = s.cbrt();

    let ok_l =
        (0.2104542553 * l_ + 0.7936177850 * m_ - 0.0040720468 * s_).clamp(0.0, 1.0);
    let a = 1.9779984951 * l_ - 2.4285922050 * m_ + 0.4505937099 * s_;
    let bb = 0.0259040371 * l_ + 0.7827717662 * m_ - 0.8086757660 * s_;

    let chroma = (a * a + bb * bb).sqrt();
    let mut hue = bb.atan2(a).to_degrees();
    if !hue.is_finite() {
        hue = 0.0;
    } else if hue < 0.0 {
        hue += 360.0;
    }
    if chroma < 1e-4 || hue >= 360.0 {
        hue = 0.0;
    }
    (ok_l, chroma.max(0.0), hue)
}

/// Mixes two sRGB colors in linear light with `t` clamped to `0.0..=1.0`.
/// `t = 0.0` returns `a`, `t = 1.0` returns `b`.
pub fn mix(a: Rgb, b: Rgb, t: f64) -> Rgb {
    if t.is_nan() || t <= 0.0 {
        return a;
    }
    if t >= 1.0 {
        return b;
    }
    let channel = |ca: u8, cb: u8| -> u8 {
        let la = srgb_to_linear(ca);
        let lb = srgb_to_linear(cb);
        let linear = la + (lb - la) * t;
        (linear_to_srgb(linear) * 255.0)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    Rgb::new(
        channel(a.r, b.r),
        channel(a.g, b.g),
        channel(a.b, b.b),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() <= tol
    }

    #[test]
    fn rgb_basics_and_hex_strings() {
        let c = Rgb::new(10, 171, 255);
        assert_eq!(c.r, 10);
        assert_eq!(c.g, 171);
        assert_eq!(c.b, 255);
        assert_eq!(c.to_hex_lower(), "#0aabff");
        assert_eq!(c.to_hex_upper(), "#0AABFF");
        assert_eq!(Rgb::BLACK.to_hex_lower(), "#000000");
        assert_eq!(Rgb::WHITE.to_hex_upper(), "#FFFFFF");
        assert_eq!(Rgb::default(), Rgb::BLACK);
        assert_eq!(Rgb::new(1, 2, 3), Rgb::new(1, 2, 3));
    }

    #[test]
    fn format_ids_labels_and_cycle() {
        assert_eq!(ColorFormat::ALL.len(), 8);
        assert_eq!(ColorFormat::default(), ColorFormat::HexLower);
        let ids: Vec<&str> = ColorFormat::ALL.iter().map(|f| f.id()).collect();
        assert_eq!(
            ids,
            vec!["hex", "HEX", "rgb", "hsl", "hsv", "oklch", "rust-hex", "rust-rgb"]
        );
        for f in ColorFormat::ALL {
            assert!(!f.label().is_empty());
            assert_eq!(ColorFormat::parse_id(f.id()), Some(f), "round-trip {}", f.id());
        }
        assert_eq!(ColorFormat::HexLower.cycle(), ColorFormat::HexUpper);
        assert_eq!(ColorFormat::HexUpper.cycle(), ColorFormat::RgbCss);
        assert_eq!(ColorFormat::RustRgb.cycle(), ColorFormat::HexLower);
    }

    #[test]
    fn parse_id_aliases_are_case_insensitive() {
        assert_eq!(ColorFormat::parse_id("hex"), Some(ColorFormat::HexLower));
        assert_eq!(ColorFormat::parse_id("hex_lower"), Some(ColorFormat::HexLower));
        assert_eq!(ColorFormat::parse_id("HEX_LOWER"), Some(ColorFormat::HexLower));
        assert_eq!(ColorFormat::parse_id("HEX"), Some(ColorFormat::HexUpper));
        assert_eq!(ColorFormat::parse_id("hex_upper"), Some(ColorFormat::HexUpper));
        assert_eq!(ColorFormat::parse_id("Hex-Upper"), Some(ColorFormat::HexUpper));
        assert_eq!(ColorFormat::parse_id("RGB"), Some(ColorFormat::RgbCss));
        assert_eq!(ColorFormat::parse_id("Hsl"), Some(ColorFormat::HslCss));
        assert_eq!(ColorFormat::parse_id(" HSV "), Some(ColorFormat::HsvCss));
        assert_eq!(ColorFormat::parse_id("OKLCH"), Some(ColorFormat::OklchCss));
        assert_eq!(ColorFormat::parse_id("0x"), Some(ColorFormat::RustHex));
        assert_eq!(ColorFormat::parse_id("rust_hex"), Some(ColorFormat::RustHex));
        assert_eq!(ColorFormat::parse_id("RUST-RGB"), Some(ColorFormat::RustRgb));
        assert_eq!(ColorFormat::parse_id("nope"), None);
        assert_eq!(ColorFormat::parse_id(""), None);
    }

    #[test]
    fn formats_all_variants() {
        let red = Rgb::new(255, 0, 0);
        assert_eq!(ColorFormat::HexLower.format(red), "#ff0000");
        assert_eq!(ColorFormat::HexUpper.format(red), "#FF0000");
        assert_eq!(ColorFormat::RgbCss.format(red), "rgb(255, 0, 0)");
        assert_eq!(ColorFormat::HslCss.format(red), "hsl(0, 100%, 50%)");
        assert_eq!(ColorFormat::HsvCss.format(red), "hsv(0, 100%, 100%)");
        assert_eq!(ColorFormat::OklchCss.format(red), "oklch(62.8% 0.258 29.2)");
        assert_eq!(ColorFormat::RustHex.format(red), "0xFF0000");
        assert_eq!(
            ColorFormat::RustRgb.format(Rgb::new(1, 2, 3)),
            "Rgb { r: 1, g: 2, b: 3 }"
        );

        let teal = Rgb::new(0, 128, 128);
        assert_eq!(ColorFormat::HslCss.format(teal), "hsl(180, 100%, 25%)");
        assert_eq!(ColorFormat::HsvCss.format(teal), "hsv(180, 100%, 50%)");

        let white = Rgb::WHITE;
        let oklch = ColorFormat::OklchCss.format(white);
        assert!(oklch.starts_with("oklch(100.0% 0.000 0.0"), "{oklch}");
        let black = ColorFormat::OklchCss.format(Rgb::BLACK);
        assert!(black.starts_with("oklch(0.0% 0.000 0.0"), "{black}");
    }

    #[test]
    fn parse_hex_accepts_all_documented_forms() {
        assert_eq!(parse_hex("#0aabff"), Some(Rgb::new(10, 171, 255)));
        assert_eq!(parse_hex("0aabff"), Some(Rgb::new(10, 171, 255)));
        assert_eq!(parse_hex("#0AF"), Some(Rgb::new(0, 170, 255)));
        assert_eq!(parse_hex("0AF"), Some(Rgb::new(0, 170, 255)));
        assert_eq!(parse_hex("0x0AABFF"), Some(Rgb::new(10, 171, 255)));
        assert_eq!(parse_hex("  0Xffffff  "), Some(Rgb::WHITE));
        assert_eq!(parse_hex("#123456"), Some(Rgb::new(0x12, 0x34, 0x56)));
        assert_eq!(parse_hex("#fff"), Some(Rgb::WHITE));
        assert_eq!(parse_hex("000"), Some(Rgb::BLACK));
    }

    #[test]
    fn parse_hex_rejects_invalid_input() {
        for bad in [
            "", "#", "0x", "#12", "#1234", "#12345", "#1234567", "#12345678", "0x123",
            "0x12345678", "gggggg", "#ggg", "##fff", "0x#fff", "#ff 000", "0x-12345", "１２３",
        ] {
            assert_eq!(parse_hex(bad), None, "should reject {bad:?}");
        }
    }

    #[test]
    fn parse_color_rgba_hex_reads_alpha_last() {
        assert_eq!(
            parse_color_rgba_hex("#112233"),
            Some((Rgb::new(0x11, 0x22, 0x33), 255))
        );
        assert_eq!(
            parse_color_rgba_hex("#11223344"),
            Some((Rgb::new(0x11, 0x22, 0x33), 0x44))
        );
        assert_eq!(
            parse_color_rgba_hex("  #AABBCC00  "),
            Some((Rgb::new(0xAA, 0xBB, 0xCC), 0))
        );
        assert_eq!(
            parse_color_rgba_hex("#AABBCCFF"),
            Some((Rgb::new(0xAA, 0xBB, 0xCC), 255))
        );
        for bad in [
            "", "#", "#fff", "#ffff", "#1122334", "#112233445", "112233", "11223344", "#gggggg",
            "#112233gg", "0x11223344",
        ] {
            assert_eq!(parse_color_rgba_hex(bad), None, "should reject {bad:?}");
        }
    }

    #[test]
    fn alpha_blending_works_and_clamps() {
        let black = Rgb::BLACK;
        let white = Rgb::WHITE;
        assert_eq!(blend_over_rgb(black, white, 0.0), black);
        assert_eq!(blend_over_rgb(black, white, 1.0), white);
        assert_eq!(blend_over_rgb(black, white, 0.5), Rgb::new(128, 128, 128));
        assert_eq!(blend_over_rgb(black, white, -2.0), black);
        assert_eq!(blend_over_rgb(black, white, 5.0), white);
        assert_eq!(blend_over_rgb(black, white, f32::NAN), black);
        assert_eq!(
            blend_over_rgb(Rgb::new(100, 100, 100), Rgb::new(200, 0, 50), 0.25),
            Rgb::new(125, 75, 88)
        );
    }

    #[test]
    fn wcag_luminance_and_contrast() {
        assert_eq!(relative_luminance(Rgb::BLACK), 0.0);
        assert!(approx(relative_luminance(Rgb::WHITE), 1.0, 1e-12));
        assert!(approx(relative_luminance(Rgb::new(128, 128, 128)), 0.2158605, 1e-6));
        assert_eq!(contrast_ratio(Rgb::BLACK, Rgb::BLACK), 1.0);
        assert_eq!(contrast_ratio(Rgb::WHITE, Rgb::WHITE), 1.0);
        let bw = contrast_ratio(Rgb::BLACK, Rgb::WHITE);
        assert!(approx(bw, 21.0, 1e-12));
        assert!(bw <= 21.0 && bw >= 1.0);
        assert_eq!(bw, contrast_ratio(Rgb::WHITE, Rgb::BLACK));
        assert!(contrast_ratio(Rgb::new(255, 0, 0), Rgb::WHITE) > 3.9);
        assert!(contrast_ratio(Rgb::new(0, 0, 255), Rgb::new(255, 255, 255)) > 8.0);
    }

    #[test]
    fn best_foreground_picks_higher_contrast() {
        assert_eq!(best_fg(Rgb::BLACK), Rgb::WHITE);
        assert_eq!(best_fg(Rgb::WHITE), Rgb::BLACK);
        assert_eq!(best_fg(Rgb::new(255, 255, 0)), Rgb::BLACK);
        assert_eq!(best_fg(Rgb::new(0, 0, 128)), Rgb::WHITE);
        for bg in [
            Rgb::new(0, 0, 0),
            Rgb::new(255, 255, 255),
            Rgb::new(18, 52, 86),
            Rgb::new(200, 30, 60),
            Rgb::new(120, 120, 120),
            Rgb::new(230, 230, 230),
        ] {
            let fg = best_fg(bg);
            assert!(fg == Rgb::BLACK || fg == Rgb::WHITE);
            assert!(contrast_ratio(bg, fg) >= contrast_ratio(bg, if fg == Rgb::BLACK { Rgb::WHITE } else { Rgb::BLACK }));
        }
    }

    #[test]
    fn hsl_conversions() {
        assert_eq!(rgb_to_hsl(Rgb::new(255, 0, 0)), (0, 100, 50));
        assert_eq!(rgb_to_hsl(Rgb::new(0, 255, 0)), (120, 100, 50));
        assert_eq!(rgb_to_hsl(Rgb::new(0, 0, 255)), (240, 100, 50));
        assert_eq!(rgb_to_hsl(Rgb::new(255, 255, 0)), (60, 100, 50));
        assert_eq!(rgb_to_hsl(Rgb::new(0, 255, 255)), (180, 100, 50));
        assert_eq!(rgb_to_hsl(Rgb::new(255, 0, 255)), (300, 100, 50));
        assert_eq!(rgb_to_hsl(Rgb::BLACK), (0, 0, 0));
        assert_eq!(rgb_to_hsl(Rgb::WHITE), (0, 0, 100));
        assert_eq!(rgb_to_hsl(Rgb::new(128, 128, 128)), (0, 0, 50));
        assert_eq!(rgb_to_hsl(Rgb::new(200, 100, 50)), (20, 60, 49));
        assert_eq!(rgb_to_hsl(Rgb::new(100, 150, 200)), (210, 48, 59));
        assert_eq!(rgb_to_hsl(Rgb::new(128, 128, 0)), (60, 100, 25));
    }

    #[test]
    fn hsv_conversions() {
        assert_eq!(rgb_to_hsv(Rgb::new(255, 0, 0)), (0, 100, 100));
        assert_eq!(rgb_to_hsv(Rgb::new(0, 255, 0)), (120, 100, 100));
        assert_eq!(rgb_to_hsv(Rgb::new(0, 0, 255)), (240, 100, 100));
        assert_eq!(rgb_to_hsv(Rgb::new(255, 255, 0)), (60, 100, 100));
        assert_eq!(rgb_to_hsv(Rgb::new(0, 255, 255)), (180, 100, 100));
        assert_eq!(rgb_to_hsv(Rgb::new(255, 0, 255)), (300, 100, 100));
        assert_eq!(rgb_to_hsv(Rgb::BLACK), (0, 0, 0));
        assert_eq!(rgb_to_hsv(Rgb::WHITE), (0, 0, 100));
        assert_eq!(rgb_to_hsv(Rgb::new(128, 128, 128)), (0, 0, 50));
        assert_eq!(rgb_to_hsv(Rgb::new(200, 100, 50)), (20, 75, 78));
        assert_eq!(rgb_to_hsv(Rgb::new(100, 150, 200)), (210, 50, 78));
        assert_eq!(rgb_to_hsv(Rgb::new(128, 128, 0)), (60, 100, 50));
    }

    #[test]
    fn oklch_reference_values() {
        let (l, c, h) = rgb_to_oklch(Rgb::new(255, 0, 0));
        assert!(approx(l, 0.627955, 1e-4), "L={l}");
        assert!(approx(c, 0.257683, 1e-4), "C={c}");
        assert!(approx(h, 29.2339, 0.01), "h={h}");

        let (l, c, h) = rgb_to_oklch(Rgb::new(0, 255, 0));
        assert!(approx(l, 0.866440, 1e-3), "L={l}");
        assert!(approx(c, 0.294827, 1e-3), "C={c}");
        assert!(approx(h, 142.495, 0.05), "h={h}");

        let (l, c, h) = rgb_to_oklch(Rgb::new(0, 0, 255));
        assert!(approx(l, 0.452014, 1e-3), "L={l}");
        assert!(approx(c, 0.313214, 1e-3), "C={c}");
        assert!(approx(h, 264.052, 0.05), "h={h}");

        let (l, c, h) = rgb_to_oklch(Rgb::BLACK);
        assert_eq!((l, c, h), (0.0, 0.0, 0.0));

        let (l, c, h) = rgb_to_oklch(Rgb::WHITE);
        assert!(approx(l, 1.0, 1e-4), "L={l}");
        assert!(c < 1e-4, "C={c}");
        assert_eq!(h, 0.0);

        for gray in [1u8, 64, 128, 200, 254] {
            let (l, c, h) = rgb_to_oklch(Rgb::new(gray, gray, gray));
            assert!((0.0..=1.0).contains(&l));
            assert!(c >= 0.0);
            assert_eq!(h, 0.0, "near-neutral gray {gray} must report hue 0");
            assert!(approx(l, 0.0, 1.0));
        }
    }

    #[test]
    fn oklch_range_is_always_valid() {
        for r in [0u8, 1, 17, 64, 127, 128, 200, 254, 255] {
            for g in [0u8, 33, 128, 255] {
                for b in [0u8, 77, 128, 255] {
                    let (l, c, h) = rgb_to_oklch(Rgb::new(r, g, b));
                    assert!((0.0..=1.0).contains(&l), "L={l}");
                    assert!(c.is_finite() && c >= 0.0, "C={c}");
                    assert!(h.is_finite() && (0.0..360.0).contains(&h), "h={h}");
                }
            }
        }
    }

    #[test]
    fn linear_light_mix_matches_spec() {
        let a = Rgb::new(10, 20, 30);
        let b = Rgb::new(200, 100, 50);
        assert_eq!(mix(a, b, 0.0), a);
        assert_eq!(mix(a, b, 1.0), b);
        assert_eq!(mix(a, b, -1.0), a);
        assert_eq!(mix(a, b, 2.0), b);
        assert_eq!(mix(a, b, f64::NAN), a);
        // Midpoint of black and white is ~187.5 in linear light, not 127.5.
        assert_eq!(mix(Rgb::BLACK, Rgb::WHITE, 0.5), Rgb::new(188, 188, 188));
        let mid = mix(Rgb::new(255, 0, 0), Rgb::new(0, 0, 255), 0.5);
        assert!(mid.r > 180 && mid.r < 190, "r={}", mid.r);
        assert_eq!(mid.g, 0);
        assert!(mid.b > 180 && mid.b < 190, "b={}", mid.b);
        // Linear-light mixing is symmetric around the midpoint.
        assert_eq!(mix(Rgb::new(0, 0, 255), Rgb::new(255, 0, 0), 0.5), mid);
    }
}
