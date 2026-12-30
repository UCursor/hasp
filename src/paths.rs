//! Add-on data directory resolution and environment overrides.
//! Portions adapted from mrpicker (c) 2026 MrNizzy, MIT.

use std::path::{Path, PathBuf};

pub const APP_DIR_NAME: &str = "toolbx-plus";
pub const CONFIG_FILE_NAME: &str = "settings.toml";
pub const LAUNCH_FILE_NAME: &str = "launch.toml";
pub const STATE_FILE_NAME: &str = "toolbx-plus-state.json";
pub const CONFIG_DIR_ENV: &str = "TOOLBX_PLUS_CONFIG_DIR";

pub fn config_dir() -> Option<PathBuf> {
    if let Some(over) = std::env::var_os(CONFIG_DIR_ENV)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
    {
        return Some(over);
    }
    #[cfg(windows)]
    {
        std::env::var_os("APPDATA")
            .filter(|s| !s.is_empty())
            .map(|base| PathBuf::from(base).join(APP_DIR_NAME))
    }
    #[cfg(not(windows))]
    {
        std::env::var_os("XDG_CONFIG_HOME")
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
            .map(|base| base.join(APP_DIR_NAME))
    }
}

pub fn local_data_dir() -> Option<PathBuf> {
    if let Some(over) = std::env::var_os(CONFIG_DIR_ENV)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
    {
        return Some(over);
    }
    #[cfg(windows)]
    {
        std::env::var_os("LOCALAPPDATA")
            .filter(|s| !s.is_empty())
            .map(|base| PathBuf::from(base).join(APP_DIR_NAME))
    }
    #[cfg(not(windows))]
    {
        config_dir()
    }
}

pub fn config_file_in(dir: &Path) -> PathBuf {
    dir.join(CONFIG_FILE_NAME)
}

pub fn launch_file_in(dir: &Path) -> PathBuf {
    dir.join(LAUNCH_FILE_NAME)
}

pub fn state_file_in(dir: &Path) -> PathBuf {
    dir.join(STATE_FILE_NAME)
}

pub fn config_file() -> Option<PathBuf> {
    config_dir().map(|d| config_file_in(&d))
}

pub fn launch_file() -> Option<PathBuf> {
    config_dir().map(|d| launch_file_in(&d))
}

pub fn state_file() -> Option<PathBuf> {
    local_data_dir().map(|d| state_file_in(&d))
}

pub fn atomic_write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension(format!(
        "{}.tmp",
        path.extension()
            .and_then(|e| e.to_str())
            .unwrap_or("dat")
    ));
    std::fs::write(&tmp, bytes)?;
    if let Err(err) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(path);
        if let Err(err2) = std::fs::rename(&tmp, path) {
            let _ = std::fs::remove_file(&tmp);
            return Err(if err2.kind() != std::io::ErrorKind::NotFound {
                err2
            } else {
                err
            });
        }
    }
    Ok(())
}
