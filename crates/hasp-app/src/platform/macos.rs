//! macOS backend for `hasp`.
//! Pure generators/parsers (LaunchAgent plist, Info.plist bundle metadata, IPC verbs,
//! pixel sampling, socket paths) are unit-tested on all platforms.
//! Native CoreGraphics / ApplicationServices / Unix socket IPC / pbcopy / `open -a`
//! bindings compile strictly under `cfg(target_os = "macos")` with zero extra crates.

use super::DiscoveredPlatformApp;
use hasp_core::color_core::Rgb;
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

#[allow(dead_code)]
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

/// Samples a single pixel from a CoreGraphics BGRA8888 buffer (respecting row stride).
#[allow(dead_code)]
pub fn extract_bgra_pixel(
    bgra: &[u8],
    width: usize,
    height: usize,
    bytes_per_row: usize,
    x: i32,
    y: i32,
) -> Option<Rgb> {
    if width == 0 || height == 0 || bytes_per_row < width * 4 {
        return None;
    }
    let cx = x.clamp(0, width as i32 - 1) as usize;
    let cy = y.clamp(0, height as i32 - 1) as usize;
    let idx = cy.checked_mul(bytes_per_row)?.checked_add(cx * 4)?;
    if idx + 2 >= bgra.len() {
        return None;
    }
    Some(Rgb::new(bgra[idx + 2], bgra[idx + 1], bgra[idx]))
}

#[allow(dead_code)]
pub fn encode_ipc_verb(cmd: hasp_core::args::Command) -> Option<&'static str> {
    use hasp_core::args::Command;
    match cmd {
        Command::Pick => Some("pick"),
        Command::Measure => Some("measure"),
        Command::Zoom => Some("zoom"),
        Command::Launch => Some("launch"),
        Command::Quit => Some("quit"),
        Command::Resident | Command::Open => Some("ping"),
        _ => None,
    }
}

#[allow(dead_code)]
pub fn decode_ipc_verb(raw: &str) -> Option<hasp_core::args::Command> {
    use hasp_core::args::Command;
    match raw.trim() {
        "pick" => Some(Command::Pick),
        "measure" => Some(Command::Measure),
        "zoom" => Some(Command::Zoom),
        "launch" => Some(Command::Launch),
        "quit" => Some(Command::Quit),
        "ping" => Some(Command::Resident),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Native macOS CoreGraphics / ApplicationServices FFI & Unix Socket IPC
// (zero external Cargo crates; links directly to Apple system frameworks)
// ---------------------------------------------------------------------------

#[cfg(target_os = "macos")]
mod apple_ffi {
    use super::extract_bgra_pixel;
    use hasp_core::color_core::Rgb;
    use std::ffi::c_void;

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct CGPoint {
        pub x: f64,
        pub y: f64,
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGMainDisplayID() -> u32;
        fn CGDisplayCreateImage(display: u32) -> *mut c_void;
        fn CGImageGetWidth(image: *mut c_void) -> usize;
        fn CGImageGetHeight(image: *mut c_void) -> usize;
        fn CGImageGetBytesPerRow(image: *mut c_void) -> usize;
        fn CGImageGetDataProvider(image: *mut c_void) -> *mut c_void;
        fn CGDataProviderCopyData(provider: *mut c_void) -> *mut c_void;
        fn CGEventCreate(source: *mut c_void) -> *mut c_void;
        fn CGEventGetLocation(event: *mut c_void) -> CGPoint;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFDataGetBytePtr(data: *mut c_void) -> *const u8;
        fn CFDataGetLength(data: *mut c_void) -> isize;
        fn CFRelease(cf: *mut c_void);
    }

    #[link(name = "ApplicationServices", kind = "framework")]
    unsafe extern "C" {
        fn AXIsProcessTrusted() -> bool;
    }

    pub struct MacDisplayCapture {
        pub width: usize,
        pub height: usize,
        pub bytes_per_row: usize,
        pub bgra: Vec<u8>,
    }

    pub fn is_accessibility_trusted() -> bool {
        unsafe { AXIsProcessTrusted() }
    }

    pub fn current_cursor_location() -> Result<(i32, i32), String> {
        unsafe {
            let ev = CGEventCreate(std::ptr::null_mut());
            if ev.is_null() {
                return Err("CGEventCreate returned null".into());
            }
            let pt = CGEventGetLocation(ev);
            CFRelease(ev);
            Ok((pt.x.round() as i32, pt.y.round() as i32))
        }
    }

    pub fn capture_main_display() -> Result<MacDisplayCapture, String> {
        unsafe {
            let display = CGMainDisplayID();
            let img = CGDisplayCreateImage(display);
            if img.is_null() {
                return Err("CGDisplayCreateImage returned null (grant Screen Recording permission)".into());
            }
            let width = CGImageGetWidth(img);
            let height = CGImageGetHeight(img);
            let bytes_per_row = CGImageGetBytesPerRow(img);
            let provider = CGImageGetDataProvider(img);
            if provider.is_null() {
                CFRelease(img);
                return Err("CGImageGetDataProvider returned null".into());
            }
            let data = CGDataProviderCopyData(provider);
            if data.is_null() {
                CFRelease(img);
                return Err("CGDataProviderCopyData returned null".into());
            }
            let ptr = CFDataGetBytePtr(data);
            let len = CFDataGetLength(data);
            let bgra = if ptr.is_null() || len <= 0 {
                Vec::new()
            } else {
                std::slice::from_raw_parts(ptr, len as usize).to_vec()
            };
            CFRelease(data);
            CFRelease(img);
            Ok(MacDisplayCapture {
                width,
                height,
                bytes_per_row,
                bgra,
            })
        }
    }

    pub fn sample_cursor_pixel() -> Result<(Rgb, i32, i32), String> {
        let (x, y) = current_cursor_location()?;
        let cap = capture_main_display()?;
        let rgb = extract_bgra_pixel(&cap.bgra, cap.width, cap.height, cap.bytes_per_row, x, y)
            .ok_or_else(|| "cursor pixel out of captured display bounds".to_string())?;
        Ok((rgb, x, y))
    }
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
#[allow(dead_code)]
pub fn launch_app(path: &str) -> Result<(), String> {
    std::process::Command::new("open")
        .arg("-a")
        .arg(path)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[cfg(target_os = "macos")]
fn resolve_home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
}

#[cfg(target_os = "macos")]
fn default_macos_app_dirs() -> Vec<PathBuf> {
    let mut dirs = vec![PathBuf::from("/Applications")];
    if let Some(home) = std::env::var_os("HOME") {
        dirs.push(PathBuf::from(home).join("Applications"));
    }
    dirs
}

#[cfg(target_os = "macos")]
pub fn send_ipc_command(sock_path: &Path, verb: &str) -> Result<String, String> {
    use std::io::{Read, Write};
    use std::os::unix::net::UnixStream;
    use std::time::Duration;

    let mut stream = UnixStream::connect(sock_path).map_err(|e| e.to_string())?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    stream
        .write_all(format!("{verb}\n").as_bytes())
        .map_err(|e| e.to_string())?;
    let _ = stream.shutdown(std::net::Shutdown::Write);
    let mut reply = String::new();
    let _ = stream.read_to_string(&mut reply);
    Ok(reply.trim().to_string())
}

#[cfg(target_os = "macos")]
fn load_user_config() -> hasp_core::config::Config {
    hasp_core::paths::config_file()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .map(|raw| hasp_core::config::Config::from_toml_str(&raw))
        .unwrap_or_default()
}

#[cfg(target_os = "macos")]
fn dispatch_macos_tool(cmd: hasp_core::args::Command) -> Result<(), String> {
    use hasp_core::args::Command;
    use hasp_core::launch_spec::{LaunchEntry, LaunchKind, filter_entries};
    use hasp_core::measure::{Point, Snap, format_measure_copy, measure};

    let cfg = load_user_config();
    match cmd {
        Command::Pick => {
            let (rgb, _x, _y) = apple_ffi::sample_cursor_pixel()?;
            let formatted = cfg.parsed_format().format(rgb);
            let _ = copy_text_pbcopy(&formatted);
            println!("{formatted}");
            Ok(())
        }
        Command::Measure => {
            let (x0, y0) = apple_ffi::current_cursor_location()?;
            let opts = Snap {
                lock_axis: false,
                angle_step_deg: if cfg.ruler_angle_snap { Some(45) } else { None },
            };
            let m = measure(Point::new(0, 0), Point::new(x0, y0), opts);
            let clip = format_measure_copy(m, 96, cfg.parsed_unit());
            let _ = copy_text_pbcopy(&clip);
            println!("{clip}");
            Ok(())
        }
        Command::Zoom => {
            let cap = apple_ffi::capture_main_display()?;
            let (cx, cy) = apple_ffi::current_cursor_location()?;
            println!(
                "hasp macOS zoom snapshot ready ({}x{} @ {},{} scale {}x)",
                cap.width,
                cap.height,
                cx,
                cy,
                cfg.clamped_hyperzoom()
            );
            Ok(())
        }
        Command::Launch => {
            let mut entries: Vec<LaunchEntry> = hasp_core::paths::launch_file()
                .map(|p| hasp_core::config::load_launch_entries(&p))
                .unwrap_or_default()
                .into_iter()
                .filter(|e| e.kind != LaunchKind::Url)
                .collect();
            for app in discover_apps_in_dirs(&default_macos_app_dirs()) {
                if !entries.iter().any(|e| e.title.eq_ignore_ascii_case(&app.title)) {
                    entries.push(LaunchEntry {
                        id: format!("macos-{}", app.title.to_ascii_lowercase().replace(' ', "-")),
                        title: app.title,
                        kind: LaunchKind::Exe,
                        target: app.path,
                        args: Vec::new(),
                        working_dir: None,
                        hotkey: None,
                    });
                }
            }
            let ranked = filter_entries(&entries, "");
            for hit in ranked.iter().take(20) {
                let e = hit.1;
                println!("{}\t{}", e.title, e.target);
            }
            if let Some(first) = ranked.first() {
                let _ = apple_ffi::is_accessibility_trusted();
                let _ = first.1;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

#[cfg(target_os = "macos")]
pub fn run_resident_host(sock_path: &Path) -> Result<(), String> {
    use hasp_core::args::Command;
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixListener;

    if let Some(parent) = sock_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if sock_path.exists() {
        if send_ipc_command(sock_path, "ping").is_ok() {
            return Ok(());
        }
        let _ = std::fs::remove_file(sock_path);
    }

    let listener = UnixListener::bind(sock_path)
        .map_err(|e| format!("failed to bind {}: {e}", sock_path.display()))?;

    for stream in listener.incoming() {
        let Ok(mut stream) = stream else { continue; };
        let mut line = String::new();
        {
            let mut reader = BufReader::new(&stream);
            if reader.read_line(&mut line).is_err() {
                continue;
            }
        }
        let Some(cmd) = decode_ipc_verb(&line) else {
            let _ = stream.write_all(b"err:unknown\n");
            continue;
        };
        match cmd {
            Command::Quit => {
                let _ = stream.write_all(b"ok:quit\n");
                break;
            }
            Command::Resident => {
                let _ = stream.write_all(b"ok:pong\n");
            }
            Command::Pick | Command::Measure | Command::Zoom | Command::Launch => {
                let _ = stream.write_all(b"ok:dispatched\n");
                drop(stream);
                if let Err(err) = dispatch_macos_tool(cmd) {
                    eprintln!("hasp macOS tool error: {err}");
                }
            }
            _ => {
                let _ = stream.write_all(b"ok:noop\n");
            }
        }
    }

    let _ = std::fs::remove_file(sock_path);
    Ok(())
}

#[cfg(target_os = "macos")]
pub fn uninstall_macos(purge: bool) {
    let home = resolve_home_dir();
    let sock = ipc_socket_path(&home);
    let _ = send_ipc_command(&sock, "quit");
    let _ = std::fs::remove_file(&sock);

    let plist = launch_agent_path(&home);
    if plist.exists() {
        let _ = std::fs::remove_file(plist);
    }
    if purge {
        if let Some(dir) = hasp_core::paths::config_dir() {
            let _ = std::fs::remove_dir_all(dir);
        }
        if let Some(dir) = hasp_core::paths::local_data_dir() {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

#[cfg(target_os = "macos")]
pub fn run_macos(cmd: hasp_core::args::Command) {
    use hasp_core::args::Command;
    let sock = ipc_socket_path(&resolve_home_dir());

    match cmd {
        Command::Uninstall { purge } => uninstall_macos(purge),
        Command::Quit => {
            let _ = send_ipc_command(&sock, "quit");
        }
        Command::Resident | Command::Open => {
            if let Err(err) = run_resident_host(&sock) {
                eprintln!("hasp macOS resident error: {err}");
            }
        }
        Command::Pick | Command::Measure | Command::Zoom | Command::Launch => {
            if let Some(verb) = encode_ipc_verb(cmd)
                && send_ipc_command(&sock, verb).is_ok()
            {
                return;
            }
            if let Err(err) = dispatch_macos_tool(cmd) {
                eprintln!("hasp macOS error: {err}");
                std::process::exit(1);
            }
        }
        Command::Pin | Command::Settings | Command::Onboarding => {
            eprintln!("hasp macOS: command {cmd:?} requires AppKit overlay/UI (pending macOS SDK build)");
        }
    }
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

    #[test]
    fn extracts_bgra_pixel_with_stride() {
        // 2x2 image with 12-byte stride (4 bytes padding per row)
        let mut buf = vec![0u8; 24];
        // Pixel (1, 1) at offset 12 + 4 = 16 -> B=0x11, G=0x22, R=0x33, A=0xff
        buf[16] = 0x11;
        buf[17] = 0x22;
        buf[18] = 0x33;
        buf[19] = 0xff;
        assert_eq!(
            extract_bgra_pixel(&buf, 2, 2, 12, 1, 1),
            Some(Rgb::new(0x33, 0x22, 0x11))
        );
    }

    #[test]
    fn round_trips_macos_ipc_verbs() {
        use hasp_core::args::Command;
        for cmd in [
            Command::Pick,
            Command::Measure,
            Command::Zoom,
            Command::Launch,
            Command::Quit,
        ] {
            let v = encode_ipc_verb(cmd).unwrap();
            assert_eq!(decode_ipc_verb(v), Some(cmd));
        }
    }
}
