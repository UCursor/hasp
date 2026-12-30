//! Tolerant TOML configuration loading and atomic saving for toolbx+.

use crate::color_core::ColorFormat;
use crate::hotkey::{
    DEFAULT_HOTKEY_LAUNCH, DEFAULT_HOTKEY_PICK, DEFAULT_HOTKEY_PIN, DEFAULT_HOTKEY_RULER,
    DEFAULT_HOTKEY_ZOOM,
};
use crate::launch_spec::{LaunchEntry, LaunchKind, validate_entry};
use crate::measure::Unit;
use crate::paths::atomic_write;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Config {
    #[serde(default)]
    pub onboarding_done: bool,
    #[serde(default)]
    pub last_seen_version: String,
    #[serde(default = "default_true")]
    pub enable_pick_hotkey: bool,
    #[serde(default = "default_true")]
    pub enable_ruler_hotkey: bool,
    #[serde(default = "default_true")]
    pub enable_zoom_hotkey: bool,
    #[serde(default = "default_true")]
    pub enable_launch_hotkey: bool,
    #[serde(default = "default_true")]
    pub enable_pin_hotkey: bool,
    #[serde(default = "default_pick_hotkey")]
    pub hotkey_pick: String,
    #[serde(default = "default_ruler_hotkey")]
    pub hotkey_ruler: String,
    #[serde(default = "default_launch_hotkey")]
    pub hotkey_launch: String,
    #[serde(default = "default_zoom_hotkey")]
    pub hotkey_zoom: String,
    #[serde(default = "default_pin_hotkey")]
    pub hotkey_pin: String,
    #[serde(default = "default_pin_density")]
    pub pin_density: String,
    #[serde(default = "default_true")]
    pub pin_save_crops: bool,
    #[serde(default = "default_color_format")]
    pub color_format: String,
    #[serde(default = "default_ruler_unit")]
    pub ruler_unit: String,
    #[serde(default = "default_true")]
    pub ruler_angle_snap: bool,
    #[serde(default)]
    pub show_toast: bool,
    #[serde(default = "default_true")]
    pub glass_fx: bool,
    #[serde(default = "default_true")]
    pub hold_hint: bool,
    #[serde(default)]
    pub autostart: bool,
    #[serde(default = "default_true")]
    pub follow_look: bool,
    #[serde(default = "default_style_preset")]
    pub style_preset: String,
    #[serde(default = "default_true")]
    pub follow_material: bool,
    #[serde(default = "default_true")]
    pub follow_accent: bool,
    #[serde(default = "default_true")]
    pub follow_font: bool,
    #[serde(default = "default_loupe_zoom")]
    pub loupe_zoom: u8,
    #[serde(default = "default_hyperzoom")]
    pub hyperzoom_scale: u8,
    #[serde(default = "default_true")]
    pub hyperzoom_grid: bool,
    #[serde(default = "default_zoom_mode")]
    pub zoom_mode: String,
}

fn default_pick_hotkey() -> String { DEFAULT_HOTKEY_PICK.to_string() }
fn default_ruler_hotkey() -> String { DEFAULT_HOTKEY_RULER.to_string() }
fn default_launch_hotkey() -> String { DEFAULT_HOTKEY_LAUNCH.to_string() }
fn default_zoom_hotkey() -> String { DEFAULT_HOTKEY_ZOOM.to_string() }
fn default_pin_hotkey() -> String { DEFAULT_HOTKEY_PIN.to_string() }
fn default_pin_density() -> String { "style".to_string() }
fn default_color_format() -> String { ColorFormat::HexLower.id().to_string() }
fn default_ruler_unit() -> String { Unit::Px.id().to_string() }
fn default_true() -> bool { true }
fn default_style_preset() -> String { "rustyfiles".to_string() }
fn default_loupe_zoom() -> u8 { 12 }
fn default_hyperzoom() -> u8 { 3 }
fn default_zoom_mode() -> String { "hold".to_string() }

impl Default for Config {
    fn default() -> Self {
        Self {
            onboarding_done: false,
            last_seen_version: String::new(),
            enable_pick_hotkey: true,
            enable_ruler_hotkey: true,
            enable_zoom_hotkey: true,
            enable_launch_hotkey: true,
            enable_pin_hotkey: true,
            hotkey_pick: default_pick_hotkey(),
            hotkey_ruler: default_ruler_hotkey(),
            hotkey_launch: default_launch_hotkey(),
            hotkey_zoom: default_zoom_hotkey(),
            hotkey_pin: default_pin_hotkey(),
            pin_density: default_pin_density(),
            pin_save_crops: true,
            color_format: default_color_format(),
            ruler_unit: default_ruler_unit(),
            ruler_angle_snap: true,
            show_toast: false,
            glass_fx: true,
            hold_hint: true,
            autostart: false,
            follow_look: true,
            style_preset: default_style_preset(),
            follow_material: true,
            follow_accent: true,
            follow_font: true,
            loupe_zoom: default_loupe_zoom(),
            hyperzoom_scale: default_hyperzoom(),
            hyperzoom_grid: true,
            zoom_mode: default_zoom_mode(),
        }
    }
}

impl Config {
    pub fn parsed_format(&self) -> ColorFormat {
        ColorFormat::parse_id(&self.color_format).unwrap_or(ColorFormat::HexLower)
    }
    pub fn parsed_unit(&self) -> Unit {
        Unit::parse(&self.ruler_unit).unwrap_or(Unit::Px)
    }
    pub fn parsed_preset(&self) -> crate::look::StylePreset {
        crate::look::StylePreset::parse(&self.style_preset)
    }
    pub fn parsed_pin_density(&self) -> crate::pin_core::PinDensity {
        crate::pin_core::PinDensity::parse(&self.pin_density)
    }
    pub fn clamped_zoom(&self) -> u8 {
        if self.loupe_zoom == 0 { 12 } else { self.loupe_zoom.clamp(6, 24) }
    }
    pub fn clamped_hyperzoom(&self) -> u8 {
        if self.hyperzoom_scale == 0 { 3 } else { self.hyperzoom_scale.clamp(2, 12) }
    }
    pub fn is_zoom_toggle(&self) -> bool {
        self.zoom_mode.trim().eq_ignore_ascii_case("toggle")
    }

    pub fn load(path: &Path) -> Self {
        let Ok(raw) = std::fs::read_to_string(path) else {
            return Self::default();
        };
        let mut cfg: Config = toml::from_str(&raw).unwrap_or_default();
        if cfg.loupe_zoom == 0 { cfg.loupe_zoom = 12; }
        if cfg.hyperzoom_scale == 0 { cfg.hyperzoom_scale = 3; }
        if !raw.contains("follow_look") { cfg.follow_look = true; }
        if !raw.contains("hold_hint") { cfg.hold_hint = true; }
        if !raw.contains("follow_material") { cfg.follow_material = true; }
        if !raw.contains("follow_accent") { cfg.follow_accent = true; }
        if !raw.contains("follow_font") { cfg.follow_font = true; }
        if !raw.contains("enable_pick_hotkey") { cfg.enable_pick_hotkey = true; }
        if !raw.contains("enable_ruler_hotkey") { cfg.enable_ruler_hotkey = true; }
        if !raw.contains("enable_zoom_hotkey") { cfg.enable_zoom_hotkey = true; }
        if !raw.contains("enable_launch_hotkey") { cfg.enable_launch_hotkey = true; }
        if !raw.contains("pin_save_crops") { cfg.pin_save_crops = true; }
        if !raw.contains("zoom_mode") || (!cfg.zoom_mode.eq_ignore_ascii_case("hold") && !cfg.zoom_mode.eq_ignore_ascii_case("toggle")) {
            cfg.zoom_mode = default_zoom_mode();
        }
        cfg.show_toast = false; // No ugly Windows balloon notifications!
        cfg
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let text = toml::to_string_pretty(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        atomic_write(path, text.as_bytes())
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct LaunchFile {
    #[serde(default)]
    entries: Vec<LaunchEntry>,
}

/// Starts EMPTY: no default apps and no website launch entries.
pub fn load_launch_entries(path: &Path) -> Vec<LaunchEntry> {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let Ok(parsed) = toml::from_str::<LaunchFile>(&raw) else {
        return Vec::new();
    };
    parsed
        .entries
        .into_iter()
        .filter(|e| e.kind != LaunchKind::Url && validate_entry(e).is_ok())
        .collect()
}

pub fn save_launch_entries(path: &Path, entries: &[LaunchEntry]) -> std::io::Result<()> {
    let filtered: Vec<LaunchEntry> = entries
        .iter()
        .filter(|e| e.kind != LaunchKind::Url)
        .cloned()
        .collect();
    let file = LaunchFile { entries: filtered };
    let text = toml::to_string_pretty(&file)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    atomic_write(path, text.as_bytes())
}
