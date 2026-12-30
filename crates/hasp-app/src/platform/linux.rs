//! Linux backend for `hasp`.
//! Pure XDG `.desktop` autostart/scanner and socket path helpers are unit-tested
//! on all platforms. Native X11 tools and Unix domain socket resident IPC run on Linux.

use super::DiscoveredPlatformApp;
use std::path::{Path, PathBuf};

pub fn autostart_desktop_path(xdg_config_home: &Path) -> PathBuf {
    xdg_config_home.join("autostart").join("hasp.desktop")
}

pub fn ipc_socket_path(xdg_runtime_dir: &Path) -> PathBuf {
    xdg_runtime_dir.join("hasp.sock")
}

#[allow(dead_code)]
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

/// Encodes a CLI command into a single-line Unix socket IPC verb.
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

/// Decodes a Unix socket IPC verb back into a CLI command.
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

#[cfg(target_os = "linux")]
pub fn resolve_runtime_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR") {
        let p = PathBuf::from(dir);
        if !p.as_os_str().is_empty() {
            return p;
        }
    }
    std::env::temp_dir().join(format!("hasp-{}", std::process::id()))
}

#[cfg(target_os = "linux")]
pub fn default_xdg_app_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(home) = std::env::var_os("HOME") {
        dirs.push(PathBuf::from(home).join(".local/share/applications"));
    }
    dirs.push(PathBuf::from("/usr/local/share/applications"));
    dirs.push(PathBuf::from("/usr/share/applications"));
    dirs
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

#[cfg(target_os = "linux")]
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

#[cfg(target_os = "linux")]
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
                if let Err(err) = dispatch_tool(cmd) {
                    eprintln!("hasp linux tool error: {err}");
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

#[cfg(target_os = "linux")]
fn dispatch_tool(cmd: hasp_core::args::Command) -> Result<(), String> {
    use hasp_core::args::Command;
    match cmd {
        Command::Pick => super::linux_tools::run_pick(),
        Command::Measure => super::linux_tools::run_measure(),
        Command::Zoom => super::linux_tools::run_zoom(),
        Command::Launch => super::linux_tools::run_launch(),
        _ => Ok(()),
    }
}

#[cfg(target_os = "linux")]
pub fn uninstall_linux(purge: bool) {
    let sock = ipc_socket_path(&resolve_runtime_dir());
    let _ = send_ipc_command(&sock, "quit");
    let _ = std::fs::remove_file(&sock);

    let cfg_home = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")));
    if let Some(ch) = cfg_home {
        let desktop = autostart_desktop_path(&ch);
        if desktop.exists() {
            let _ = std::fs::remove_file(desktop);
        }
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

#[cfg(target_os = "linux")]
pub fn run_linux(cmd: hasp_core::args::Command) {
    use hasp_core::args::Command;
    let sock = ipc_socket_path(&resolve_runtime_dir());

    match cmd {
        Command::Uninstall { purge } => {
            uninstall_linux(purge);
        }
        Command::Quit => {
            let _ = send_ipc_command(&sock, "quit");
        }
        Command::Resident | Command::Open => {
            if let Err(err) = run_resident_host(&sock) {
                eprintln!("hasp linux resident error: {err}");
            }
        }
        Command::Pick | Command::Measure | Command::Zoom | Command::Launch => {
            if let Some(verb) = encode_ipc_verb(cmd)
                && send_ipc_command(&sock, verb).is_ok()
            {
                return;
            }
            if let Err(err) = dispatch_tool(cmd) {
                eprintln!("hasp linux error: {err}");
                std::process::exit(1);
            }
        }
        Command::Pin | Command::Settings | Command::Onboarding => {
            eprintln!("hasp linux: command {cmd:?} is not yet implemented on Linux X11");
        }
    }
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

    #[test]
    fn round_trips_ipc_verbs() {
        use hasp_core::args::Command;
        for cmd in [
            Command::Pick,
            Command::Measure,
            Command::Zoom,
            Command::Launch,
            Command::Quit,
            Command::Resident,
        ] {
            let verb = encode_ipc_verb(cmd).unwrap();
            assert_eq!(decode_ipc_verb(verb), Some(cmd));
        }
        assert_eq!(decode_ipc_verb("unknown"), None);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn resident_unix_socket_handles_ping_and_quit() {
        let dir = std::env::temp_dir().join(format!("hasp-ipc-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let sock = ipc_socket_path(&dir);
        let _ = std::fs::remove_file(&sock);

        let sock_srv = sock.clone();
        let handle = std::thread::spawn(move || run_resident_host(&sock_srv));

        let mut pong = Err("timeout".to_string());
        for _ in 0..40 {
            if sock.exists() {
                pong = send_ipc_command(&sock, "ping");
                if pong.is_ok() {
                    break;
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert_eq!(pong.unwrap(), "ok:pong");

        let quit = send_ipc_command(&sock, "quit").unwrap();
        assert_eq!(quit, "ok:quit");
        assert!(handle.join().unwrap().is_ok());
        assert!(!sock.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
