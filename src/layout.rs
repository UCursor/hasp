//! Add-on installation layout detection and Run-key path safety checks.
//! Portions adapted from mrpicker (c) 2026 MrNizzy, MIT.

use std::path::{Component, Path, PathBuf};

pub const INSTALLED_FILE_NAME: &str = "installed.json";
pub const HOST_EXE_NAME: &str = "toolbx-plus.exe";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledInfo {
    pub version: String,
    pub exe: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Layout {
    Standalone,
    /// `<addons_root>/<id>/<version>/<exe>` (rustyfiles v1.3+ layout)
    Addon {
        addon_root: PathBuf,
        version: String,
    },
}

impl Layout {
    pub fn detect(exe_path: &Path) -> Layout {
        // Check `<exe_dir>/installed.json` (legacy) or `<exe_dir>/../installed.json` (versioned layout).
        if let Some(dir) = exe_path.parent() {
            if let Some(info) = read_installed_json(dir)
                && exe_matches(exe_path, &info.exe)
            {
                return Layout::Addon {
                    addon_root: dir.to_path_buf(),
                    version: info.version,
                };
            }
            if let Some(parent) = dir.parent()
                && let Some(info) = read_installed_json(parent)
                && exe_matches(exe_path, &info.exe)
            {
                return Layout::Addon {
                    addon_root: parent.to_path_buf(),
                    version: info.version,
                };
            }
        }
        Layout::Standalone
    }

    pub fn root(&self) -> Option<&Path> {
        match self {
            Layout::Addon { addon_root, .. } => Some(addon_root),
            Layout::Standalone => None,
        }
    }

    /// Stable target path for Run-key autostart (prefers `current/<exe>` junction).
    pub fn run_target(&self, current_exe: &Path) -> PathBuf {
        match self {
            Layout::Addon { addon_root, .. } => {
                let current = addon_root.join("current").join(HOST_EXE_NAME);
                if current.exists() {
                    current
                } else {
                    current_exe.to_path_buf()
                }
            }
            Layout::Standalone => current_exe.to_path_buf(),
        }
    }
}

fn exe_matches(exe_path: &Path, expected: &str) -> bool {
    exe_path
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case(expected))
}

pub fn valid_installed_version(version: &str) -> bool {
    let parts: Vec<&str> = version.split('.').collect();
    parts.len() == 3
        && parts
            .iter()
            .all(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
}

pub fn valid_exe_name(exe: &str) -> bool {
    !exe.is_empty() && exe != "." && exe != ".." && !exe.contains(['/', '\\', ':', '\0'])
}

pub fn parse_installed_json(input: &str) -> Option<InstalledInfo> {
    let value: serde_json::Value = serde_json::from_str(input).ok()?;
    let obj = value.as_object()?;
    let version = obj.get("version")?.as_str()?;
    let exe = obj.get("exe")?.as_str()?;
    if !valid_installed_version(version) || !valid_exe_name(exe) {
        return None;
    }
    Some(InstalledInfo {
        version: version.to_string(),
        exe: exe.to_string(),
    })
}

fn read_installed_json(dir: &Path) -> Option<InstalledInfo> {
    let raw = std::fs::read_to_string(dir.join(INSTALLED_FILE_NAME)).ok()?;
    parse_installed_json(&raw)
}

fn quote_argument(arg: &str) -> String {
    if arg.is_empty() || arg.contains([' ', '\t', '"']) {
        format!("\"{}\"", arg.replace('"', "\\\""))
    } else {
        arg.to_string()
    }
}

pub fn format_run_value(exe: &Path, args: &[&str]) -> String {
    let mut out = format!("\"{}\"", exe.display());
    for arg in args {
        out.push(' ');
        out.push_str(&quote_argument(arg));
    }
    out
}

pub fn parse_run_value(value: &str) -> Option<(PathBuf, Vec<String>)> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(rest) = trimmed.strip_prefix('"') {
        let end = rest.find('"')?;
        let exe = &rest[..end];
        if exe.is_empty() {
            return None;
        }
        Some((PathBuf::from(exe), split_args(&rest[end + 1..])))
    } else {
        let mut parts = trimmed.splitn(2, char::is_whitespace);
        let exe = parts.next()?;
        if exe.is_empty() {
            return None;
        }
        let args = parts.next().map(split_args).unwrap_or_default();
        Some((PathBuf::from(exe), args))
    }
}

fn split_args(input: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut has_token = false;
    for ch in input.chars() {
        if ch == '"' {
            in_quotes = !in_quotes;
            has_token = true;
        } else if ch.is_whitespace() && !in_quotes {
            if has_token {
                args.push(std::mem::take(&mut cur));
                has_token = false;
            }
        } else {
            cur.push(ch);
            has_token = true;
        }
    }
    if has_token {
        args.push(cur);
    }
    args
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Part {
    Prefix(String),
    Root,
    Normal(String),
}

fn normalize(path: &Path) -> Option<Vec<Part>> {
    let mut out = Vec::new();
    for c in path.components() {
        match c {
            Component::Prefix(p) => out.push(Part::Prefix(p.as_os_str().to_string_lossy().to_lowercase())),
            Component::RootDir => out.push(Part::Root),
            Component::CurDir => {}
            Component::ParentDir => match out.last() {
                Some(Part::Normal(_)) => {
                    out.pop();
                }
                _ => return None,
            },
            Component::Normal(s) => out.push(Part::Normal(s.to_string_lossy().to_lowercase())),
        }
    }
    Some(out)
}

pub fn path_inside_root(candidate: &Path, root: &Path) -> bool {
    let (Some(cand), Some(rt)) = (normalize(candidate), normalize(root)) else {
        return false;
    };
    cand.len() > rt.len() && cand.starts_with(&rt)
}

pub fn run_value_inside(value: &str, addon_root: &Path) -> bool {
    parse_run_value(value).is_some_and(|(exe, _)| path_inside_root(&exe, addon_root))
}
