//! Recent color pick history (unique lowercase hex, newest first, persisted atomically).
//! Uses zero-dependency `json_mini`. Portions adapted from mrpicker (c) 2026 MrNizzy, MIT.

use crate::color_core::{Rgb, parse_hex};
use crate::json_mini::{JsonValue, parse, stringify};
use crate::paths::atomic_write;
use std::collections::BTreeMap;
use std::path::Path;

pub const MAX_HISTORY: usize = 24;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct History {
    pub colors: Vec<String>,
}

impl History {
    pub fn push(&mut self, color: Rgb) {
        let hex = color.to_hex_lower();
        self.colors.retain(|c| !c.eq_ignore_ascii_case(&hex));
        self.colors.insert(0, hex);
        self.colors.truncate(MAX_HISTORY);
    }

    pub fn clear(&mut self) {
        self.colors.clear();
    }

    pub fn parsed(&self) -> Vec<Rgb> {
        self.colors.iter().filter_map(|s| parse_hex(s)).collect()
    }

    pub fn load(path: &Path) -> Self {
        let Ok(raw) = std::fs::read_to_string(path) else {
            return Self::default();
        };
        let mut h = Self::default();
        if let Ok(v) = parse(&raw)
            && let Some(arr) = v.get("colors").and_then(|x| x.as_array())
        {
            for item in arr {
                if let Some(s) = item.as_str()
                    && let Some(rgb) = parse_hex(s)
                {
                    let hex = rgb.to_hex_lower();
                    if !h.colors.contains(&hex) {
                        h.colors.push(hex);
                    }
                }
            }
        }
        h.colors.truncate(MAX_HISTORY);
        h
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let mut obj = BTreeMap::new();
        let arr = self.colors.iter().cloned().map(JsonValue::Str).collect();
        obj.insert("colors".to_string(), JsonValue::Array(arr));
        let json = stringify(&JsonValue::Object(obj));
        atomic_write(path, json.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn push_dedups_and_caps() {
        let mut h = History::default();
        h.push(Rgb::new(0x11, 0x22, 0x33));
        h.push(Rgb::new(0xaa, 0xbb, 0xcc));
        h.push(Rgb::new(0x11, 0x22, 0x33));
        assert_eq!(h.colors, vec!["#112233", "#aabbcc"]);
        for i in 0..30u8 {
            h.push(Rgb::new(i, 0, 0));
        }
        assert_eq!(h.colors.len(), MAX_HISTORY);
    }
}
