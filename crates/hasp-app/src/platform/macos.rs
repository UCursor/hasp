//! macOS backend for `hasp`.
//! Pure generators/parsers (LaunchAgent plist, Info.plist bundle metadata, socket path)
//! are unit-tested on all platforms. Native AppKit/CoreGraphics/AXUIElement hooks
//! run when compiled on macOS.

use super::DiscoveredPlatformApp;
use std::path::{Path, PathBuf};

pub const LAUNCH_AGENT_LABEL: &str = "com.hasp.desktop";

pub fn launch_agent_path(home: &Path) -> PathBuf {
    home.join("Library")
        .join("LaunchAgents")
        .join(format!("{LAUNCH_AGENT_LABEL}.plist"))
}

pub fn ipc_socket_path(home: &Path) -> PathBuf {
    home.join("Library")
        .join("Caches")
        .join("hasp")
        .join("hasp.sock")
}

pub fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c => out.push(c),
        }
    }
    out
}

pub fn render_launch_agent_plist(exe_path: &Path) -> String {
    let exe = xml_escape(&exe_path.display().to_string());
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>{LAUNCH_AGENT_LABEL}</string>
    <key>ProgramArguments</key>
    <array>
        <string>{exe}</string>
        <string>--resident</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
    <key>KeepAlive</key>
    <false/>
</dict>
</plist>
"#
    )
}

/// Extracts `<key>CFBundleDisplayName</key>` or `<key>CFBundleName</key>` from an Info.plist XML snippet.
pub fn parse_bundle_display_name(plist_xml: &str) -> Option<String> {
    for key in ["CFBundleDisplayName", "CFBundleName"] {
        let needle = format!("<key>{key}</key>");
        if let Some(pos) = plist_xml.find(&needle) {
            let after = &plist_xml[pos + needle.len()..];
            if let Some(s0) = after.find("<string>") {
                let val_start = s0 + "<string>".len();
                if let Some(s1) = after[val_start..].find("</string>") {
                    let name = after[val_start..val_start + s1].trim();
                    if !name.is_empty() {
                        return Some(name.to_string());
                    }
                }
            }
        }
    }
    None
}

#[allow(dead_code)]
pub fn discover_apps_in_dirs(roots: &[PathBuf]) -> Vec<DiscoveredPlatformApp> {
    let mut out = Vec::new();
    for root in roots {
        let Ok(rd) = std::fs::read_dir(root) else { continue; };
        for ent in rd.flatten() {
            let path = ent.path();
            if path.extension().and_then(|s| s.to_str()) != Some("app") {
                continue;
            }
            let plist_path = path.join("Contents").join("Info.plist");
            let title = std::fs::read_to_string(&plist_path)
                .ok()
                .and_then(|xml| parse_bundle_display_name(&xml))
                .or_else(|| path.file_stem().and_then(|s| s.to_str()).map(String::from));
            if let Some(title) = title {
                out.push(DiscoveredPlatformApp {
                    title,
                    path: path.display().to_string(),
                });
            }
        }
    }
    out.sort_by(|a, b| a.title.to_ascii_lowercase().cmp(&b.title.to_ascii_lowercase()));
    out
}

#[cfg(target_os = "macos")]
pub fn run_native_stub_host() {
    eprintln!("hasp macOS backend: native AppKit/CoreGraphics/AXUIElement host pending macOS SDK verification");
}

#[cfg(target_os = "macos")]
pub fn copy_text_pbcopy(text: &str) -> Result<(), String> {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let mut child = Command::new("pbcopy")
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
    }
    child.wait().map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(target_os = "macos")]
pub fn launch_app(path: &str) -> Result<(), String> {
    std::process::Command::new("open")
        .arg("-a")
        .arg(path)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_valid_launch_agent_plist() {
        let p = render_launch_agent_plist(Path::new("/Applications/hasp.app/Contents/MacOS/hasp"));
        assert!(p.contains("<string>com.hasp.desktop</string>"));
        assert!(p.contains("/Applications/hasp.app/Contents/MacOS/hasp"));
        assert!(p.contains("<string>--resident</string>"));
        assert!(p.contains("<true/>"));
    }

    #[test]
    fn parses_info_plist_display_name() {
        let xml = "<dict><key>CFBundleName</key><string>Fallback</string><key>CFBundleDisplayName</key><string>Preview App</string></dict>";
        assert_eq!(parse_bundle_display_name(xml), Some("Preview App".into()));
        let xml2 = "<dict><key>CFBundleName</key><string>Finder</string></dict>";
        assert_eq!(parse_bundle_display_name(xml2), Some("Finder".into()));
    }

    #[test]
    fn escapes_xml_in_plist_path() {
        assert_eq!(xml_escape("A&B<C>"), "A&amp;B&lt;C&gt;");
    }

    #[test]
    fn builds_standard_macos_paths() {
        let home = Path::new("/Users/test");
        assert_eq!(
            launch_agent_path(home),
            PathBuf::from("/Users/test/Library/LaunchAgents/com.hasp.desktop.plist")
        );
        assert_eq!(
            ipc_socket_path(home),
            PathBuf::from("/Users/test/Library/Caches/hasp/hasp.sock")
        );
    }
}
