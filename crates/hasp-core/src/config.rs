//! Tolerant zero-dependency TOML configuration loading and atomic saving for hasp.

use crate::color_core::ColorFormat;
use crate::hotkey_spec::{
    DEFAULT_HOTKEY_LAUNCH, DEFAULT_HOTKEY_PICK, DEFAULT_HOTKEY_PIN, DEFAULT_HOTKEY_RULER,
    DEFAULT_HOTKEY_ZOOM,
};
use crate::launch_spec::{LaunchEntry, LaunchKind, validate_entry};
use crate::measure::Unit;
use crate::paths::atomic_write;
use crate::toml_mini::{TomlValue, escape_basic_string, format_str_array, parse};
use std::path::Path;

#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    pub onboarding_done: bool,
    pub last_seen_version: String,
    pub enable_pick_hotkey: bool,
    pub enable_ruler_hotkey: bool,
    pub enable_zoom_hotkey: bool,
    pub enable_launch_hotkey: bool,
    pub enable_pin_hotkey: bool,
    pub hotkey_pick: String,
    pub hotkey_ruler: String,
    pub hotkey_launch: String,
    pub hotkey_zoom: String,
    pub hotkey_pin: String,
    pub pin_density: String,
    pub pin_save_crops: bool,
    pub color_format: String,
    pub ruler_unit: String,
    pub ruler_angle_snap: bool,
    pub show_toast: bool,
    pub glass_fx: bool,
    pub hold_hint: bool,
    pub autostart: bool,
    pub follow_look: bool,
    pub style_preset: String,
    pub follow_material: bool,
    pub follow_accent: bool,
    pub follow_font: bool,
    pub loupe_zoom: u8,
    pub hyperzoom_scale: u8,
    pub hyperzoom_grid: bool,
    pub zoom_mode: String,
}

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
            hotkey_pick: DEFAULT_HOTKEY_PICK.to_string(),
            hotkey_ruler: DEFAULT_HOTKEY_RULER.to_string(),
            hotkey_launch: DEFAULT_HOTKEY_LAUNCH.to_string(),
            hotkey_zoom: DEFAULT_HOTKEY_ZOOM.to_string(),
            hotkey_pin: DEFAULT_HOTKEY_PIN.to_string(),
            pin_density: "style".to_string(),
            pin_save_crops: true,
            color_format: ColorFormat::HexLower.id().to_string(),
            ruler_unit: Unit::Px.id().to_string(),
            ruler_angle_snap: true,
            show_toast: false,
            glass_fx: true,
            hold_hint: true,
            autostart: false,
            follow_look: true,
            style_preset: "rustyfiles".to_string(),
            follow_material: true,
            follow_accent: true,
            follow_font: true,
            loupe_zoom: 12,
            hyperzoom_scale: 3,
            hyperzoom_grid: true,
            zoom_mode: "hold".to_string(),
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

    pub fn from_toml_str(raw: &str) -> Self {
        let mut cfg = Self::default();
        let Ok(doc) = parse(raw) else {
            return cfg;
        };
        let get_bool = |k: &str, d: bool| doc.get(k).and_then(TomlValue::as_bool).unwrap_or(d);
        let get_str = |k: &str, d: &str| doc.get(k).and_then(TomlValue::as_str).unwrap_or(d).to_string();
        let get_u8 = |k: &str, d: u8| doc.get(k).and_then(TomlValue::as_u8).unwrap_or(d);

        cfg.onboarding_done = get_bool("onboarding_done", cfg.onboarding_done);
        cfg.last_seen_version = get_str("last_seen_version", &cfg.last_seen_version);
        cfg.enable_pick_hotkey = get_bool("enable_pick_hotkey", true);
        cfg.enable_ruler_hotkey = get_bool("enable_ruler_hotkey", true);
        cfg.enable_zoom_hotkey = get_bool("enable_zoom_hotkey", true);
        cfg.enable_launch_hotkey = get_bool("enable_launch_hotkey", true);
        cfg.enable_pin_hotkey = get_bool("enable_pin_hotkey", true);
        cfg.hotkey_pick = get_str("hotkey_pick", DEFAULT_HOTKEY_PICK);
        cfg.hotkey_ruler = get_str("hotkey_ruler", DEFAULT_HOTKEY_RULER);
        cfg.hotkey_launch = get_str("hotkey_launch", DEFAULT_HOTKEY_LAUNCH);
        cfg.hotkey_zoom = get_str("hotkey_zoom", DEFAULT_HOTKEY_ZOOM);
        cfg.hotkey_pin = get_str("hotkey_pin", DEFAULT_HOTKEY_PIN);
        cfg.pin_density = get_str("pin_density", "style");
        cfg.pin_save_crops = get_bool("pin_save_crops", true);
        cfg.color_format = get_str("color_format", ColorFormat::HexLower.id());
        cfg.ruler_unit = get_str("ruler_unit", Unit::Px.id());
        cfg.ruler_angle_snap = get_bool("ruler_angle_snap", true);
        cfg.show_toast = false;
        cfg.glass_fx = get_bool("glass_fx", true);
        cfg.hold_hint = get_bool("hold_hint", true);
        cfg.autostart = get_bool("autostart", false);
        cfg.follow_look = get_bool("follow_look", true);
        cfg.style_preset = get_str("style_preset", "rustyfiles");
        cfg.follow_material = get_bool("follow_material", true);
        cfg.follow_accent = get_bool("follow_accent", true);
        cfg.follow_font = get_bool("follow_font", true);
        cfg.loupe_zoom = get_u8("loupe_zoom", 12);
        if cfg.loupe_zoom == 0 { cfg.loupe_zoom = 12; }
        cfg.hyperzoom_scale = get_u8("hyperzoom_scale", 3);
        if cfg.hyperzoom_scale == 0 { cfg.hyperzoom_scale = 3; }
        cfg.hyperzoom_grid = get_bool("hyperzoom_grid", true);
        let zm = get_str("zoom_mode", "hold");
        cfg.zoom_mode = if zm.eq_ignore_ascii_case("toggle") { "toggle".into() } else { "hold".into() };
        cfg
    }

    pub fn to_toml_string(&self) -> String {
        let mut s = String::with_capacity(512);
        macro_rules! kv_bool { ($k:ident) => { s.push_str(&format!("{} = {}\n", stringify!($k), self.$k)); }; }
        macro_rules! kv_str { ($k:ident) => { s.push_str(&format!("{} = {}\n", stringify!($k), escape_basic_string(&self.$k))); }; }
        macro_rules! kv_num { ($k:ident) => { s.push_str(&format!("{} = {}\n", stringify!($k), self.$k)); }; }
        kv_bool!(onboarding_done);
        kv_str!(last_seen_version);
        kv_bool!(enable_pick_hotkey);
        kv_bool!(enable_ruler_hotkey);
        kv_bool!(enable_zoom_hotkey);
        kv_bool!(enable_launch_hotkey);
        kv_bool!(enable_pin_hotkey);
        kv_str!(hotkey_pick);
        kv_str!(hotkey_ruler);
        kv_str!(hotkey_launch);
        kv_str!(hotkey_zoom);
        kv_str!(hotkey_pin);
        kv_str!(pin_density);
        kv_bool!(pin_save_crops);
        kv_str!(color_format);
        kv_str!(ruler_unit);
        kv_bool!(ruler_angle_snap);
        kv_bool!(show_toast);
        kv_bool!(glass_fx);
        kv_bool!(hold_hint);
        kv_bool!(autostart);
        kv_bool!(follow_look);
        kv_str!(style_preset);
        kv_bool!(follow_material);
        kv_bool!(follow_accent);
        kv_bool!(follow_font);
        kv_num!(loupe_zoom);
        kv_num!(hyperzoom_scale);
        kv_bool!(hyperzoom_grid);
        kv_str!(zoom_mode);
        s
    }

    pub fn load(path: &Path) -> Self {
        let Ok(raw) = std::fs::read_to_string(path) else {
            return Self::default();
        };
        Self::from_toml_str(&raw)
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        atomic_write(path, self.to_toml_string().as_bytes())
    }
}

/// Starts EMPTY: no default apps and no website launch entries.
pub fn load_launch_entries(path: &Path) -> Vec<LaunchEntry> {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    parse_launch_entries(&raw)
}

pub fn parse_launch_entries(raw: &str) -> Vec<LaunchEntry> {
    let Ok(doc) = parse(raw) else {
        return Vec::new();
    };
    let Some(items) = doc.get("entries").and_then(TomlValue::as_array_of_tables) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for t in items {
        let id = t.get("id").and_then(TomlValue::as_str).unwrap_or_default().to_string();
        let title = t.get("title").and_then(TomlValue::as_str).unwrap_or_default().to_string();
        let kind = match t.get("kind").and_then(TomlValue::as_str).unwrap_or("exe") {
            "folder" => LaunchKind::Folder,
            "url" => LaunchKind::Url,
            _ => LaunchKind::Exe,
        };
        let target = t.get("target").and_then(TomlValue::as_str).unwrap_or_default().to_string();
        let args = t.get("args").and_then(TomlValue::as_str_array).unwrap_or_default();
        let working_dir = t.get("working_dir").and_then(TomlValue::as_str).map(String::from);
        let hotkey = t.get("hotkey").and_then(TomlValue::as_str).map(String::from);
        let entry = LaunchEntry { id, title, kind, target, args, working_dir, hotkey };
        if entry.kind != LaunchKind::Url && validate_entry(&entry).is_ok() {
            out.push(entry);
        }
    }
    out
}

pub fn format_launch_entries(entries: &[LaunchEntry]) -> String {
    let mut s = String::new();
    for e in entries.iter().filter(|e| e.kind != LaunchKind::Url) {
        s.push_str("[[entries]]\n");
        s.push_str(&format!("id = {}\n", escape_basic_string(&e.id)));
        s.push_str(&format!("title = {}\n", escape_basic_string(&e.title)));
        let k = match e.kind {
            LaunchKind::Exe => "exe",
            LaunchKind::Folder => "folder",
            LaunchKind::Url => "url",
        };
        s.push_str(&format!("kind = {}\n", escape_basic_string(k)));
        s.push_str(&format!("target = {}\n", escape_basic_string(&e.target)));
        if !e.args.is_empty() {
            s.push_str(&format!("args = {}\n", format_str_array(&e.args)));
        }
        if let Some(ref wd) = e.working_dir {
            s.push_str(&format!("working_dir = {}\n", escape_basic_string(wd)));
        }
        if let Some(ref hk) = e.hotkey {
            s.push_str(&format!("hotkey = {}\n", escape_basic_string(hk)));
        }
        s.push('\n');
    }
    s
}

pub fn save_launch_entries(path: &Path, entries: &[LaunchEntry]) -> std::io::Result<()> {
    atomic_write(path, format_launch_entries(entries).as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_round_trip() {
        let mut cfg = Config::default();
        cfg.onboarding_done = true;
        cfg.last_seen_version = "0.7.1".into();
        cfg.hotkey_zoom = "Ctrl+Shift+Z".into();
        cfg.zoom_mode = "toggle".into();
        cfg.loupe_zoom = 16;
        let parsed = Config::from_toml_str(&cfg.to_toml_string());
        assert_eq!(parsed, cfg);
        assert!(parsed.is_zoom_toggle());
    }

    #[test]
    fn launch_entries_round_trip_and_filter_urls() {
        let list = vec![
            LaunchEntry {
                id: "calc".into(),
                title: "Calc".into(),
                kind: LaunchKind::Exe,
                target: r"C:\Windows\System32\calc.exe".into(),
                args: vec!["--a".into()],
                working_dir: Some(r"C:\Temp".into()),
                hotkey: Some("Alt+C".into()),
            },
            LaunchEntry {
                id: "web".into(),
                title: "Site".into(),
                kind: LaunchKind::Url,
                target: "https://example.com".into(),
                args: vec![],
                working_dir: None,
                hotkey: None,
            },
        ];
        let back = parse_launch_entries(&format_launch_entries(&list));
        assert_eq!(back.len(), 1);
        assert_eq!(back[0], list[0]);
    }
}
