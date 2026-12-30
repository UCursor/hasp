//! Fast, offline Installed Apps scanner for the built-in Shortcuts picker.
//! Walks Start Menu `.lnk` entries once (~20 ms) so users pick apps in one click
//! with real icons instead of digging through File Explorer!

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveredApp {
    pub title: String,
    pub path: String,
}

fn should_skip_name(lower: &str) -> bool {
    lower.contains("uninstall")
        || lower.contains("readme")
        || lower.contains("help")
        || lower.contains("manual")
        || lower.contains("documentation")
        || lower.contains("website")
        || lower.contains("license")
        || lower.contains("release notes")
        || lower.contains("changelog")
}

fn walk_dir(dir: &Path, depth: u8, out: &mut BTreeMap<String, DiscoveredApp>) {
    if depth > 4 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for ent in rd.flatten() {
        let path = ent.path();
        let Ok(ft) = ent.file_type() else {
            continue;
        };
        if ft.is_dir() {
            walk_dir(&path, depth + 1, out);
        } else if ft.is_file() {
            let ext = path
                .extension()
                .and_then(|s| s.to_str())
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_default();
            if ext != "lnk" && ext != "exe" {
                continue;
            }
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            let title = stem.trim();
            if title.is_empty() {
                continue;
            }
            let key = title.to_ascii_lowercase();
            if should_skip_name(&key) {
                continue;
            }
            out.entry(key).or_insert_with(|| DiscoveredApp {
                title: title.to_string(),
                path: path.display().to_string(),
            });
        }
    }
}

pub fn discover_installed_apps() -> Vec<DiscoveredApp> {
    let mut map: BTreeMap<String, DiscoveredApp> = BTreeMap::new();
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Some(p) = std::env::var_os("APPDATA") {
        roots.push(PathBuf::from(p).join(r"Microsoft\Windows\Start Menu\Programs"));
    }
    if let Some(p) = std::env::var_os("PROGRAMDATA") {
        roots.push(PathBuf::from(p).join(r"Microsoft\Windows\Start Menu\Programs"));
    }
    for root in roots {
        walk_dir(&root, 0, &mut map);
    }
    map.into_values().collect()
}

pub fn filter_apps<'a>(apps: &'a [DiscoveredApp], query: &str) -> Vec<&'a DiscoveredApp> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return apps.iter().collect();
    }
    apps.iter()
        .filter(|a| a.title.to_ascii_lowercase().contains(&q))
        .collect()
}
