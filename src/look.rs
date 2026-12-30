//! Live rustyfiles `look.json` (version 1) reader & theme/material resolver (v0.4.0).
//! Preserves real alpha channels (`window`, `sidebar`, `content`) so Windows 11 Mica,
//! Acrylic, and Hyperglass shine cleanly through the UI, just like rustyfiles & Notchi!
//! Portions adapted from mrpicker (c) 2026 MrNizzy, MIT.

use crate::color_core::{Rgb, blend_over_rgb, parse_color_rgba_hex, parse_hex};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const LOOK_JSON_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
    Black,
}

impl Theme {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "system" => Some(Theme::System),
            "light" => Some(Theme::Light),
            "dark" => Some(Theme::Dark),
            "black" => Some(Theme::Black),
            _ => None,
        }
    }

    #[allow(dead_code)]
    pub fn as_str(self) -> &'static str {
        match self {
            Theme::System => "system",
            Theme::Light => "light",
            Theme::Dark => "dark",
            Theme::Black => "black",
        }
    }

    pub fn is_dark(self, system_dark: bool) -> bool {
        match self {
            Theme::Light => false,
            Theme::Dark | Theme::Black => true,
            Theme::System => system_dark,
        }
    }
}

/// Visual appearance presets modeled after the user's Notchi / rustyfiles theme gallery.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StylePreset {
    #[default]
    RustyFiles,
    Classic,
    Smoked,
    Frosted,
    Liquid,
    Light,
}

impl StylePreset {
    pub const ALL: [StylePreset; 6] = [
        StylePreset::RustyFiles,
        StylePreset::Classic,
        StylePreset::Smoked,
        StylePreset::Frosted,
        StylePreset::Liquid,
        StylePreset::Light,
    ];

    pub fn id(self) -> &'static str {
        match self {
            StylePreset::RustyFiles => "rustyfiles",
            StylePreset::Classic => "classic",
            StylePreset::Smoked => "smoked",
            StylePreset::Frosted => "frosted",
            StylePreset::Liquid => "liquid",
            StylePreset::Light => "light",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            StylePreset::RustyFiles => "Rusty Files",
            StylePreset::Classic => "Classic",
            StylePreset::Smoked => "Smoked",
            StylePreset::Frosted => "Frosted",
            StylePreset::Liquid => "Liquid",
            StylePreset::Light => "Light",
        }
    }

    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "classic" | "black" => StylePreset::Classic,
            "smoked" => StylePreset::Smoked,
            "frosted" => StylePreset::Frosted,
            "liquid" | "glass" => StylePreset::Liquid,
            "light" => StylePreset::Light,
            _ => StylePreset::RustyFiles,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct GlassParams {
    pub frost: f32,
    pub tint: f32,
    pub refraction: f32,
    pub saturation: f32,
    pub surface: f32,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct LookSnapshot {
    pub theme: Theme,
    pub language: Option<String>,
    pub accent: Rgb,
    pub font: String,
    pub text_percent: f32,
    pub material: String,
    pub glass: Option<GlassParams>,
    pub colors: BTreeMap<String, (Rgb, u8)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Palette {
    pub is_dark: bool,
    pub is_black: bool,
    pub material: String,
    pub window: Rgb,
    pub window_alpha: u8,
    pub sidebar: Rgb,
    pub sidebar_alpha: u8,
    pub content: Rgb,
    pub content_alpha: u8,
    pub card: Rgb,
    pub card_alt: Rgb,
    pub text: Rgb,
    pub text_secondary: Rgb,
    pub text_tertiary: Rgb,
    pub border: Rgb,
    pub divider: Rgb,
    pub accent: Rgb,
    pub accent_text: Rgb,
    pub hover: Rgb,
    pub pressed: Rgb,
    pub selection: Rgb,
    pub focus_ring: Rgb,
    pub danger: Rgb,
    pub success: Rgb,
    pub font: String,
    pub text_scale: f32,
}

impl Palette {
    /// True when the resolved material benefits from live DWM Mica/Acrylic/Glass transparency.
    pub fn uses_backdrop(&self) -> bool {
        matches!(
            self.material.trim().to_ascii_lowercase().as_str(),
            "mica" | "mica_alt" | "tabbed" | "acrylic" | "glass"
        )
    }
}

pub fn look_json_path() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("RUSTYFILES_LOOK").filter(|s| !s.is_empty()) {
        return Some(PathBuf::from(p));
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(root) = exe.ancestors().nth(3) {
            let candidate = root.join("look.json");
            if candidate.exists() {
                return Some(candidate);
            }
        }
        if let Some(root) = exe.ancestors().nth(2) {
            let candidate = root.join("look.json");
            if candidate.exists() {
                return Some(candidate);
            }
        }
    }
    #[cfg(windows)]
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let candidate = PathBuf::from(local).join("rustyfiles-addons").join("look.json");
        if candidate.exists() {
            return Some(candidate);
        }
    }
    None
}

pub fn parse_look_json(input: &str) -> Option<LookSnapshot> {
    let v: serde_json::Value = serde_json::from_str(input).ok()?;
    let obj = v.as_object()?;
    let version = obj.get("version").and_then(|x| x.as_u64()).unwrap_or(1);
    if version != u64::from(LOOK_JSON_VERSION) {
        return None;
    }

    let theme = obj
        .get("theme")
        .and_then(|x| x.as_str())
        .and_then(Theme::parse)
        .or_else(|| obj.get("theme_setting").and_then(|x| x.as_str()).and_then(Theme::parse))
        .unwrap_or(Theme::Dark);

    let language = obj
        .get("language")
        .and_then(|x| x.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);

    let accent = obj
        .get("accent")
        .and_then(|x| x.as_str())
        .and_then(parse_hex)
        .unwrap_or(Rgb::new(240, 103, 114));

    let font = obj
        .get("font")
        .and_then(|x| x.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Segoe UI Variable Text")
        .to_string();

    let text_percent = obj
        .get("text_percent")
        .and_then(|x| x.as_f64())
        .map(|n| n as f32)
        .unwrap_or(100.0)
        .clamp(75.0, 150.0);

    let material = obj
        .get("material")
        .and_then(|x| x.as_str())
        .unwrap_or("solid")
        .to_string();

    let glass = obj.get("glass").and_then(|g| g.as_object()).map(|go| {
        let num = |k: &str| go.get(k).and_then(|x| x.as_f64()).unwrap_or(50.0) as f32;
        GlassParams {
            frost: num("frost"),
            tint: num("tint"),
            refraction: num("refraction"),
            saturation: num("saturation"),
            surface: num("surface"),
        }
    });

    let mut colors = BTreeMap::new();
    if let Some(map) = obj.get("colors").and_then(|x| x.as_object()) {
        for (k, val) in map {
            if let Some(s) = val.as_str()
                && let Some(rgba) = parse_color_rgba_hex(s)
            {
                colors.insert(k.clone(), rgba);
            }
        }
    }

    Some(LookSnapshot {
        theme,
        language,
        accent,
        font,
        text_percent,
        material,
        glass,
        colors,
    })
}

pub fn load_look(path: Option<&Path>, cli_theme: Option<Theme>) -> LookSnapshot {
    if let Some(p) = path
        && let Ok(raw) = std::fs::read_to_string(p)
        && let Some(snap) = parse_look_json(&raw)
    {
        return snap;
    }
    LookSnapshot {
        theme: cli_theme.unwrap_or(Theme::Black),
        language: None,
        accent: Rgb::WHITE,
        font: "Segoe UI Variable Text".to_string(),
        text_percent: 100.0,
        material: "solid".to_string(),
        glass: None,
        colors: BTreeMap::new(),
    }
}

pub fn system_uses_dark_mode() -> bool {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::ERROR_SUCCESS;
        use windows::Win32::System::Registry::{
            HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, RegCloseKey, RegOpenKeyExW, RegQueryValueExW,
        };
        use windows::core::PCWSTR;

        let sub: Vec<u16> = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let name: Vec<u16> = "AppsUseLightTheme"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let mut hkey = HKEY::default();
        let st = unsafe {
            RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(sub.as_ptr()), 0, KEY_QUERY_VALUE, &mut hkey)
        };
        if st != ERROR_SUCCESS {
            return true;
        }
        let mut val = 0u32;
        let mut size = 4u32;
        let st = unsafe {
            RegQueryValueExW(
                hkey,
                PCWSTR(name.as_ptr()),
                None,
                None,
                Some(&mut val as *mut u32 as *mut u8),
                Some(&mut size),
            )
        };
        unsafe { let _ = RegCloseKey(hkey); }
        if st == ERROR_SUCCESS {
            return val == 0;
        }
        true
    }
    #[cfg(not(windows))]
    {
        true
    }
}

#[allow(clippy::too_many_arguments)]
pub fn resolve_palette_with_options(
    snap: &LookSnapshot,
    preset: StylePreset,
    follow_look: bool,
    follow_material: bool,
    follow_accent: bool,
    follow_font: bool,
) -> Palette {
    let sys_dark = system_uses_dark_mode();
    let effective_preset = if follow_look { preset } else { StylePreset::Classic };

    let (is_dark, is_black, material, def_win, def_win_a, def_sb, def_sb_a, def_ct, def_ct_a, def_card) =
        match effective_preset {
            StylePreset::RustyFiles => {
                let d = snap.theme.is_dark(sys_dark);
                let b = snap.theme == Theme::Black;
                let mat = if follow_material {
                    snap.material.clone()
                } else {
                    "solid".to_string()
                };
                let (win, wa, ct, ca, card) = if b {
                    (Rgb::BLACK, 255u8, Rgb::BLACK, 255u8, Rgb::new(14, 14, 16))
                } else if d {
                    let is_mat = matches!(mat.to_ascii_lowercase().as_str(), "mica" | "mica_alt" | "tabbed" | "acrylic" | "glass");
                    (
                        Rgb::new(26, 26, 30),
                        if is_mat { 140 } else { 255 },
                        Rgb::new(20, 20, 22),
                        if is_mat { 185 } else { 255 },
                        Rgb::new(40, 40, 44),
                    )
                } else {
                    (Rgb::new(243, 243, 246), 255, Rgb::new(249, 249, 251), 255, Rgb::WHITE)
                };
                (d, b, mat, win, wa, win, if wa < 255 { 40 } else { 255 }, ct, ca, card)
            }
            StylePreset::Classic => (
                true, true, "solid".into(),
                Rgb::BLACK, 255, Rgb::new(8, 8, 10), 255, Rgb::BLACK, 255, Rgb::new(18, 18, 22),
            ),
            StylePreset::Smoked => (
                true, false, "mica".into(),
                Rgb::new(22, 22, 26), 175, Rgb::new(14, 14, 18), 80, Rgb::new(24, 24, 28), 210, Rgb::new(42, 42, 48),
            ),
            StylePreset::Frosted => (
                true, false, "acrylic".into(),
                Rgb::new(34, 34, 42), 145, Rgb::new(20, 20, 26), 60, Rgb::new(28, 28, 36), 175, Rgb::new(50, 50, 60),
            ),
            StylePreset::Liquid => (
                true, false, "acrylic".into(),
                Rgb::new(28, 30, 38), 115, Rgb::new(12, 14, 20), 40, Rgb::new(22, 24, 32), 150, Rgb::new(44, 46, 56),
            ),
            StylePreset::Light => (
                false, false, "solid".into(),
                Rgb::new(242, 242, 246), 255, Rgb::new(234, 234, 240), 255, Rgb::new(248, 248, 250), 255, Rgb::WHITE,
            ),
        };

    let use_rf_colors = effective_preset == StylePreset::RustyFiles && follow_look;
    let pick_rgba = |key: &str, fb_rgb: Rgb, fb_a: u8| -> (Rgb, u8) {
        if !use_rf_colors {
            return (fb_rgb, fb_a);
        }
        match snap.colors.get(key) {
            Some(&(rgb, alpha)) => (rgb, alpha),
            None => (fb_rgb, fb_a),
        }
    };
    let pick_rgb = |key: &str, base: Rgb, fallback: Rgb| -> Rgb {
        if !use_rf_colors {
            return fallback;
        }
        match snap.colors.get(key) {
            Some(&(rgb, alpha)) if alpha == 255 => rgb,
            Some(&(rgb, alpha)) if alpha > 0 => blend_over_rgb(base, rgb, alpha as f32 / 255.0),
            _ => fallback,
        }
    };

    let (window, mut window_alpha) = pick_rgba("window", def_win, def_win_a);
    let (sidebar, mut sidebar_alpha) = pick_rgba("sidebar", def_sb, def_sb_a);
    let (content, mut content_alpha) = pick_rgba("content", def_ct, def_ct_a);
    if !matches!(material.to_ascii_lowercase().as_str(), "mica" | "mica_alt" | "tabbed" | "acrylic" | "glass") {
        window_alpha = 255;
        sidebar_alpha = 255;
        content_alpha = 255;
    }

    let card = pick_rgb("card", content, def_card);
    let card_alt = if is_dark {
        blend_over_rgb(card, Rgb::WHITE, 0.06)
    } else {
        blend_over_rgb(card, Rgb::BLACK, 0.05)
    };

    let text = pick_rgb("text", card, if is_dark { Rgb::new(244, 244, 248) } else { Rgb::new(18, 18, 22) });
    let text_secondary = pick_rgb("text_secondary", card, if is_dark { Rgb::new(178, 178, 188) } else { Rgb::new(82, 82, 92) });
    let text_tertiary = pick_rgb("text_tertiary", card, if is_dark { Rgb::new(128, 128, 138) } else { Rgb::new(130, 130, 140) });

    let border_default = if is_black {
        Rgb::new(36, 36, 40)
    } else if is_dark {
        Rgb::new(62, 62, 68)
    } else {
        Rgb::new(216, 216, 224)
    };
    let border = pick_rgb("border", card, border_default);
    let divider = pick_rgb("divider", content, border_default);

    let accent = if follow_accent && follow_look {
        snap.accent
    } else if is_dark {
        Rgb::new(240, 103, 114)
    } else {
        Rgb::new(214, 64, 78)
    };
    let accent_text = pick_rgb("accent_text", accent, crate::color_core::best_fg(accent));

    let hover = pick_rgb(
        "hover",
        card,
        if is_dark { blend_over_rgb(card, Rgb::WHITE, 0.08) } else { blend_over_rgb(card, Rgb::BLACK, 0.06) },
    );
    let pressed = pick_rgb(
        "pressed",
        card,
        if is_dark { blend_over_rgb(card, Rgb::WHITE, 0.14) } else { blend_over_rgb(card, Rgb::BLACK, 0.11) },
    );
    let selection = pick_rgb(
        "selection",
        card,
        if is_dark { blend_over_rgb(card, Rgb::WHITE, 0.11) } else { blend_over_rgb(card, Rgb::BLACK, 0.08) },
    );
    let focus_ring = if is_dark {
        blend_over_rgb(card, accent, 0.72)
    } else {
        blend_over_rgb(card, accent, 0.85)
    };
    let danger = pick_rgb(
        "danger",
        card,
        if is_dark { Rgb::new(255, 130, 145) } else { Rgb::new(196, 40, 56) },
    );
    let success = if is_dark { Rgb::new(225, 225, 232) } else { Rgb::new(34, 34, 40) };
    let font = if follow_font && follow_look {
        snap.font.clone()
    } else {
        "Segoe UI Variable Text".to_string()
    };

    Palette {
        is_dark,
        is_black,
        material,
        window,
        window_alpha,
        sidebar,
        sidebar_alpha,
        content,
        content_alpha,
        card,
        card_alt,
        text,
        text_secondary,
        text_tertiary,
        border,
        divider,
        accent,
        accent_text,
        hover,
        pressed,
        selection,
        focus_ring,
        danger,
        success,
        font,
        text_scale: (snap.text_percent / 100.0).clamp(0.8, 1.35),
    }
}

pub fn resolve_palette(snap: &LookSnapshot, follow_look: bool) -> Palette {
    resolve_palette_with_options(snap, StylePreset::RustyFiles, follow_look, true, true, true)
}
