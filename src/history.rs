//! Recent color pick history (unique lowercase hex, newest first, persisted atomically).
//! Portions adapted from mrpicker (c) 2026 MrNizzy, MIT.

use crate::color_core::{Rgb, parse_hex};
use crate::paths::atomic_write;
use serde::{Deserialize, Serialize};
use std::path::Path;

pub const MAX_HISTORY: usize = 24;

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct History {
    #[serde(default)]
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
        let mut h: Self = serde_json::from_str(&raw).unwrap_or_default();
        let mut seen = Vec::with_capacity(h.colors.len());
        for c in h.colors.drain(..) {
            if let Some(rgb) = parse_hex(&c) {
                let hex = rgb.to_hex_lower();
                if !seen.contains(&hex) {
                    seen.push(hex);
                }
            }
        }
        seen.truncate(MAX_HISTORY);
        h.colors = seen;
        h
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        atomic_write(path, json.as_bytes())
    }
}
