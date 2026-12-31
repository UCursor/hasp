//! toolbx+ v0.6.0: Color picker, UI-wrapping Crosshair screen ruler, smooth bilinear
//! whole-screen zoom, hold-modifier shortcut guide, and global app shortcuts for rustyfiles.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

pub use hasp_core::{
    anim, args, cancel_bubble, color_core, config, history, i18n, launch_spec, layout, look,
    measure, paths, pin_core, raster, shaders,
};

#[cfg(windows)]
mod app_icon_extract;
#[cfg(windows)]
mod appicon;
#[cfg(windows)]
mod apps_index;
#[cfg(windows)]
mod autostart;
#[cfg(windows)]
mod capture;
#[cfg(windows)]
mod clipboard;
#[cfg(windows)]
mod hold_hint;
#[cfg(windows)]
mod hotkey;
#[cfg(windows)]
mod hyperzoom;
#[cfg(windows)]
mod instance;
#[cfg(windows)]
mod launch;
#[cfg(windows)]
mod launcher_popup;
#[cfg(windows)]
mod look_watch;
#[cfg(windows)]
mod overlay_pick;
#[cfg(windows)]
mod overlay_pin;
#[cfg(windows)]
mod overlay_ruler;
mod platform;
#[cfg(windows)]
mod settings_window;
#[cfg(windows)]
mod text;
#[cfg(windows)]
mod tray;
#[cfg(windows)]
mod uia_probe;

use args::{Command, parse_args};
#[cfg(windows)]
use args::current_packed_version;
#[cfg(windows)]
use config::{Config, load_launch_entries, save_launch_entries};
#[cfg(windows)]
use history::History;
#[cfg(windows)]
use hotkey::{
    HOTKEY_ID_APP_BASE, HOTKEY_ID_LAUNCH, HOTKEY_ID_PICK, HOTKEY_ID_PIN, HOTKEY_ID_RULER,
    HOTKEY_ID_ZOOM, Hotkey, HotkeyRegistration, parse_hotkey,
};
#[cfg(windows)]
use instance::{
    REMOTE_REPLY_STAY, REMOTE_REPLY_TAKEOVER, SendOutcome, WM_APP_DO_LAUNCH, WM_APP_DO_MEASURE,
    WM_APP_DO_ONBOARDING, WM_APP_DO_PICK, WM_APP_DO_PIN, WM_APP_DO_SETTINGS, WM_APP_DO_ZOOM,
    WM_APP_LOOK_CHANGED, WM_APP_REMOTE, WM_APP_TRAY, decode_command, host_class_wide, send_remote,
    stop_legacy_host_if_running, wait_for_host_gone,
};
#[cfg(windows)]
use launch_spec::LaunchEntry;
#[cfg(windows)]
use layout::Layout;
#[cfg(windows)]
use look::{
    LookSnapshot, Palette, StylePreset, Theme, load_look, look_json_path,
    resolve_palette_with_options,
};
#[cfg(windows)]
use look_watch::LookWatcher;
#[cfg(windows)]
use settings_window::{SettingsAction, SettingsSnapshot, Tab};
#[cfg(windows)]
use std::cell::RefCell;
#[cfg(windows)]
use std::path::PathBuf;

#[cfg(windows)]
const HOLD_TIMER_ID: usize = 99;

fn main() {
    let parsed = parse_args(std::env::args_os().skip(1));
    if let Command::Uninstall { purge } = parsed.command {
        run_uninstall(purge);
        return;
    }
    #[cfg(windows)]
    {
        let my_ver = current_packed_version();
        if let SendOutcome::Replied(reply) = send_remote(parsed.command, my_ver) {
            if matches!(parsed.command, Command::Quit) {
                let _ = wait_for_host_gone(3000);
                return;
            }
            if reply == REMOTE_REPLY_TAKEOVER {
                let _ = wait_for_host_gone(3000);
            } else {
                return;
            }
        } else if matches!(parsed.command, Command::Quit) {
            let _ = stop_legacy_host_if_running(my_ver);
            return;
        }
        let _ = stop_legacy_host_if_running(my_ver);
        run_host(parsed.command, parsed.theme, parsed.tab);
    }
    #[cfg(target_os = "macos")]
    {
        let _ = (parsed.theme, parsed.tab);
        platform::macos::run_macos(parsed.command);
    }
    #[cfg(target_os = "linux")]
    {
        let _ = (parsed.theme, parsed.tab);
        platform::linux::run_linux(parsed.command);
    }
    #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
    {
        let _ = (parsed.command, parsed.theme, parsed.tab);
        eprintln!("hasp: unsupported platform");
    }
}

#[cfg(windows)]
fn run_uninstall(purge: bool) {
    let _ = send_remote(Command::Uninstall { purge }, current_packed_version());
    let _ = wait_for_host_gone(3000);
    if let Ok(exe) = std::env::current_exe() {
        let layout = Layout::detect(&exe);
        if let Some(root) = layout.root() {
            let _ = autostart::forget_inside(root);
        } else if let Some(parent) = exe.parent() {
            let _ = autostart::forget_inside(parent);
        }
    }
    if let Some(appdata) = std::env::var_os("APPDATA") {
        let lnk = PathBuf::from(appdata).join(r"Microsoft\Windows\Start Menu\Programs\toolbx+.lnk");
        if lnk.exists() { let _ = std::fs::remove_file(lnk); }
    }
    if purge {
        if let Some(dir) = paths::config_dir() { let _ = std::fs::remove_dir_all(dir); }
        if let Some(dir) = paths::local_data_dir() { let _ = std::fs::remove_dir_all(dir); }
    }
}

#[cfg(not(windows))]
fn run_uninstall(purge: bool) {
    #[cfg(target_os = "linux")]
    {
        platform::linux::uninstall_linux(purge);
        return;
    }
    #[cfg(target_os = "macos")]
    {
        platform::macos::uninstall_macos(purge);
        return;
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    if purge {
        if let Some(dir) = paths::config_dir() { let _ = std::fs::remove_dir_all(dir); }
        if let Some(dir) = paths::local_data_dir() { let _ = std::fs::remove_dir_all(dir); }
    }
}

#[cfg(windows)]
fn friendly_theme_name(cfg: &Config, look: &LookSnapshot, pal: &Palette) -> String {
    let preset = cfg.parsed_preset();
    if preset != StylePreset::RustyFiles {
        return preset.label().to_string();
    }
    let mat = pal.material.trim().to_ascii_lowercase();
    let suffix = match mat.as_str() {
        "glass" | "acrylic" => " · Acrylic",
        "mica" => " · Mica",
        "mica_alt" | "tabbed" => " · Mica Alt",
        _ => "",
    };
    let base = if pal.is_black {
        "Black"
    } else if look.theme == Theme::Light || !pal.is_dark {
        "Light"
    } else {
        "Dark"
    };
    format!("Rusty Files ({base}{suffix})")
}

#[cfg(windows)]
struct AppState {
    hwnd: windows::Win32::Foundation::HWND,
    cli_theme: Option<Theme>,
    config_path: Option<PathBuf>,
    launch_path: Option<PathBuf>,
    state_path: Option<PathBuf>,
    look_path: Option<PathBuf>,
    config: Config,
    entries: Vec<LaunchEntry>,
    history: History,
    look: LookSnapshot,
    palette: Palette,
    _tray: Option<tray::TrayIcon>,
    _watcher: Option<LookWatcher>,
    hk_pick: Option<HotkeyRegistration>,
    hk_ruler: Option<HotkeyRegistration>,
    hk_zoom: Option<HotkeyRegistration>,
    hk_zoom_parsed: Option<Hotkey>,
    hk_launch: Option<HotkeyRegistration>,
    hk_pin: Option<HotkeyRegistration>,
    hk_pin_err: Option<String>,
    hk_apps: Vec<(i32, usize, HotkeyRegistration)>,
    hk_errs: (Option<String>, Option<String>, Option<String>, Option<String>),
    overlay_busy: bool,
}

#[cfg(windows)]
thread_local! {
    static APP: RefCell<Option<AppState>> = const { RefCell::new(None) };
}

#[cfg(windows)]
impl AppState {
    fn resolve_pal(&self) -> Palette {
        resolve_palette_with_options(
            &self.look,
            self.config.parsed_preset(),
            self.config.follow_look,
            self.config.follow_material,
            self.config.follow_accent,
            self.config.follow_font,
        )
    }

    fn reload_look(&mut self) {
        self.look = load_look(self.look_path.as_deref(), self.cli_theme);
        self.palette = self.resolve_pal();
        let name = friendly_theme_name(&self.config, &self.look, &self.palette);
        settings_window::ui::refresh_look(self.palette.clone(), name);
    }

    fn shortcut_pairs(&self) -> Vec<(String, String)> {
        let mut out = Vec::new();
        if self.config.enable_pick_hotkey { out.push((self.config.hotkey_pick.clone(), "Color Picker".into())); }
        if self.config.enable_ruler_hotkey { out.push((self.config.hotkey_ruler.clone(), "Ruler".into())); }
        if self.config.enable_zoom_hotkey { out.push((self.config.hotkey_zoom.clone(), "Screen Zoom".into())); }
        if self.config.enable_launch_hotkey { out.push((self.config.hotkey_launch.clone(), "App Launcher".into())); }
        if self.config.enable_pin_hotkey { out.push((self.config.hotkey_pin.clone(), "Element Pin".into())); }
        for e in &self.entries {
            if let Some(ref hk) = e.hotkey && !hk.trim().is_empty() {
                out.push((hk.clone(), e.title.clone()));
            }
        }
        out
    }

    fn rebind_hotkeys(&mut self) {
        self.hk_pick = None;
        self.hk_ruler = None;
        self.hk_zoom = None;
        self.hk_zoom_parsed = None;
        self.hk_launch = None;
        self.hk_pin = None;
        self.hk_pin_err = None;
        self.hk_apps.clear();
        self.hk_errs = (None, None, None, None);

        if self.config.enable_pick_hotkey {
            match parse_hotkey(&self.config.hotkey_pick) {
                Ok(hk) => match HotkeyRegistration::register(self.hwnd, HOTKEY_ID_PICK, hk) {
                    Ok(r) => self.hk_pick = Some(r),
                    Err(e) => self.hk_errs.0 = Some(e.to_string()),
                },
                Err(e) => self.hk_errs.0 = Some(e.to_string()),
            }
        }
        if self.config.enable_ruler_hotkey {
            match parse_hotkey(&self.config.hotkey_ruler) {
                Ok(hk) => match HotkeyRegistration::register(self.hwnd, HOTKEY_ID_RULER, hk) {
                    Ok(r) => self.hk_ruler = Some(r),
                    Err(e) => self.hk_errs.1 = Some(e.to_string()),
                },
                Err(e) => self.hk_errs.1 = Some(e.to_string()),
            }
        }
        if self.config.enable_zoom_hotkey {
            match parse_hotkey(&self.config.hotkey_zoom) {
                Ok(hk) => match HotkeyRegistration::register(self.hwnd, HOTKEY_ID_ZOOM, hk) {
                    Ok(r) => { self.hk_zoom = Some(r); self.hk_zoom_parsed = Some(hk); }
                    Err(e) => self.hk_errs.2 = Some(e.to_string()),
                },
                Err(e) => self.hk_errs.2 = Some(e.to_string()),
            }
        }
        if self.config.enable_launch_hotkey {
            match parse_hotkey(&self.config.hotkey_launch) {
                Ok(hk) => match HotkeyRegistration::register(self.hwnd, HOTKEY_ID_LAUNCH, hk) {
                    Ok(r) => self.hk_launch = Some(r),
                    Err(e) => self.hk_errs.3 = Some(e.to_string()),
                },
                Err(e) => self.hk_errs.3 = Some(e.to_string()),
            }
        }
        if self.config.enable_pin_hotkey {
            match parse_hotkey(&self.config.hotkey_pin) {
                Ok(hk) => match HotkeyRegistration::register(self.hwnd, HOTKEY_ID_PIN, hk) {
                    Ok(r) => self.hk_pin = Some(r),
                    Err(e) => self.hk_pin_err = Some(e.to_string()),
                },
                Err(e) => self.hk_pin_err = Some(e.to_string()),
            }
        }
        for (i, entry) in self.entries.iter().enumerate() {
            let Some(spec) = entry.hotkey.as_deref().filter(|s| !s.trim().is_empty()) else { continue; };
            let id = HOTKEY_ID_APP_BASE + i as i32;
            if let Ok(hk) = parse_hotkey(spec)
                && let Ok(reg) = HotkeyRegistration::register(self.hwnd, id, hk)
            {
                self.hk_apps.push((id, i, reg));
            }
        }
        settings_window::ui::refresh_data(None, None, self.hk_errs.clone(), self.hk_pin_err.clone());
    }

    fn snapshot(&self, tab: Option<Tab>, show_onboarding: bool) -> SettingsSnapshot {
        let pin_count = pin_core::batch_file()
            .map(|p| pin_core::load_batch(&p).pins.len())
            .unwrap_or(0);
        SettingsSnapshot {
            config: self.config.clone(),
            entries: self.entries.clone(),
            history: self.history.clone(),
            palette: self.palette.clone(),
            theme_name: friendly_theme_name(&self.config, &self.look, &self.palette),
            autostart_on: autostart::is_on(),
            hk_pick_err: self.hk_errs.0.clone(),
            hk_ruler_err: self.hk_errs.1.clone(),
            hk_zoom_err: self.hk_errs.2.clone(),
            hk_launch_err: self.hk_errs.3.clone(),
            hk_pin_err: self.hk_pin_err.clone(),
            pin_count,
            tab,
            show_onboarding,
        }
    }
}

#[cfg(windows)]
fn handle_settings_action(action: SettingsAction) -> Result<(), String> {
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

    match action {
        SettingsAction::PickNow => { APP.with(|a| { if let Ok(g) = a.try_borrow() && let Some(st) = g.as_ref() { unsafe { let _ = PostMessageW(st.hwnd, WM_APP_DO_PICK, WPARAM(0), LPARAM(0)); } } }); Ok(()) }
        SettingsAction::RulerNow => { APP.with(|a| { if let Ok(g) = a.try_borrow() && let Some(st) = g.as_ref() { unsafe { let _ = PostMessageW(st.hwnd, WM_APP_DO_MEASURE, WPARAM(0), LPARAM(0)); } } }); Ok(()) }
        SettingsAction::ZoomPreview => { APP.with(|a| { if let Ok(g) = a.try_borrow() && let Some(st) = g.as_ref() { unsafe { let _ = PostMessageW(st.hwnd, WM_APP_DO_ZOOM, WPARAM(1), LPARAM(0)); } } }); Ok(()) }
        SettingsAction::PinNow => { APP.with(|a| { if let Ok(g) = a.try_borrow() && let Some(st) = g.as_ref() { unsafe { let _ = PostMessageW(st.hwnd, WM_APP_DO_PIN, WPARAM(0), LPARAM(0)); } } }); Ok(()) }
        SettingsAction::CopyPinBatch => {
            let Some(bf) = pin_core::batch_file() else { return Err("No pins folder".into()); };
            let batch = pin_core::load_batch(&bf);
            let density = APP.with(|a| a.try_borrow().ok().and_then(|g| g.as_ref().map(|st| st.config.parsed_pin_density())).unwrap_or(pin_core::PinDensity::Style));
            let prompt = pin_core::format_agent_prompt(&batch, density);
            if prompt.is_empty() { return Err("No pinned elements yet".into()); }
            clipboard::write_text(&prompt).map_err(|e| e.to_string())
        }
        SettingsAction::OpenPinsFolder => {
            if let Some(dir) = pin_core::pins_dir() {
                let _ = std::fs::create_dir_all(&dir);
                let _ = launch::execute_entry(&LaunchEntry { id: "pins".into(), title: "Pins".into(), kind: launch_spec::LaunchKind::Folder, target: dir.display().to_string(), args: Vec::new(), working_dir: None, hotkey: None });
            }
            Ok(())
        }
        SettingsAction::ClearPinBatch => {
            if let Some(dir) = pin_core::pins_dir() {
                pin_core::clear_saved_pins(&dir);
            }
            settings_window::ui::refresh_pin_count(0);
            Ok(())
        }
        SettingsAction::LaunchNow => { APP.with(|a| { if let Ok(g) = a.try_borrow() && let Some(st) = g.as_ref() { unsafe { let _ = PostMessageW(st.hwnd, WM_APP_DO_LAUNCH, WPARAM(0), LPARAM(0)); } } }); Ok(()) }
        SettingsAction::LaunchEntry(entry) => launch::execute_entry(&entry),
        SettingsAction::SaveConfig(cfg) => {
            let hold_on = cfg.hold_hint;
            APP.with(|a| {
                if let Ok(mut g) = a.try_borrow_mut() && let Some(st) = g.as_mut() {
                    st.config = cfg;
                    if let Some(ref p) = st.config_path { let _ = st.config.save(p); }
                }
            });
            hold_hint::win::GUIDE.with(|g| {
                if let Ok(mut b) = g.try_borrow_mut() && let Some(guide) = b.as_mut() {
                    guide.set_enabled(hold_on);
                }
            });
            Ok(())
        }
        SettingsAction::SaveLaunchEntries(entries) => {
            APP.with(|a| {
                if let Ok(mut g) = a.try_borrow_mut() && let Some(st) = g.as_mut() {
                    st.entries = entries;
                    if let Some(ref p) = st.launch_path { let _ = save_launch_entries(p, &st.entries); }
                }
            });
            Ok(())
        }
        SettingsAction::ClearHistory => {
            APP.with(|a| {
                if let Ok(mut g) = a.try_borrow_mut() && let Some(st) = g.as_mut() {
                    st.history.clear();
                    if let Some(ref p) = st.state_path { let _ = st.history.save(p); }
                }
            });
            Ok(())
        }
        SettingsAction::CopyColor(rgb) => {
            let f = APP.with(|a| a.try_borrow().ok().and_then(|g| g.as_ref().map(|st| st.config.parsed_format().format(rgb))).unwrap_or_else(|| rgb.to_hex_lower()));
            clipboard::write_text(&f).map_err(|e| e.to_string())
        }
        SettingsAction::SetAutostart(on) => {
            autostart::set(on).map_err(|e| e.to_string())?;
            APP.with(|a| {
                if let Ok(mut g) = a.try_borrow_mut() && let Some(st) = g.as_mut() {
                    st.config.autostart = on;
                    if let Some(ref p) = st.config_path { let _ = st.config.save(p); }
                }
            });
            Ok(())
        }
        SettingsAction::RebindHotkeys => {
            APP.with(|a| { if let Ok(mut g) = a.try_borrow_mut() && let Some(st) = g.as_mut() { st.rebind_hotkeys(); } });
            Ok(())
        }
        SettingsAction::OpenConfigFolder => {
            if let Some(dir) = paths::config_dir() {
                let _ = std::fs::create_dir_all(&dir);
                let _ = launch::execute_entry(&LaunchEntry { id: "cfg".into(), title: "Config".into(), kind: launch_spec::LaunchKind::Folder, target: dir.display().to_string(), args: Vec::new(), working_dir: None, hotkey: None });
            }
            Ok(())
        }
        SettingsAction::ResetLook => {
            APP.with(|a| { if let Ok(mut g) = a.try_borrow_mut() && let Some(st) = g.as_mut() { st.reload_look(); } });
            Ok(())
        }
    }
}

#[cfg(windows)]
fn open_settings(tab: Option<Tab>, force_onboarding: bool) {
    let snap = APP.with(|a| {
        a.try_borrow().ok().and_then(|g| {
            g.as_ref().map(|st| {
                let onb = force_onboarding
                    || (!st.config.onboarding_done && tab.is_none())
                    || (tab.is_none() && st.config.last_seen_version != env!("CARGO_PKG_VERSION"));
                st.snapshot(tab, onb)
            })
        })
    });
    if let Some(snap) = snap {
        settings_window::ui::show(snap, Box::new(handle_settings_action));
    }
}

#[cfg(windows)]
fn do_pick() {
    let args = APP.with(|a| {
        let mut g = a.try_borrow_mut().ok()?;
        let st = g.as_mut()?;
        if st.overlay_busy { return None; }
        st.overlay_busy = true;
        Some((st.config.parsed_format(), st.config.clamped_zoom(), st.palette.clone()))
    });
    let Some((fmt, zoom, pal)) = args else { return; };
    let res = overlay_pick::run_color_picker(fmt, zoom, &pal);
    APP.with(|a| {
        if let Ok(mut g) = a.try_borrow_mut() && let Some(st) = g.as_mut() {
            st.overlay_busy = false;
            if let Some(pick) = res {
                let mut cfg_changed = false;
                if pick.zoom != st.config.loupe_zoom {
                    st.config.loupe_zoom = pick.zoom;
                    if let Some(ref p) = st.config_path { let _ = st.config.save(p); }
                    cfg_changed = true;
                }
                st.history.push(pick.color);
                if let Some(ref p) = st.state_path { let _ = st.history.save(p); }
                settings_window::ui::refresh_data(
                    Some(st.history.clone()),
                    if cfg_changed { Some(st.config.clone()) } else { None },
                    st.hk_errs.clone(),
                    st.hk_pin_err.clone(),
                );
                // Quiet in-window feedback only, no Windows balloon notification.
                settings_window::ui::notify_toast(format!("Copied {}", pick.formatted), false);
            }
        }
    });
}

#[cfg(windows)]
fn do_measure() {
    let args = APP.with(|a| {
        let mut g = a.try_borrow_mut().ok()?;
        let st = g.as_mut()?;
        if st.overlay_busy { return None; }
        st.overlay_busy = true;
        Some((st.config.parsed_unit(), st.config.ruler_angle_snap, st.palette.clone()))
    });
    let Some((unit, snap, pal)) = args else { return; };
    let res = overlay_ruler::run_ruler(unit, snap, &pal);
    APP.with(|a| {
        if let Ok(mut g) = a.try_borrow_mut() && let Some(st) = g.as_mut() {
            st.overlay_busy = false;
            if let Some(r) = res {
                settings_window::ui::notify_toast(format!("Copied {}", r.summary), false);
            }
        }
    });
}

#[cfg(windows)]
fn do_zoom(preview: bool) {
    let args = APP.with(|a| {
        let mut g = a.try_borrow_mut().ok()?;
        let st = g.as_mut()?;
        if st.overlay_busy { return None; }
        st.overlay_busy = true;
        let trigger = if preview {
            if st.config.is_zoom_toggle()
                && let Some(hk) = st.hk_zoom_parsed
            {
                hyperzoom::ZoomTrigger::Toggle(hk)
            } else {
                hyperzoom::ZoomTrigger::Preview
            }
        } else if let Some(hk) = st.hk_zoom_parsed {
            if st.config.is_zoom_toggle() {
                hyperzoom::ZoomTrigger::Toggle(hk)
            } else {
                hyperzoom::ZoomTrigger::Hold(hk)
            }
        } else {
            hyperzoom::ZoomTrigger::Preview
        };
        Some((trigger, st.config.clamped_hyperzoom(), st.config.hyperzoom_grid, st.palette.clone()))
    });
    let Some((trigger, scale, grid, pal)) = args else { return; };
    let new_scale = hyperzoom::run_fullscreen_zoom(trigger, scale, grid, &pal);
    APP.with(|a| {
        if let Ok(mut g) = a.try_borrow_mut() && let Some(st) = g.as_mut() {
            st.overlay_busy = false;
            if st.config.hyperzoom_grid && new_scale != st.config.hyperzoom_scale {
                st.config.hyperzoom_scale = new_scale.clamp(2, 12);
                if let Some(ref p) = st.config_path { let _ = st.config.save(p); }
                settings_window::ui::refresh_data(None, Some(st.config.clone()), st.hk_errs.clone(), st.hk_pin_err.clone());
            }
        }
    });
}

#[cfg(windows)]
fn do_pin() {
    let args = APP.with(|a| {
        let mut g = a.try_borrow_mut().ok()?;
        let st = g.as_mut()?;
        if st.overlay_busy { return None; }
        st.overlay_busy = true;
        Some((st.config.parsed_pin_density(), st.config.pin_save_crops, st.palette.clone()))
    });
    let Some((density, save_crops, pal)) = args else { return; };
    let res = overlay_pin::run_pin_picker(density, save_crops, &pal);
    APP.with(|a| {
        if let Ok(mut g) = a.try_borrow_mut() && let Some(st) = g.as_mut() {
            st.overlay_busy = false;
            if let Some(r) = res {
                let mut cfg_changed = false;
                if r.density.id() != st.config.pin_density {
                    st.config.pin_density = r.density.id().to_string();
                    if let Some(ref p) = st.config_path { let _ = st.config.save(p); }
                    cfg_changed = true;
                }
                settings_window::ui::refresh_pin_count(r.count);
                if cfg_changed {
                    settings_window::ui::refresh_data(None, Some(st.config.clone()), st.hk_errs.clone(), st.hk_pin_err.clone());
                }
                let lbl = if r.count == 1 { "1 pin".to_string() } else { format!("{} pins", r.count) };
                settings_window::ui::notify_toast(format!("Copied {lbl}"), false);
            }
        }
    });
}

#[cfg(windows)]
fn do_launch() {
    let args = APP.with(|a| {
        let mut g = a.try_borrow_mut().ok()?;
        let st = g.as_mut()?;
        if st.overlay_busy { return None; }
        st.overlay_busy = true;
        Some((st.entries.clone(), st.palette.clone()))
    });
    let Some((entries, pal)) = args else { return; };
    let outcome = launcher_popup::run_launcher_popup(&entries, &pal);
    APP.with(|a| { if let Ok(mut g) = a.try_borrow_mut() && let Some(st) = g.as_mut() { st.overlay_busy = false; } });
    if matches!(outcome, launcher_popup::LauncherOutcome::OpenSettingsLauncher) {
        open_settings(Some(Tab::Shortcuts), false);
    }
}

#[cfg(windows)]
fn parse_tab_arg(name: Option<&str>) -> Option<Tab> {
    match name?.trim().to_ascii_lowercase().as_str() {
        "tools" | "home" => Some(Tab::Tools),
        "general" => Some(Tab::General),
        "appearance" | "theme" => Some(Tab::Appearance),
        "shortcuts" | "launcher" => Some(Tab::Shortcuts),
        "history" => Some(Tab::History),
        "picker" | "color" => Some(Tab::Picker),
        "ruler" | "measure" => Some(Tab::Ruler),
        "zoom" | "hyperzoom" => Some(Tab::Zoom),
        "pin" | "snag" => Some(Tab::Pin),
        "about" => Some(Tab::About),
        _ => None,
    }
}

#[cfg(windows)]
fn run_host(initial: Command, cli_theme: Option<Theme>, initial_tab: Option<String>) {
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW,
        HWND_MESSAGE, KillTimer, MSG, PostMessageW, PostQuitMessage, RegisterClassW, SetTimer,
        TranslateMessage, WM_CONTEXTMENU, WM_DESTROY, WM_HOTKEY, WM_LBUTTONUP, WM_RBUTTONUP,
        WM_TIMER, WNDCLASSW,
    };
    use windows::core::PCWSTR;

    unsafe { let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2); }
    {
        use windows::Win32::Foundation::ERROR_SUCCESS;
        use windows::Win32::System::Registry::{
            HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, RegCloseKey, RegOpenKeyExW, RegQueryValueExW,
        };
        let sub: Vec<u16> = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"
            .encode_utf16().chain(std::iter::once(0)).collect();
        let name: Vec<u16> = "AppsUseLightTheme"
            .encode_utf16().chain(std::iter::once(0)).collect();
        let mut hkey = HKEY::default();
        if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(sub.as_ptr()), 0, KEY_QUERY_VALUE, &mut hkey) } == ERROR_SUCCESS {
            let mut val = 0u32;
            let mut size = 4u32;
            if unsafe { RegQueryValueExW(hkey, PCWSTR(name.as_ptr()), None, None, Some(&mut val as *mut u32 as *mut u8), Some(&mut size)) } == ERROR_SUCCESS {
                look::set_system_uses_dark_mode(val == 0);
            }
            unsafe { let _ = RegCloseKey(hkey); }
        }
    }

    unsafe extern "system" fn host_wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        match msg {
            WM_TIMER => {
                if wparam.0 == HOLD_TIMER_ID {
                    let holding = hold_hint::win::is_holding();
                    let data = APP.with(|a| {
                        let g = a.try_borrow().ok()?;
                        let st = g.as_ref()?;
                        if st.overlay_busy || !st.config.hold_hint { return None; }
                        Some((st.palette.clone(), st.shortcut_pairs()))
                    });
                    if let Some((pal, pairs)) = data {
                        hold_hint::win::GUIDE.with(|g| {
                            if let Ok(mut b) = g.try_borrow_mut() && let Some(guide) = b.as_mut() {
                                guide.tick(&pal, &pairs);
                            }
                        });
                    }
                    // Adaptive interval: silky 16ms while holding modifier, quiet 100ms when idle.
                    unsafe { let _ = SetTimer(hwnd, HOLD_TIMER_ID, if holding { 16 } else { 100 }, None); }
                }
                LRESULT(0)
            }
            WM_HOTKEY => {
                match wparam.0 as i32 {
                    HOTKEY_ID_PICK => unsafe { let _ = PostMessageW(hwnd, WM_APP_DO_PICK, WPARAM(0), LPARAM(0)); },
                    HOTKEY_ID_RULER => unsafe { let _ = PostMessageW(hwnd, WM_APP_DO_MEASURE, WPARAM(0), LPARAM(0)); },
                    HOTKEY_ID_ZOOM => unsafe { let _ = PostMessageW(hwnd, WM_APP_DO_ZOOM, WPARAM(0), LPARAM(0)); },
                    HOTKEY_ID_PIN => unsafe { let _ = PostMessageW(hwnd, WM_APP_DO_PIN, WPARAM(0), LPARAM(0)); },
                    HOTKEY_ID_LAUNCH => unsafe { let _ = PostMessageW(hwnd, WM_APP_DO_LAUNCH, WPARAM(0), LPARAM(0)); },
                    other => {
                        let entry = APP.with(|a| {
                            let g = a.try_borrow().ok()?;
                            let st = g.as_ref()?;
                            let (_, idx, _) = st.hk_apps.iter().find(|(hid, _, _)| *hid == other)?;
                            st.entries.get(*idx).cloned()
                        });
                        if let Some(e) = entry { let _ = launch::execute_entry(&e); }
                    }
                }
                LRESULT(0)
            }
            WM_APP_DO_PICK => { do_pick(); LRESULT(0) }
            WM_APP_DO_MEASURE => { do_measure(); LRESULT(0) }
            WM_APP_DO_ZOOM => { do_zoom(wparam.0 != 0); LRESULT(0) }
            WM_APP_DO_PIN => { do_pin(); LRESULT(0) }
            WM_APP_DO_LAUNCH => { do_launch(); LRESULT(0) }
            WM_APP_DO_SETTINGS => { open_settings(None, false); LRESULT(0) }
            WM_APP_DO_ONBOARDING => { open_settings(None, true); LRESULT(0) }
            WM_APP_LOOK_CHANGED => { APP.with(|a| { if let Ok(mut g) = a.try_borrow_mut() && let Some(st) = g.as_mut() { st.reload_look(); } }); LRESULT(0) }
            WM_APP_TRAY => {
                let ev = (lparam.0 & 0xFFFF) as u32;
                if ev == WM_LBUTTONUP {
                    unsafe { let _ = PostMessageW(hwnd, WM_APP_DO_PICK, WPARAM(0), LPARAM(0)); }
                } else if ev == WM_RBUTTONUP || ev == WM_CONTEXTMENU {
                    let hks = APP.with(|a| a.try_borrow().ok().and_then(|g| g.as_ref().map(|st| (st.config.hotkey_pick.clone(), st.config.hotkey_ruler.clone(), st.config.hotkey_zoom.clone(), st.config.hotkey_launch.clone()))));
                    if let Some((hp, hr, hz, hl)) = hks && let Some(cmd) = tray::show_tray_menu(hwnd, &hp, &hr, &hz, &hl) {
                        match cmd {
                            tray::TrayCommand::Pick => unsafe { let _ = PostMessageW(hwnd, WM_APP_DO_PICK, WPARAM(0), LPARAM(0)); },
                            tray::TrayCommand::Ruler => unsafe { let _ = PostMessageW(hwnd, WM_APP_DO_MEASURE, WPARAM(0), LPARAM(0)); },
                            tray::TrayCommand::Zoom => unsafe { let _ = PostMessageW(hwnd, WM_APP_DO_ZOOM, WPARAM(1), LPARAM(0)); },
                            tray::TrayCommand::Pin => unsafe { let _ = PostMessageW(hwnd, WM_APP_DO_PIN, WPARAM(0), LPARAM(0)); },
                            tray::TrayCommand::Launch => unsafe { let _ = PostMessageW(hwnd, WM_APP_DO_LAUNCH, WPARAM(0), LPARAM(0)); },
                            tray::TrayCommand::Settings => unsafe { let _ = PostMessageW(hwnd, WM_APP_DO_SETTINGS, WPARAM(0), LPARAM(0)); },
                            tray::TrayCommand::Quit => { settings_window::ui::close_if_open(); unsafe { let _ = DestroyWindow(hwnd); } }
                        }
                    }
                }
                LRESULT(0)
            }
            WM_APP_REMOTE => {
                let cmd = decode_command(wparam.0 as u32);
                let sender_ver = lparam.0 as u32;
                let my_ver = current_packed_version();
                match cmd {
                    Some(Command::Open) => {
                        if sender_ver > my_ver { settings_window::ui::close_if_open(); unsafe { let _ = DestroyWindow(hwnd); } return LRESULT(REMOTE_REPLY_TAKEOVER); }
                        unsafe { let _ = PostMessageW(hwnd, WM_APP_DO_SETTINGS, WPARAM(0), LPARAM(0)); } LRESULT(REMOTE_REPLY_STAY)
                    }
                    Some(Command::Resident) => {
                        if sender_ver > my_ver { settings_window::ui::close_if_open(); unsafe { let _ = DestroyWindow(hwnd); } return LRESULT(REMOTE_REPLY_TAKEOVER); }
                        LRESULT(REMOTE_REPLY_STAY)
                    }
                    Some(Command::Pick) => { unsafe { let _ = PostMessageW(hwnd, WM_APP_DO_PICK, WPARAM(0), LPARAM(0)); } LRESULT(REMOTE_REPLY_STAY) }
                    Some(Command::Measure) => { unsafe { let _ = PostMessageW(hwnd, WM_APP_DO_MEASURE, WPARAM(0), LPARAM(0)); } LRESULT(REMOTE_REPLY_STAY) }
                    Some(Command::Zoom) => { unsafe { let _ = PostMessageW(hwnd, WM_APP_DO_ZOOM, WPARAM(1), LPARAM(0)); } LRESULT(REMOTE_REPLY_STAY) }
                    Some(Command::Pin) => { unsafe { let _ = PostMessageW(hwnd, WM_APP_DO_PIN, WPARAM(0), LPARAM(0)); } LRESULT(REMOTE_REPLY_STAY) }
                    Some(Command::Launch) => { unsafe { let _ = PostMessageW(hwnd, WM_APP_DO_LAUNCH, WPARAM(0), LPARAM(0)); } LRESULT(REMOTE_REPLY_STAY) }
                    Some(Command::Settings) => { unsafe { let _ = PostMessageW(hwnd, WM_APP_DO_SETTINGS, WPARAM(0), LPARAM(0)); } LRESULT(REMOTE_REPLY_STAY) }
                    Some(Command::Onboarding) => { unsafe { let _ = PostMessageW(hwnd, WM_APP_DO_ONBOARDING, WPARAM(0), LPARAM(0)); } LRESULT(REMOTE_REPLY_STAY) }
                    Some(Command::Quit) | Some(Command::Uninstall { .. }) => { settings_window::ui::close_if_open(); unsafe { let _ = DestroyWindow(hwnd); } LRESULT(REMOTE_REPLY_STAY) }
                    None => LRESULT(REMOTE_REPLY_STAY),
                }
            }
            WM_DESTROY => {
                unsafe { let _ = KillTimer(hwnd, HOLD_TIMER_ID); }
                hold_hint::win::GUIDE.with(|g| { let _ = g.try_borrow_mut().map(|mut b| b.take()); });
                APP.with(|a| { let _ = a.try_borrow_mut().map(|mut b| b.take()); });
                unsafe { PostQuitMessage(0); }
                LRESULT(0)
            }
            _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
        }
    }

    let Ok(hinst) = (unsafe { GetModuleHandleW(PCWSTR::null()) }) else { return; };
    let cls = host_class_wide();
    unsafe { let _ = RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(host_wndproc), hInstance: hinst.into(), lpszClassName: PCWSTR(cls.as_ptr()), ..Default::default() }); }
    let Ok(hwnd) = (unsafe { CreateWindowExW(Default::default(), PCWSTR(cls.as_ptr()), PCWSTR::null(), Default::default(), 0, 0, 0, 0, HWND_MESSAGE, None, hinst, None) }) else { return; };

    let config_path = paths::config_file();
    let launch_path = paths::launch_file();
    let state_path = paths::state_file();
    let look_path = look_json_path();
    let config = config_path.as_deref().map(Config::load).unwrap_or_default();
    let entries = launch_path.as_deref().map(load_launch_entries).unwrap_or_default();
    let history = state_path.as_deref().map(History::load).unwrap_or_default();
    let look = load_look(look_path.as_deref(), cli_theme);
    let palette = resolve_palette_with_options(
        &look,
        config.parsed_preset(),
        config.follow_look,
        config.follow_material,
        config.follow_accent,
        config.follow_font,
    );
    let tray = tray::TrayIcon::install(hwnd).ok();
    let watcher = look_path.clone().and_then(|p| LookWatcher::spawn(p, hwnd.0 as isize, WM_APP_LOOK_CHANGED));

    if let Some(guide) = hold_hint::win::HoldGuide::new(&palette) {
        guide.set_enabled(config.hold_hint);
        hold_hint::win::GUIDE.with(|g| *g.borrow_mut() = Some(guide));
    }

    let mut st = AppState {
        hwnd, cli_theme, config_path, launch_path, state_path, look_path, config, entries, history,
        look, palette, _tray: tray, _watcher: watcher, hk_pick: None, hk_ruler: None, hk_zoom: None,
        hk_zoom_parsed: None, hk_launch: None, hk_pin: None, hk_pin_err: None, hk_apps: Vec::new(),
        hk_errs: (None, None, None, None), overlay_busy: false,
    };
    st.rebind_hotkeys();
    APP.with(|a| *a.borrow_mut() = Some(st));
    unsafe { let _ = SetTimer(hwnd, HOLD_TIMER_ID, 80, None); }

    match initial {
        Command::Open | Command::Settings => {
            if let Some(t) = parse_tab_arg(initial_tab.as_deref()) {
                open_settings(Some(t), false);
            } else {
                unsafe { let _ = PostMessageW(hwnd, WM_APP_DO_SETTINGS, WPARAM(0), LPARAM(0)); }
            }
        }
        Command::Onboarding => {
            unsafe { let _ = PostMessageW(hwnd, WM_APP_DO_ONBOARDING, WPARAM(0), LPARAM(0)); }
        }
        Command::Pick => unsafe { let _ = PostMessageW(hwnd, WM_APP_DO_PICK, WPARAM(0), LPARAM(0)); },
        Command::Measure => unsafe { let _ = PostMessageW(hwnd, WM_APP_DO_MEASURE, WPARAM(0), LPARAM(0)); },
        Command::Zoom => unsafe { let _ = PostMessageW(hwnd, WM_APP_DO_ZOOM, WPARAM(1), LPARAM(0)); },
        Command::Pin => unsafe { let _ = PostMessageW(hwnd, WM_APP_DO_PIN, WPARAM(0), LPARAM(0)); },
        Command::Launch => unsafe { let _ = PostMessageW(hwnd, WM_APP_DO_LAUNCH, WPARAM(0), LPARAM(0)); },
        Command::Resident | Command::Quit | Command::Uninstall { .. } => {}
    }

    let mut msg = MSG::default();
    unsafe {
        while GetMessageW(&mut msg, HWND::default(), 0, 0).0 > 0 {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    // Always tear down TLS state before process exit so LookWatcher::drop never runs during TLS cleanup.
    hold_hint::win::GUIDE.with(|g| { let _ = g.try_borrow_mut().map(|mut b| b.take()); });
    APP.with(|a| { let _ = a.try_borrow_mut().map(|mut b| b.take()); });
}
