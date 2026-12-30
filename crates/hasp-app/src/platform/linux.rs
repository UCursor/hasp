//! Linux backend for `hasp`.
//! Pure XDG `.desktop` autostart/scanner and socket path helpers are unit-tested
//! on all platforms. Native Wayland/X11/AT-SPI2/StatusNotifierItem hooks run on Linux.

use super::DiscoveredPlatformApp;
use std::path::{Path, PathBuf};

pub fn autostart_desktop_path(xdg_config_home: &Path) -> PathBuf {
    xdg_config_home.join("autostart").join("hasp.desktop")
}

pub fn ipc_socket_path(xdg_runtime_dir: &Path) -> PathBuf {
    xdg_runtime_dir.join("hasp.sock")
}

pub fn render_autostart_desktop(exe_path: &Path) -> String {
    format!(
        "[Desktop Entry]\nType=Application\nName=hasp\nComment=Fast offline utility suite for designers and AI workflows\nExec=\"{}\" --resident\nTerminal=false\nX-GNOME-Autostart-enabled=true\n",
        exe_path.display()
    )
}

/// Parses a freedesktop `.desktop` file's `[Desktop Entry]` section into a launchable app.
pub fn parse_desktop_entry(raw: &str) -> Option<DiscoveredPlatformApp> {
    let mut in_entry = false;
    let mut name: Option<String> = None;
    let mut exec: Option<String> = None;
    let mut no_display = false;
    let mut hidden = false;
    let mut kind = "Application";

    for line in raw.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        if t.starts_with('[') && t.ends_with(']') {
            in_entry = t == "[Desktop Entry]";
            continue;
        }
        if !in_entry {
            continue;
        }
        let Some((k, v)) = t.split_once('=') else { continue; };
        let key = k.trim();
        let val = v.trim();
        match key {
            "Type" => kind = val,
            "NoDisplay" => no_display = val.eq_ignore_ascii_case("true"),
            "Hidden" => hidden = val.eq_ignore_ascii_case("true"),
            "Name" if name.is_none() => name = Some(val.to_string()),
            "Exec" if exec.is_none() => {
                // Strip freedesktop field codes (%u, %U, %f, %F, etc.).
                let cleaned: Vec<&str> = val
                    .split_whitespace()
                    .filter(|tok| !(tok.len() == 2 && tok.starts_with('%')))
                    .collect();
                if !cleaned.is_empty() {
                    exec = Some(cleaned.join(" "));
                }
            }
            _ => {}
        }
    }

    if kind != "Application" || no_display || hidden {
        return None;
    }
    Some(DiscoveredPlatformApp {
        title: name?,
        path: exec?,
    })
}

#[allow(dead_code)]
pub fn discover_apps_in_dirs(roots: &[PathBuf]) -> Vec<DiscoveredPlatformApp> {
    let mut out = Vec::new();
    for root in roots {
        let Ok(rd) = std::fs::read_dir(root) else { continue; };
        for ent in rd.flatten() {
            let path = ent.path();
            if path.extension().and_then(|s| s.to_str()) != Some("desktop") {
                continue;
            }
            if let Ok(raw) = std::fs::read_to_string(&path)
                && let Some(app) = parse_desktop_entry(&raw)
            {
                out.push(app);
            }
        }
    }
    out.sort_by(|a, b| a.title.to_ascii_lowercase().cmp(&b.title.to_ascii_lowercase()));
    out
}

#[cfg(target_os = "linux")]
pub fn run_native_stub_host() {
    eprintln!("hasp Linux backend: native X11/Wayland/AT-SPI2/SNI host pending Linux display verification");
}

#[cfg(target_os = "linux")]
pub fn copy_text_linux(text: &str) -> Result<(), String> {
    use std::io::Write;
    use std::process::{Command, Stdio};
    for (bin, args) in [("wl-copy", &[][..]), ("xclip", &["-selection", "clipboard"][..])] {
        if let Ok(mut child) = Command::new(bin).args(args).stdin(Stdio::piped()).spawn() {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(text.as_bytes());
            }
            if child.wait().is_ok_and(|s| s.success()) {
                return Ok(());
            }
        }
    }
    Err("no clipboard tool found (install wl-copy or xclip)".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_xdg_autostart_desktop() {
        let d = render_autostart_desktop(Path::new("/usr/local/bin/hasp"));
        assert!(d.contains("Type=Application"));
        assert!(d.contains("Name=hasp"));
        assert!(d.contains("Exec=\"/usr/local/bin/hasp\" --resident"));
    }

    #[test]
    fn parses_desktop_entry_and_strips_field_codes() {
        let raw = r#"
[Desktop Entry]
Type=Application
Name=GIMP
Exec=/usr/bin/gimp %U
NoDisplay=false
"#;
        let app = parse_desktop_entry(raw).unwrap();
        assert_eq!(app.title, "GIMP");
        assert_eq!(app.path, "/usr/bin/gimp");
    }

    #[test]
    fn skips_hidden_or_non_app_entries() {
        let hidden = "[Desktop Entry]\nType=Application\nName=Secret\nExec=foo\nNoDisplay=true\n";
        assert!(parse_desktop_entry(hidden).is_none());
        let link = "[Desktop Entry]\nType=Link\nName=Web\nExec=https://example.com\n";
        assert!(parse_desktop_entry(link).is_none());
    }

    #[test]
    fn builds_xdg_paths() {
        assert_eq!(
            autostart_desktop_path(Path::new("/home/u/.config")),
            PathBuf::from("/home/u/.config/autostart/hasp.desktop")
        );
        assert_eq!(
            ipc_socket_path(Path::new("/run/user/1000")),
            PathBuf::from("/run/user/1000/hasp.sock")
        );
    }
}
