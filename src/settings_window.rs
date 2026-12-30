//! `toolbx+` v0.5.0 UI:
//! - Tools FIRST: opens to a sleek 2x2 Tools Hub before any settings
//! - Built-in 3-step Onboarding Wizard (matching Notchi's calm welcome flow)
//! - Built-in searchable Installed Apps Picker with real Windows icons (no File Explorer!)
//! - Every global shortcut can be toggled On / Off independently
//! - Crisp premultiplied icons with zero weird outlines or halos
//! - True DWM Mica / Acrylic / Glass translucency + single non-overlapping toast

use crate::config::Config;
use crate::history::History;
use crate::launch_spec::LaunchEntry;
use crate::look::{Palette, StylePreset};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Tools,
    Picker,
    Ruler,
    Zoom,
    Pin,
    Shortcuts,
    General,
    Appearance,
    History,
    About,
}

impl Tab {
    pub const GROUP_TOOLS: [Tab; 6] = [Tab::Tools, Tab::Picker, Tab::Ruler, Tab::Zoom, Tab::Pin, Tab::Shortcuts];
    pub const GROUP_SETTINGS: [Tab; 3] = [Tab::General, Tab::Appearance, Tab::History];

    pub fn label(self) -> &'static str {
        match self {
            Tab::Tools => "Tools",
            Tab::Picker => "Color Picker",
            Tab::Ruler => "Ruler",
            Tab::Zoom => "Screen Zoom",
            Tab::Pin => "Element Pin",
            Tab::Shortcuts => "Shortcuts",
            Tab::General => "General",
            Tab::Appearance => "Appearance",
            Tab::History => "History",
            Tab::About => "About",
        }
    }
}

pub enum SettingsAction {
    PickNow,
    RulerNow,
    ZoomPreview,
    PinNow,
    CopyPinBatch,
    OpenPinsFolder,
    ClearPinBatch,
    LaunchNow,
    LaunchEntry(LaunchEntry),
    SaveConfig(Config),
    SaveLaunchEntries(Vec<LaunchEntry>),
    ClearHistory,
    CopyColor(crate::color_core::Rgb),
    SetAutostart(bool),
    RebindHotkeys,
    OpenConfigFolder,
    ResetLook,
}

pub struct SettingsSnapshot {
    pub config: Config,
    pub entries: Vec<LaunchEntry>,
    pub history: History,
    pub palette: Palette,
    pub theme_name: String,
    pub autostart_on: bool,
    pub hk_pick_err: Option<String>,
    pub hk_ruler_err: Option<String>,
    pub hk_zoom_err: Option<String>,
    pub hk_launch_err: Option<String>,
    pub hk_pin_err: Option<String>,
    pub pin_count: usize,
    pub tab: Option<Tab>,
    pub show_onboarding: bool,
}

#[cfg(windows)]
pub mod ui {
    use super::{Config, Palette, SettingsAction, SettingsSnapshot, StylePreset, Tab};
    use crate::anim::{BorderBeam, Spring, SpringConfig, ToastQueue, ToggleAnim};
    use crate::app_icon_extract::win::IconCache;
    use crate::apps_index::{DiscoveredApp, discover_installed_apps, filter_apps};
    use crate::color_core::{ColorFormat, Rgb, blend_over_rgb, contrast_ratio};
    use crate::hotkey::{ChordError, Hotkey, is_modifier_vk, modifier_bits, validate_chord};
    use crate::launch_spec::{LaunchEntry, LaunchKind, validate_entry};
    use crate::measure::Unit;
    use crate::raster::{Canvas, IconKind};
    use crate::shaders::apply_glass_sheen;
    use crate::text::win::{Align, CachedDib, Fonts, draw_text, draw_text_glass, fix_alpha_opaque};
    use std::cell::RefCell;
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
    use windows::Win32::Graphics::Dwm::{
        DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
        DwmExtendFrameIntoClientArea, DwmSetWindowAttribute, DWMWCP_ROUND,
    };
    use windows::Win32::Graphics::Gdi::{BeginPaint, BitBlt, EndPaint, InvalidateRect, PAINTSTRUCT, SRCCOPY};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::Controls::MARGINS;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetKeyState, ReleaseCapture, SetCapture, SetFocus, VK_BACK, VK_CONTROL, VK_ESCAPE,
        VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, GetCursorPos,
        GetSystemMetrics, GetWindowRect, ICON_BIG, ICON_SMALL, IDC_ARROW, IsWindow,
        IsWindowVisible, KillTimer, LoadCursorW, RegisterClassW, SM_CXSCREEN, SM_CYSCREEN,
        SW_MINIMIZE, SW_RESTORE, SW_SHOW, SWP_NOSIZE, SWP_NOZORDER, SendMessageW, SetCursor,
        SetForegroundWindow, SetTimer, SetWindowPos, ShowWindow, WM_CHAR, WM_CLOSE, WM_DESTROY,
        WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT,
        WM_SETCURSOR, WM_SETICON, WM_SYSKEYDOWN, WM_TIMER, WNDCLASSW, WS_EX_APPWINDOW,
        WS_MINIMIZEBOX, WS_POPUP,
    };
    use windows::core::PCWSTR;

    const CLS_NAME: &str = "ToolbxPlusSettings";
    const WIN_W: i32 = 860;
    const WIN_H: i32 = 608;
    const SB_W: i32 = 216;
    const PAD: i32 = 28;
    const TITLE_H: i32 = 44;
    const TIMER_ID: usize = 10;

    #[derive(Clone, Debug, PartialEq)]
    enum HitId {
        WinMin,
        WinClose,
        Tab(Tab),
        OnbBack,
        OnbNext,
        BtnRestartOnboarding,
        StyleCard(StylePreset),
        ToggleFollowMaterial,
        ToggleFollowAccent,
        ToggleFollowFont,
        ToggleHkPick,
        ToggleHkRuler,
        ToggleHkZoom,
        ToggleHkPin,
        ToggleHkLaunch,
        RecPick,
        RecRuler,
        RecZoom,
        RecPin,
        RecLaunch,
        RecApp(usize),
        PresetPick(String),
        PresetRuler(String),
        PresetZoom(String),
        PresetPin(String),
        PresetLaunch(String),
        FmtPill(ColorFormat),
        ZoomMinus,
        ZoomPlus,
        BtnPickNow,
        UnitPill(Unit),
        ToggleAngleSnap,
        BtnRulerNow,
        HzMinus,
        HzPlus,
        ZoomModePill(bool),
        ToggleHzGrid,
        BtnZoomPreview,
        PinDensityPill(crate::pin_core::PinDensity),
        TogglePinCrops,
        BtnPinNow,
        BtnCopyPinBatch,
        BtnOpenPinsFolder,
        BtnClearPinBatch,
        BtnLaunchPalette,
        BtnLaunchEntry(usize),
        BtnDeleteEntry(usize),
        BtnAddToggle,
        AppSearchBox,
        PickInstalledApp(String, String),
        AddBrowse,
        Swatch(usize),
        ClearHistory,
        ToggleAutostart,
        ToggleHoldHint,
        ToggleGlass,
        BtnOpenConfig,
    }

    #[derive(Clone, Debug)]
    struct HitRect { x: i32, y: i32, w: i32, h: i32, id: HitId }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum RecordingTarget { Pick, Ruler, Zoom, Pin, Launch, App(usize) }

    struct Txt { x: i32, y: i32, w: i32, h: i32, s: String, col: Rgb, align: Align, kind: u8 }

    struct State {
        hwnd: HWND,
        snap: SettingsSnapshot,
        fonts: Fonts,
        icons: IconCache,
        _icon_big: Option<crate::appicon::AppIcon>,
        _icon_small: Option<crate::appicon::AppIcon>,
        title_icon: Option<crate::appicon::AppIcon>,
        installed_apps: Vec<DiscoveredApp>,
        app_query: String,
        app_search_focus: bool,
        app_scroll: i32,
        adding: bool,
        onboarding: bool,
        onb_step: u8, // 0, 1, 2
        canvas: Canvas,
        dib: CachedDib,
        mask_dib: CachedDib,
        tab: Tab,
        pill_y: f32,
        pill_target_y: f32,
        zoom_anim: Spring,
        hz_anim: Spring,
        toggle_snap: ToggleAnim,
        toggle_grid: ToggleAnim,
        toggle_mat: ToggleAnim,
        toggle_acc: ToggleAnim,
        toggle_font: ToggleAnim,
        toggle_hold: ToggleAnim,
        toggle_glass: ToggleAnim,
        toggle_auto: ToggleAnim,
        toggle_hk_pick: ToggleAnim,
        toggle_hk_ruler: ToggleAnim,
        toggle_hk_zoom: ToggleAnim,
        toggle_hk_pin: ToggleAnim,
        toggle_hk_launch: ToggleAnim,
        toggle_pin_crops: ToggleAnim,
        toasts: ToastQueue,
        beam: BorderBeam,
        hits: Vec<HitRect>,
        hover: Option<HitId>,
        recording: Option<RecordingTarget>,
        scroll_launcher: i32,
        dragging_win: bool,
        drag_offset: POINT,
        timer_on: bool,
        last_tick: std::time::Instant,
        pending: Vec<SettingsAction>,
        on_action: Option<Box<dyn FnMut(SettingsAction) -> Result<(), String>>>,
    }

    thread_local! {
        static SSTATE: RefCell<Option<State>> = const { RefCell::new(None) };
    }

    fn nav_row_y(tab: Tab, win_h: i32) -> i32 {
        match tab {
            Tab::Tools => 90,
            Tab::Picker => 90 + 36,
            Tab::Ruler => 90 + 36 * 2,
            Tab::Zoom => 90 + 36 * 3,
            Tab::Pin => 90 + 36 * 4,
            Tab::Shortcuts => 90 + 36 * 5,
            Tab::General => 90 + 36 * 6 + 32,
            Tab::Appearance => 90 + 36 * 7 + 32,
            Tab::History => 90 + 36 * 8 + 32,
            Tab::About => win_h - 52,
        }
    }

    fn start_timer(st: &mut State) {
        if !st.timer_on && !st.hwnd.0.is_null() {
            unsafe { let _ = SetTimer(st.hwnd, TIMER_ID, 14, None); }
            st.timer_on = true;
            st.last_tick = std::time::Instant::now();
        }
    }

    fn stop_timer(st: &mut State) {
        if st.timer_on && !st.hwnd.0.is_null() {
            unsafe { let _ = KillTimer(st.hwnd, TIMER_ID); }
            st.timer_on = false;
        }
    }

    fn push_toast(st: &mut State, msg: impl Into<String>, is_error: bool) {
        st.toasts.push_replacing(msg.into(), is_error, 2.0);
        start_timer(st);
        unsafe { let _ = InvalidateRect(st.hwnd, None, false); }
    }

    fn push_t(texts: &mut Vec<Txt>, x: i32, y: i32, w: i32, h: i32, s: String, col: Rgb, align: Align, kind: u8) {
        texts.push(Txt { x, y, w, h, s, col, align, kind });
    }

    fn apply_dwm_attrs(hwnd: HWND, p: &Palette) {
        let dark: i32 = if p.is_dark { 1 } else { 0 };
        let round = DWMWCP_ROUND;
        let backdrop: i32 = match p.material.trim().to_ascii_lowercase().as_str() {
            "mica" => 2,
            "acrylic" | "glass" => 3,
            "mica_alt" | "tabbed" => 4,
            _ => 1,
        };
        let margins = if p.uses_backdrop() {
            MARGINS { cxLeftWidth: -1, cxRightWidth: -1, cyTopHeight: -1, cyBottomHeight: -1 }
        } else {
            MARGINS { cxLeftWidth: 0, cxRightWidth: 0, cyTopHeight: 0, cyBottomHeight: 0 }
        };
        unsafe {
            let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const _ as *const _, std::mem::size_of_val(&dark) as u32);
            let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &round as *const _ as *const _, std::mem::size_of_val(&round) as u32);
            let _ = DwmSetWindowAttribute(hwnd, DWMWA_SYSTEMBACKDROP_TYPE, &backdrop as *const _ as *const _, std::mem::size_of_val(&backdrop) as u32);
            let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);
        }
    }

    fn flush_pending() {
        let (pending, mut cb) = SSTATE.with(|s| {
            let Ok(mut g) = s.try_borrow_mut() else { return (Vec::new(), None); };
            let Some(st) = g.as_mut() else { return (Vec::new(), None); };
            if st.pending.is_empty() { return (Vec::new(), None); }
            let acts = std::mem::take(&mut st.pending);
            (acts, st.on_action.take())
        });
        if pending.is_empty() { return; }

        let mut errs: Vec<String> = Vec::new();
        if let Some(ref mut handler) = cb {
            for act in pending {
                if let Err(e) = handler(act) { errs.push(e); }
            }
        }
        SSTATE.with(|s| {
            if let Ok(mut g) = s.try_borrow_mut() && let Some(st) = g.as_mut() {
                if st.on_action.is_none() { st.on_action = cb; }
                for e in errs { push_toast(st, e, true); }
            }
        });
    }

    fn draw_toggle_labeled(
        canvas: &mut Canvas,
        texts: &mut Vec<Txt>,
        right_x: i32,
        y: i32,
        anim: &ToggleAnim,
        on: bool,
        p: &Palette,
    ) {
        let tw = 40i32;
        let th = 22i32;
        let tx = right_x - tw;
        let t = anim.value();
        let track_off = if p.is_dark { Rgb::new(42, 42, 48) } else { Rgb::new(206, 206, 214) };
        let track = crate::color_core::mix(track_off, p.accent, t as f64);
        let bc = if t > 0.5 { p.accent } else if p.is_dark { Rgb::new(130, 130, 142) } else { Rgb::new(150, 150, 160) };
        canvas.fill_squircle(tx, y, tw, th, 11.0, track, Some((bc, 1.0)));

        let knob_d = 14.0_f32;
        let min_x = tx as f32 + 4.0;
        let max_x = tx as f32 + tw as f32 - 4.0 - knob_d;
        let kx = min_x + (max_x - min_x) * t;
        let knob_col = if t > 0.5 { Rgb::new(20, 20, 24) } else { Rgb::new(235, 235, 240) };
        canvas.fill_circle_aa(kx + knob_d * 0.5, y as f32 + th as f32 * 0.5, knob_d * 0.5, knob_col, 1.0);
        push_t(texts, tx - 36, y, 28, th, if on { "On" } else { "Off" }.into(), p.text_secondary, Align::Right, 1);
    }

    fn draw_style_preview(canvas: &mut Canvas, x: i32, y: i32, w: i32, h: i32, preset: StylePreset, accent: Rgb) {
        let r = 8.0_f32;
        match preset {
            StylePreset::RustyFiles => {
                canvas.fill_squircle(x, y, w, h, r, Rgb::new(56, 58, 66), None);
                canvas.fill_rect(x + w / 2, y, w / 2, h, Rgb::new(228, 230, 236));
                canvas.stroke_squircle(x, y, w, h, r, 1.0, Rgb::new(110, 110, 120), 0.35);
                let pw = w - 26;
                canvas.fill_squircle(x + 13, y + 6, pw, 22, 9.0, Rgb::new(250, 250, 252), Some((Rgb::new(210, 210, 220), 0.8)));
                canvas.fill_squircle(x + 18, y + 10, 14, 14, 4.0, accent, None);
                canvas.fill_rect(x + 36, y + 13, pw - 36, 3, Rgb::new(90, 90, 96));
                canvas.fill_rect(x + 36, y + 18, pw - 46, 3, Rgb::new(180, 180, 188));
            }
            _ => {
                for py in y..(y + h) {
                    let fy = (py - y) as f32 / h.max(1) as f32;
                    for px in x..(x + w) {
                        let fx = (px - x) as f32 / w.max(1) as f32;
                        let col = if fx < 0.48 { Rgb::new(236, 134, 72) } else if fy > 0.48 { Rgb::new(42, 186, 148) } else { Rgb::new(124, 96, 240) };
                        canvas.set_opaque(px, py, col);
                    }
                }
                let (pill_bg, pill_a, line_c, b_col) = match preset {
                    StylePreset::Classic => (Rgb::new(8, 8, 10), 1.0, Rgb::WHITE, Rgb::new(40, 40, 46)),
                    StylePreset::Smoked => (Rgb::new(22, 22, 28), 0.82, Rgb::WHITE, Rgb::new(120, 120, 134)),
                    StylePreset::Frosted => (Rgb::new(44, 46, 58), 0.62, Rgb::WHITE, Rgb::new(180, 182, 198)),
                    StylePreset::Liquid => (Rgb::new(200, 206, 224), 0.28, Rgb::WHITE, Rgb::new(240, 244, 255)),
                    StylePreset::Light => (Rgb::new(252, 252, 254), 0.96, Rgb::new(24, 24, 28), Rgb::new(210, 212, 220)),
                    StylePreset::RustyFiles => (Rgb::BLACK, 1.0, Rgb::WHITE, Rgb::WHITE),
                };
                let pw = w - 24;
                canvas.fill_squircle_alpha(x + 12, y + 6, pw, 22, 9.0, pill_bg, pill_a, Some((b_col, 1.0)));
                canvas.fill_squircle(x + 17, y + 10, 14, 14, 4.0, accent, None);
                canvas.fill_rect_alpha(x + 36, y + 13, pw - 36, 3, line_c, 0.85);
                canvas.fill_rect_alpha(x + 36, y + 18, pw - 48, 3, line_c, 0.55);
            }
        }
    }

    fn draw_style_gallery(st: &mut State, texts: &mut Vec<Txt>, cx: i32, cy: i32, cw: i32, p: &Palette) -> i32 {
        let box_h = 114;
        st.canvas.fill_squircle(cx, cy, cw, box_h, 12.0, p.card, Some((p.border, 1.0)));
        let active_preset = st.snap.config.parsed_preset();
        let gap = 8;
        let inner_pad = 12;
        let card_w = (cw - inner_pad * 2 - gap * 5) / 6;
        for (i, preset) in StylePreset::ALL.iter().enumerate() {
            let px = cx + inner_pad + i as i32 * (card_w + gap);
            let py = cy + 12;
            let sel = *preset == active_preset;
            draw_style_preview(&mut st.canvas, px, py, card_w, 60, *preset, p.accent);
            if sel {
                st.canvas.stroke_squircle(px - 2, py - 2, card_w + 4, 64, 10.0, 2.0, p.accent, 1.0);
            } else if st.hover == Some(HitId::StyleCard(*preset)) {
                st.canvas.stroke_squircle(px - 1, py - 1, card_w + 2, 62, 9.0, 1.2, p.text_tertiary, 0.7);
            }
            push_t(texts, px, py + 68, card_w, 22, preset.label().into(), if sel { p.text } else { p.text_secondary }, Align::Center, if sel { 2 } else { 3 });
            st.hits.push(HitRect { x: px - 2, y: py - 2, w: card_w + 4, h: 90, id: HitId::StyleCard(*preset) });
        }
        cy + box_h + 14
    }

    fn render_onboarding(st: &mut State, w: i32, h: i32, texts: &mut Vec<Txt>, p: &Palette) {
        let uses_glass = p.uses_backdrop();
        st.canvas.clear_rgba(p.content, if uses_glass { p.content_alpha } else { 255 });
        st.canvas.stroke_squircle(0, 0, w, h, 10.0, 1.0, p.border, 0.85);

        let pad_x = 58;
        let cw = w - pad_x * 2;
        let mut cy = 44;

        // Top-right close button
        let close_x = w - 40;
        if st.hover == Some(HitId::WinClose) {
            st.canvas.fill_squircle(close_x, 10, 28, 28, 7.0, p.danger, None);
        }
        st.canvas.draw_icon(IconKind::Close, close_x as f32 + 14.0, 24.0, 10.5, if st.hover == Some(HitId::WinClose) { Rgb::WHITE } else { p.text_secondary }, 1.0);
        st.hits.push(HitRect { x: close_x, y: 10, w: 28, h: 28, id: HitId::WinClose });

        let step_label = format!("{} of 3", st.onb_step + 1);
        push_t(texts, pad_x + cw - 80, cy + 6, 80, 22, step_label, p.text_tertiary, Align::Right, 1);

        let draw_row = |canvas: &mut Canvas, hits: &mut Vec<HitRect>, texts: &mut Vec<Txt>,
                        y: i32, title: &str, sub: &str, anim: &ToggleAnim, on: bool, id: HitId| {
            canvas.fill_squircle(pad_x, y, cw, 62, 10.0, p.card, Some((p.border, 1.0)));
            push_t(texts, pad_x + 18, y + 11, cw - 130, 20, title.into(), p.text, Align::Left, 2);
            push_t(texts, pad_x + 18, y + 32, cw - 130, 18, sub.into(), p.text_secondary, Align::Left, 3);
            draw_toggle_labeled(canvas, texts, pad_x + cw - 18, y + 20, anim, on, p);
            hits.push(HitRect { x: pad_x + cw - 104, y, w: 96, h: 62, id });
        };

        match st.onb_step {
            0 => {
                push_t(texts, pad_x, cy, cw - 90, 36, "Welcome to hasp".into(), p.text, Align::Left, 6);
                cy += 40;
                push_t(texts, pad_x, cy, cw, 22, "Quick desktop tools for rustyfiles. Here is what's new in v0.7.0.".into(), p.text_secondary, Align::Left, 1);
                cy += 34;

                // Colorful 5-card tool preview showcase right on page 1!
                let gap = 10;
                let tw = (cw - gap * 4) / 5;
                let th = 108;
                let examples = [
                    (IconKind::Picker, "Color Picker", "Hex, RGB, HSL", Rgb::new(0, 200, 255), Rgb::new(102, 240, 255)),
                    (IconKind::Ruler, "Ruler", "Size & spacing", Rgb::new(15, 209, 158), Rgb::new(91, 240, 200)),
                    (IconKind::Zoom, "Screen Zoom", "Smooth zoom", Rgb::new(107, 123, 255), Rgb::new(166, 153, 255)),
                    (IconKind::Pin, "Element Pin", "Notes & uimap", Rgb::new(255, 159, 46), Rgb::new(255, 209, 102)),
                    (IconKind::Launcher, "Launcher", "Installed apps", Rgb::new(255, 92, 138), Rgb::new(255, 154, 184)),
                ];
                for (i, (ic, title, sub, top_c, bot_c)) in examples.iter().enumerate() {
                    let ex = pad_x + i as i32 * (tw + gap);
                    let card_tint = blend_over_rgb(p.card, *top_c, if p.is_dark { 0.08 } else { 0.10 });
                    let border_tint = blend_over_rgb(p.border, *top_c, 0.35);
                    st.canvas.fill_squircle(ex, cy, tw, th, 11.0, card_tint, Some((border_tint, 1.0)));
                    st.canvas.draw_hasp_badge(ex + 12, cy + 14, 34, *ic, *top_c, *bot_c);
                    push_t(texts, ex + 12, cy + 58, tw - 24, 20, (*title).into(), p.text, Align::Left, 2);
                    push_t(texts, ex + 12, cy + 79, tw - 24, 16, (*sub).into(), p.text_secondary, Align::Left, 3);
                }
                cy += th + 16;

                // Patch notes card
                st.canvas.fill_squircle(pad_x, cy, cw, 118, 12.0, p.card, Some((p.border, 1.0)));
                push_t(texts, pad_x + 18, cy + 14, cw - 36, 20, "What's new in v0.7.0".into(), p.accent, Align::Left, 2);
                push_t(texts, pad_x + 18, cy + 40, cw - 36, 20, "Rebranded to hasp with a cleaner 3+2 Tools Hub, sharper icons, and plain descriptions".into(), p.text_secondary, Align::Left, 3);
                push_t(texts, pad_x + 18, cy + 62, cw - 36, 20, "Added Element Pin: pick UI controls, save crops, and copy AI-readable uimap/1 code".into(), p.text_secondary, Align::Left, 3);
                push_t(texts, pad_x + 18, cy + 84, cw - 36, 20, "Async UIA detection, 5-ray button snapping, and physics white CancelBubble".into(), p.text_secondary, Align::Left, 3);
                cy += 132;

                draw_row(&mut st.canvas, &mut st.hits, texts, cy, "Start with Windows", "Keep your tools ready quietly in the tray", &st.toggle_auto, st.snap.autostart_on, HitId::ToggleAutostart);
            }
            1 => {
                push_t(texts, pad_x, cy, cw - 90, 36, "What it looks like".into(), p.text, Align::Left, 6);
                cy += 42;
                push_t(texts, pad_x, cy, cw, 22, "Follows rustyfiles automatically, or pick your own look below.".into(), p.text_secondary, Align::Left, 1);
                cy += 34;
                cy = draw_style_gallery(st, texts, pad_x, cy, cw, p);
                draw_row(&mut st.canvas, &mut st.hits, texts, cy, "Material", "Same as in Rusty Files (Mica, Acrylic, Glass or Solid)", &st.toggle_mat, st.snap.config.follow_material, HitId::ToggleFollowMaterial);
                cy += 72;
                draw_row(&mut st.canvas, &mut st.hits, texts, cy, "Accent", "Same as in Rusty Files", &st.toggle_acc, st.snap.config.follow_accent, HitId::ToggleFollowAccent);
                cy += 72;
                draw_row(&mut st.canvas, &mut st.hits, texts, cy, "Font", "Same as in Rusty Files", &st.toggle_font, st.snap.config.follow_font, HitId::ToggleFollowFont);
            }
            _ => {
                push_t(texts, pad_x, cy, cw - 90, 36, "Choose your shortcuts".into(), p.text, Align::Left, 6);
                cy += 42;
                push_t(texts, pad_x, cy, cw, 22, "Toggle off any shortcut you don't want. Launch tools from hasp anytime.".into(), p.text_secondary, Align::Left, 1);
                cy += 34;
                draw_row(&mut st.canvas, &mut st.hits, texts, cy, "Color Picker", &format!("Shortcut: {}", st.snap.config.hotkey_pick), &st.toggle_hk_pick, st.snap.config.enable_pick_hotkey, HitId::ToggleHkPick);
                cy += 68;
                draw_row(&mut st.canvas, &mut st.hits, texts, cy, "Ruler", &format!("Shortcut: {}", st.snap.config.hotkey_ruler), &st.toggle_hk_ruler, st.snap.config.enable_ruler_hotkey, HitId::ToggleHkRuler);
                cy += 68;
                draw_row(&mut st.canvas, &mut st.hits, texts, cy, "Screen Zoom", &format!("Shortcut: {}", st.snap.config.hotkey_zoom), &st.toggle_hk_zoom, st.snap.config.enable_zoom_hotkey, HitId::ToggleHkZoom);
                cy += 68;
                draw_row(&mut st.canvas, &mut st.hits, texts, cy, "Element Pin", &format!("Shortcut: {}", st.snap.config.hotkey_pin), &st.toggle_hk_pin, st.snap.config.enable_pin_hotkey, HitId::ToggleHkPin);
                cy += 68;
                draw_row(&mut st.canvas, &mut st.hits, texts, cy, "App Launcher", &format!("Shortcut: {}", st.snap.config.hotkey_launch), &st.toggle_hk_launch, st.snap.config.enable_launch_hotkey, HitId::ToggleHkLaunch);
            }
        }

        // Bottom wizard bar
        let bar_y = h - 62;
        st.canvas.fill_rect_alpha(0, bar_y, w, 1, p.divider, 0.85);
        st.canvas.set_rect_rgba(0, bar_y + 1, w, 61, p.sidebar, if uses_glass { p.sidebar_alpha.max(120) } else { 255 });

        if st.onb_step > 0 {
            let is_h = st.hover == Some(HitId::OnbBack);
            st.canvas.fill_squircle(24, bar_y + 14, 88, 34, 8.0, if is_h { p.hover } else { p.card }, Some((p.border, 1.0)));
            push_t(texts, 24, bar_y + 14, 88, 34, "Back".into(), p.text, Align::Center, 2);
            st.hits.push(HitRect { x: 24, y: bar_y + 14, w: 88, h: 34, id: HitId::OnbBack });
        }
        let next_lbl = if st.onb_step >= 2 { "Open Tools" } else { "Next" };
        let nw = if st.onb_step >= 2 { 116 } else { 88 };
        let nx = w - 24 - nw;
        let is_h = st.hover == Some(HitId::OnbNext);
        let fill = if is_h { blend_over_rgb(p.accent, p.content, 0.14) } else { p.accent };
        st.canvas.fill_squircle(nx, bar_y + 14, nw, 34, 8.0, fill, Some((p.accent, 1.0)));
        push_t(texts, nx, bar_y + 14, nw, 34, next_lbl.into(), p.accent_text, Align::Center, 2);
        st.hits.push(HitRect { x: nx, y: bar_y + 14, w: nw, h: 34, id: HitId::OnbNext });
    }

    fn render(st: &mut State) {
        let mut rc = RECT::default();
        unsafe { let _ = GetClientRect(st.hwnd, &mut rc); }
        let w = (rc.right - rc.left).max(1);
        let h = (rc.bottom - rc.top).max(1);
        st.canvas.resize_if_needed(w, h);
        st.hits.clear();

        let p = st.snap.palette.clone();
        let uses_glass = p.uses_backdrop();
        let glass_fx = st.snap.config.glass_fx;
        let mut texts: Vec<Txt> = Vec::new();
        let mut icon_draws: Vec<(i32, i32, String)> = Vec::new();

        if st.onboarding {
            render_onboarding(st, w, h, &mut texts, &p);
            st.dib.ensure(w, h);
            st.dib.copy_from_slice(st.canvas.pixels());
            if uses_glass {
                for t in texts {
                    let f = match t.kind { 0 | 6 => st.fonts.title, 2 => st.fonts.body_med, 3 => st.fonts.small, 4 => st.fonts.mono, 5 => st.fonts.mono_lg, _ => st.fonts.body };
                    draw_text_glass(st.dib.bits, w, h, &mut st.mask_dib, f, &t.s, t.x, t.y, t.w, t.h, t.col, t.align);
                }
            } else {
                for t in texts {
                    let f = match t.kind { 0 | 6 => st.fonts.title, 2 => st.fonts.body_med, 3 => st.fonts.small, 4 => st.fonts.mono, 5 => st.fonts.mono_lg, _ => st.fonts.body };
                    draw_text(st.dib.hdc, f, &t.s, t.x, t.y, t.w, t.h, t.col, t.align);
                }
                fix_alpha_opaque(st.dib.bits, w, h);
            }
            return;
        }

        // Translucent sidebar + content zones
        st.canvas.clear_rgba(p.window, if uses_glass { p.window_alpha } else { 255 });
        st.canvas.set_rect_rgba(0, 0, SB_W, h, p.sidebar, if uses_glass { p.sidebar_alpha } else { 255 });
        st.canvas.set_rect_rgba(SB_W, 0, w - SB_W, h, p.content, if uses_glass { p.content_alpha } else { 255 });
        st.canvas.fill_rect_alpha(SB_W, 0, 1, h, p.divider, 0.75);
        st.canvas.stroke_squircle(0, 0, w, h, 10.0, 1.0, p.border, 0.85);

        // Sidebar brand icon + title & Tools-FIRST groups!
        push_t(&mut texts, 48, 18, SB_W - 64, 30, "hasp".into(), p.text, Align::Left, 0);
        push_t(&mut texts, 20, 68, SB_W - 36, 18, "Tools".into(), p.text_tertiary, Align::Left, 3);
        push_t(&mut texts, 20, 90 + 36 * 6 + 10, SB_W - 36, 18, "Settings".into(), p.text_tertiary, Align::Left, 3);

        // Active indicator pill + 3px left accent bar
        let pill_y = st.pill_y.round() as i32;
        let active_fill = if p.is_dark { blend_over_rgb(p.card, Rgb::WHITE, 0.06) } else { p.card };
        st.canvas.fill_squircle(10, pill_y, SB_W - 20, 32, 8.0, active_fill, Some((p.border, 0.9)));
        st.canvas.fill_squircle(11, pill_y + 7, 3, 18, 1.5, p.accent, None);

        let draw_nav = |st: &mut State, texts: &mut Vec<Txt>, t: Tab| {
            let y = nav_row_y(t, h);
            let active = st.tab == t;
            if st.hover == Some(HitId::Tab(t)) && !active {
                st.canvas.fill_squircle_alpha(10, y, SB_W - 20, 32, 8.0, p.hover, 0.8, None);
            }
            let ic = match t {
                Tab::Tools => IconKind::Tools,
                Tab::Picker => IconKind::Picker,
                Tab::Ruler => IconKind::Ruler,
                Tab::Zoom => IconKind::Zoom,
                Tab::Pin => IconKind::Pin,
                Tab::Shortcuts => IconKind::Launcher,
                Tab::General => IconKind::Settings,
                Tab::Appearance => IconKind::Palette,
                Tab::History => IconKind::History,
                Tab::About => IconKind::Info,
            };
            let fg = if active { p.text } else { p.text_secondary };
            let badge_cols = match t {
                Tab::Picker => Some((Rgb::new(0, 200, 255), Rgb::new(102, 240, 255))),
                Tab::Ruler => Some((Rgb::new(15, 209, 158), Rgb::new(91, 240, 200))),
                Tab::Zoom => Some((Rgb::new(107, 123, 255), Rgb::new(166, 153, 255))),
                Tab::Pin => Some((Rgb::new(255, 159, 46), Rgb::new(255, 209, 102))),
                Tab::Shortcuts => Some((Rgb::new(255, 92, 138), Rgb::new(255, 154, 184))),
                _ => None,
            };
            if let Some((tc, bc)) = badge_cols {
                st.canvas.draw_hasp_badge(19, y + 7, 18, ic, tc, bc);
            } else {
                st.canvas.draw_icon(ic, 28.0, y as f32 + 16.0, 14.0, fg, 1.0);
            }
            push_t(texts, 46, y, SB_W - 60, 32, t.label().into(), fg, Align::Left, if active { 2 } else { 1 });
            st.hits.push(HitRect { x: 10, y, w: SB_W - 20, h: 32, id: HitId::Tab(t) });
        };

        for t in Tab::GROUP_TOOLS { draw_nav(st, &mut texts, t); }
        for t in Tab::GROUP_SETTINGS { draw_nav(st, &mut texts, t); }
        st.canvas.fill_rect_alpha(16, h - 62, SB_W - 32, 1, p.divider, 0.8);
        draw_nav(st, &mut texts, Tab::About);

        // Window controls
        let close_x = w - 40;
        let min_x = w - 76;
        if st.hover == Some(HitId::WinClose) { st.canvas.fill_squircle(close_x, 10, 28, 28, 7.0, p.danger, None); }
        st.canvas.draw_icon(IconKind::Close, close_x as f32 + 14.0, 24.0, 10.5, if st.hover == Some(HitId::WinClose) { Rgb::WHITE } else { p.text_secondary }, 1.0);
        st.hits.push(HitRect { x: close_x, y: 10, w: 28, h: 28, id: HitId::WinClose });

        if st.hover == Some(HitId::WinMin) { st.canvas.fill_squircle(min_x, 10, 28, 28, 7.0, p.hover, None); }
        st.canvas.draw_icon(IconKind::Minimize, min_x as f32 + 14.0, 24.0, 10.5, p.text_secondary, 1.0);
        st.hits.push(HitRect { x: min_x, y: 10, w: 28, h: 28, id: HitId::WinMin });

        let cx = SB_W + PAD;
        let cw = w - SB_W - PAD * 2;
        let mut cy = 38;
        push_t(&mut texts, cx, cy, cw - 80, 36, st.tab.label().into(), p.text, Align::Left, 6);
        cy += 50;

        let card = p.card;
        let card_in = p.card_alt;

        let draw_btn = |canvas: &mut Canvas, hits: &mut Vec<HitRect>, texts: &mut Vec<Txt>,
                        x: i32, y: i32, bw: i32, bh: i32, label: &str, primary: bool, id: HitId,
                        hover: &Option<HitId>, p: &Palette| {
            let is_h = hover.as_ref() == Some(&id);
            let fill = if primary { if is_h { blend_over_rgb(p.accent, p.content, 0.14) } else { p.accent } } else if is_h { p.hover } else { card_in };
            canvas.fill_squircle(x, y, bw, bh, 8.0, fill, Some((if primary { p.accent } else { p.border }, 1.0)));
            hits.push(HitRect { x, y, w: bw, h: bh, id });
            push_t(texts, x, y, bw, bh, label.to_string(), if primary { p.accent_text } else { p.text }, Align::Center, 2);
        };

        let draw_row_toggle = |canvas: &mut Canvas, hits: &mut Vec<HitRect>, texts: &mut Vec<Txt>,
                               y: i32, h_row: i32, title: &str, sub: Option<&str>, anim: &ToggleAnim, on: bool, id: HitId, p: &Palette| {
            canvas.fill_squircle(cx, y, cw, h_row, 10.0, card, Some((p.border, 1.0)));
            if glass_fx { apply_glass_sheen(canvas, cx, y, cw, 24, p.is_dark, 0.22); }
            if let Some(sub_s) = sub {
                push_t(texts, cx + 18, y + 11, cw - 130, 20, title.into(), p.text, Align::Left, 2);
                push_t(texts, cx + 18, y + 32, cw - 130, 18, sub_s.into(), p.text_secondary, Align::Left, 3);
            } else {
                push_t(texts, cx + 18, y, cw - 130, h_row, title.into(), p.text, Align::Left, 2);
            }
            draw_toggle_labeled(canvas, texts, cx + cw - 18, y + (h_row - 22) / 2, anim, on, p);
            hits.push(HitRect { x: cx + cw - 104, y, w: 96, h: h_row, id });
        };

        let draw_hk_card = |canvas: &mut Canvas, hits: &mut Vec<HitRect>, texts: &mut Vec<Txt>,
                            y: i32, title: &str, subtitle: &str, chord: &str, enabled: bool, toggle_anim: &ToggleAnim, toggle_id: HitId,
                            err: &Option<String>, rec: bool, id: HitId, presets: &[(&str, HitId)], beam: &BorderBeam,
                            hover: &Option<HitId>, p: &Palette| {
            let ch = 102;
            canvas.fill_squircle(cx, y, cw, ch, 10.0, card, Some((p.border, 1.0)));
            if glass_fx { apply_glass_sheen(canvas, cx, y, cw, 26, p.is_dark, 0.24); }
            push_t(texts, cx + 18, y + 14, cw - 150, 20, title.into(), p.text, Align::Left, 2);
            let sub = if !enabled { "Shortcut disabled (launch from Tools anytime)".to_string() } else if let Some(e) = err { format!("Conflict: {e}") } else { subtitle.to_string() };
            push_t(texts, cx + 18, y + 35, cw - 142, 16, sub, if enabled && err.is_some() { p.danger } else { p.text_secondary }, Align::Left, 3);

            // Enable/Disable toggle in top-right!
            draw_toggle_labeled(canvas, texts, cx + cw - 18, y + 16, toggle_anim, enabled, p);
            hits.push(HitRect { x: cx + cw - 100, y: y + 8, w: 90, h: 36, id: toggle_id });

            // Recorder button along bottom right
            let rw = 152;
            let rx = cx + cw - rw - 16;
            let ry = y + 58;
            let rh = 30;
            let rfill = if !enabled { p.card } else if rec { blend_over_rgb(card_in, p.accent, 0.16) } else if hover.as_ref() == Some(&id) { p.hover } else { card_in };
            let rbc = if rec { p.accent } else if enabled && err.is_some() { p.danger } else { p.border };
            canvas.fill_squircle(rx, ry, rw, rh, 7.0, rfill, Some((rbc, 1.0)));
            if rec { canvas.stroke_squircle_beam(rx, ry, rw, rh, 7.0, beam.normalized(), p.accent, 0.9); }
            let rlbl = if !enabled { "Off" } else if rec { "Press keys… (Esc)" } else { chord };
            push_t(texts, rx, ry, rw, rh, rlbl.into(), if !enabled { p.text_tertiary } else if err.is_some() && !rec { p.danger } else { p.text }, Align::Center, if rec || !enabled { 3 } else { 4 });
            if enabled { hits.push(HitRect { x: rx, y: ry, w: rw, h: rh, id }); }

            push_t(texts, cx + 18, y + 63, 72, 22, "Quick set:".into(), p.text_tertiary, Align::Left, 3);
            let mut px = cx + 88;
            for (lbl, pid) in presets {
                let pw = (lbl.len() as i32 * 7 + 16).max(54);
                let active = enabled && chord.eq_ignore_ascii_case(lbl);
                let is_h = hover.as_ref() == Some(pid);
                canvas.fill_squircle(px, y + 61, pw, 24, 6.0, if active { p.accent } else if is_h { p.hover } else { card_in }, Some((if active { p.accent } else { p.border }, 1.0)));
                push_t(texts, px, y + 61, pw, 24, (*lbl).into(), if active { p.accent_text } else if enabled { p.text_secondary } else { p.text_tertiary }, Align::Center, 3);
                hits.push(HitRect { x: px, y: y + 61, w: pw, h: 24, id: pid.clone() });
                px += pw + 8;
            }
        };

        match st.tab {
            Tab::Tools => {
                let gap = 14;
                // Row 1: 3 equal cards (Color Picker, Ruler, Screen Zoom)
                let bw3 = (cw - gap * 2) / 3;
                let bh = 212;
                let row1 = [
                    (0, IconKind::Picker, "Color Picker", "Pick any color on screen", "and copy hex, RGB, or HSL.", &st.snap.config.hotkey_pick, st.snap.config.enable_pick_hotkey, "Pick Color", HitId::BtnPickNow, Rgb::new(0, 200, 255), Rgb::new(102, 240, 255)),
                    (1, IconKind::Ruler, "Ruler", "Measure distances or check", "the size of any control.", &st.snap.config.hotkey_ruler, st.snap.config.enable_ruler_hotkey, "Open Ruler", HitId::BtnRulerNow, Rgb::new(15, 209, 158), Rgb::new(91, 240, 200)),
                    (2, IconKind::Zoom, "Screen Zoom", "Smoothly zoom the whole", "screen to check fine details.", &st.snap.config.hotkey_zoom, st.snap.config.enable_zoom_hotkey, "Zoom Screen", HitId::BtnZoomPreview, Rgb::new(107, 123, 255), Rgb::new(166, 153, 255)),
                ];
                for (col, ic, title, desc1, desc2, hk, hk_on, btn_lbl, btn_id, top_c, bot_c) in row1 {
                    let bx = cx + col * (bw3 + gap);
                    let by = cy;
                    st.canvas.fill_squircle(bx, by, bw3, bh, 12.0, card, Some((p.border, 1.0)));
                    if glass_fx { apply_glass_sheen(&mut st.canvas, bx, by, bw3, 36, p.is_dark, 0.25); }
                    st.canvas.draw_hasp_badge(bx + 18, by + 18, 38, ic, top_c, bot_c);
                    let badge = if hk_on { hk.as_str() } else { "Off" };
                    let badge_w = (badge.len() as i32 * 7 + 14).max(42);
                    st.canvas.fill_squircle(bx + bw3 - 18 - badge_w, by + 25, badge_w, 24, 6.0, card_in, Some((p.border, 1.0)));
                    push_t(&mut texts, bx + bw3 - 18 - badge_w, by + 25, badge_w, 24, badge.into(), if hk_on { p.text_secondary } else { p.text_tertiary }, Align::Center, 3);
                    push_t(&mut texts, bx + 18, by + 72, bw3 - 36, 22, title.into(), p.text, Align::Left, 2);
                    push_t(&mut texts, bx + 18, by + 100, bw3 - 36, 18, desc1.into(), p.text_secondary, Align::Left, 3);
                    push_t(&mut texts, bx + 18, by + 119, bw3 - 36, 18, desc2.into(), p.text_secondary, Align::Left, 3);
                    draw_btn(&mut st.canvas, &mut st.hits, &mut texts, bx + 18, by + bh - 48, bw3 - 36, 32, btn_lbl, true, btn_id, &st.hover, &p);
                }

                // Row 2: 2 equal cards (Element Pin, App Launcher)
                let bw2 = (cw - gap) / 2;
                let ry2 = cy + bh + gap;
                let row2 = [
                    (0, IconKind::Pin, "Element Pin", "Select buttons or areas on screen to copy", "structured notes, colors, and layout.", &st.snap.config.hotkey_pin, st.snap.config.enable_pin_hotkey, "Pick Elements", HitId::BtnPinNow, Rgb::new(255, 159, 46), Rgb::new(255, 209, 102)),
                    (1, IconKind::Launcher, "App Launcher", "Search and open your installed apps and", "folders with a single shortcut.", &st.snap.config.hotkey_launch, st.snap.config.enable_launch_hotkey, "Open Launcher", HitId::BtnLaunchPalette, Rgb::new(255, 92, 138), Rgb::new(255, 154, 184)),
                ];
                for (col, ic, title, desc1, desc2, hk, hk_on, btn_lbl, btn_id, top_c, bot_c) in row2 {
                    let bx = cx + col * (bw2 + gap);
                    st.canvas.fill_squircle(bx, ry2, bw2, bh, 12.0, card, Some((p.border, 1.0)));
                    if glass_fx { apply_glass_sheen(&mut st.canvas, bx, ry2, bw2, 36, p.is_dark, 0.25); }
                    st.canvas.draw_hasp_badge(bx + 18, ry2 + 18, 38, ic, top_c, bot_c);
                    let badge = if hk_on { hk.as_str() } else { "Off" };
                    let badge_w = (badge.len() as i32 * 7 + 14).max(42);
                    st.canvas.fill_squircle(bx + bw2 - 18 - badge_w, ry2 + 25, badge_w, 24, 6.0, card_in, Some((p.border, 1.0)));
                    push_t(&mut texts, bx + bw2 - 18 - badge_w, ry2 + 25, badge_w, 24, badge.into(), if hk_on { p.text_secondary } else { p.text_tertiary }, Align::Center, 3);
                    push_t(&mut texts, bx + 18, ry2 + 72, bw2 - 36, 22, title.into(), p.text, Align::Left, 2);
                    push_t(&mut texts, bx + 18, ry2 + 100, bw2 - 36, 18, desc1.into(), p.text_secondary, Align::Left, 3);
                    push_t(&mut texts, bx + 18, ry2 + 119, bw2 - 36, 18, desc2.into(), p.text_secondary, Align::Left, 3);
                    draw_btn(&mut st.canvas, &mut st.hits, &mut texts, bx + 18, ry2 + bh - 48, bw2 - 36, 32, btn_lbl, true, btn_id, &st.hover, &p);
                }
            }
            Tab::Picker => {
                draw_hk_card(
                    &mut st.canvas, &mut st.hits, &mut texts, cy,
                    "Color Picker Shortcut", "Wheel zooms live · Tab cycles format · Click copies exact pixel",
                    &st.snap.config.hotkey_pick, st.snap.config.enable_pick_hotkey, &st.toggle_hk_pick, HitId::ToggleHkPick,
                    &st.snap.hk_pick_err, st.recording == Some(RecordingTarget::Pick), HitId::RecPick,
                    &[("Alt+Q", HitId::PresetPick("Alt+Q".into())), ("Ctrl+Shift+C", HitId::PresetPick("Ctrl+Shift+C".into())), ("F9", HitId::PresetPick("F9".into()))],
                    &st.beam, &st.hover, &p,
                );
                cy += 116;
                let fh = 150;
                st.canvas.fill_squircle(cx, cy, cw, fh, 10.0, card, Some((p.border, 1.0)));
                push_t(&mut texts, cx + 18, cy + 12, cw - 36, 20, "Default Copy Format".into(), p.text, Align::Left, 2);
                let active_fmt = st.snap.config.parsed_format();
                let sample = st.snap.history.parsed().first().copied().unwrap_or(p.accent);
                push_t(&mut texts, cx + 18, cy + 33, cw - 36, 16, format!("Preview: {}", active_fmt.format(sample)), p.text_secondary, Align::Left, 4);
                let gap = 8;
                let pw = (cw - 36 - gap * 3) / 4;
                for (i, fmt) in ColorFormat::ALL.iter().enumerate() {
                    let px = cx + 18 + (i as i32 % 4) * (pw + gap);
                    let py = cy + 60 + (i as i32 / 4) * 42;
                    let sel = *fmt == active_fmt;
                    let id = HitId::FmtPill(*fmt);
                    st.canvas.fill_squircle(px, py, pw, 34, 8.0, if sel { p.accent } else if st.hover.as_ref() == Some(&id) { p.hover } else { card_in }, Some((if sel { p.accent } else { p.border }, 1.0)));
                    st.hits.push(HitRect { x: px, y: py, w: pw, h: 34, id });
                    push_t(&mut texts, px, py, pw, 34, fmt.label().into(), if sel { p.accent_text } else { p.text }, Align::Center, 2);
                }
                cy += fh + 14;
                st.canvas.fill_squircle(cx, cy, cw, 64, 10.0, card, Some((p.border, 1.0)));
                push_t(&mut texts, cx + 18, cy + 12, cw - 190, 20, "Loupe Magnification".into(), p.text, Align::Left, 2);
                push_t(&mut texts, cx + 18, cy + 33, cw - 190, 16, "Scroll wheel adjusts live while picking · Arrows nudge 1px".into(), p.text_secondary, Align::Left, 3);
                draw_btn(&mut st.canvas, &mut st.hits, &mut texts, cx + cw - 134, cy + 16, 32, 32, "-", false, HitId::ZoomMinus, &st.hover, &p);
                push_t(&mut texts, cx + cw - 98, cy + 16, 50, 32, format!("{}×", st.zoom_anim.value.round() as i32), p.text, Align::Center, 2);
                draw_btn(&mut st.canvas, &mut st.hits, &mut texts, cx + cw - 46, cy + 16, 32, 32, "+", false, HitId::ZoomPlus, &st.hover, &p);
                cy += 80;
                draw_btn(&mut st.canvas, &mut st.hits, &mut texts, cx, cy, 174, 38, "Pick Color Now", true, HitId::BtnPickNow, &st.hover, &p);
            }
            Tab::Ruler => {
                draw_hk_card(
                    &mut st.canvas, &mut st.hits, &mut texts, cy,
                    "Ruler & Component Wrap Shortcut", "Drag point-to-point · quick click copies wrapped element · Ctrl freestyle",
                    &st.snap.config.hotkey_ruler, st.snap.config.enable_ruler_hotkey, &st.toggle_hk_ruler, HitId::ToggleHkRuler,
                    &st.snap.hk_ruler_err, st.recording == Some(RecordingTarget::Ruler), HitId::RecRuler,
                    &[("Alt+W", HitId::PresetRuler("Alt+W".into())), ("Ctrl+Shift+R", HitId::PresetRuler("Ctrl+Shift+R".into())), ("F10", HitId::PresetRuler("F10".into()))],
                    &st.beam, &st.hover, &p,
                );
                cy += 116;
                st.canvas.fill_squircle(cx, cy, cw, 108, 10.0, card, Some((p.border, 1.0)));
                push_t(&mut texts, cx + 18, cy + 12, cw - 36, 20, "Default Unit".into(), p.text, Align::Left, 2);
                push_t(&mut texts, cx + 18, cy + 33, cw - 36, 16, "Press U inside the ruler to cycle px → dip → in → cm → rem".into(), p.text_secondary, Align::Left, 3);
                let active_u = st.snap.config.parsed_unit();
                let gap = 8;
                let pw = (cw - 36 - gap * 3) / 4;
                for (i, u) in Unit::ALL.iter().enumerate() {
                    let px = cx + 18 + i as i32 * (pw + gap);
                    let sel = *u == active_u;
                    let id = HitId::UnitPill(*u);
                    st.canvas.fill_squircle(px, cy + 58, pw, 34, 8.0, if sel { p.accent } else if st.hover.as_ref() == Some(&id) { p.hover } else { card_in }, Some((if sel { p.accent } else { p.border }, 1.0)));
                    st.hits.push(HitRect { x: px, y: cy + 58, w: pw, h: 34, id });
                    push_t(&mut texts, px, cy + 58, pw, 34, u.label().to_uppercase(), if sel { p.accent_text } else { p.text }, Align::Center, 2);
                }
                cy += 122;
                draw_row_toggle(&mut st.canvas, &mut st.hits, &mut texts, cy, 62, "45° Angle Snap", Some("Hold Ctrl for Freestyle (zero lag, no snap) · Shift locks H/V"), &st.toggle_snap, st.snap.config.ruler_angle_snap, HitId::ToggleAngleSnap, &p);
                cy += 74;
                draw_btn(&mut st.canvas, &mut st.hits, &mut texts, cx, cy, 184, 38, "Open Ruler Now", true, HitId::BtnRulerNow, &st.hover, &p);
            }
            Tab::Zoom => {
                draw_hk_card(
                    &mut st.canvas, &mut st.hits, &mut texts, cy,
                    "Whole-Screen Smooth Zoom", "Bilinear smooth magnification with zero wiggle or striping",
                    &st.snap.config.hotkey_zoom, st.snap.config.enable_zoom_hotkey, &st.toggle_hk_zoom, HitId::ToggleHkZoom,
                    &st.snap.hk_zoom_err, st.recording == Some(RecordingTarget::Zoom), HitId::RecZoom,
                    &[("Alt+E", HitId::PresetZoom("Alt+E".into())), ("Ctrl+Shift+Z", HitId::PresetZoom("Ctrl+Shift+Z".into())), ("F8", HitId::PresetZoom("F8".into()))],
                    &st.beam, &st.hover, &p,
                );
                cy += 116;
                st.canvas.fill_squircle(cx, cy, cw, 68, 10.0, card, Some((p.border, 1.0)));
                push_t(&mut texts, cx + 18, cy + 13, cw - 190, 20, "Default Zoom Level".into(), p.text, Align::Left, 2);
                push_t(&mut texts, cx + 18, cy + 34, cw - 190, 16, "Scroll wheel or +/- zooms live · Press G for Smooth vs Pixels".into(), p.text_secondary, Align::Left, 3);
                draw_btn(&mut st.canvas, &mut st.hits, &mut texts, cx + cw - 134, cy + 18, 32, 32, "-", false, HitId::HzMinus, &st.hover, &p);
                push_t(&mut texts, cx + cw - 98, cy + 18, 50, 32, format!("{}×", st.hz_anim.value.round() as i32), p.text, Align::Center, 2);
                draw_btn(&mut st.canvas, &mut st.hits, &mut texts, cx + cw - 46, cy + 18, 32, 32, "+", false, HitId::HzPlus, &st.hover, &p);
                cy += 82;
                st.canvas.fill_squircle(cx, cy, cw, 104, 10.0, card, Some((p.border, 1.0)));
                push_t(&mut texts, cx + 18, cy + 12, cw - 36, 20, "Shortcut Mode".into(), p.text, Align::Left, 2);
                push_t(&mut texts, cx + 18, cy + 33, cw - 36, 16, "Choose whether to hold the shortcut or press once to toggle zoom".into(), p.text_secondary, Align::Left, 3);
                let is_toggle = st.snap.config.is_zoom_toggle();
                let gap = 10;
                let pw = (cw - 36 - gap) / 2;
                for (i, (tog, lbl)) in [(false, "Hold to Zoom"), (true, "Toggle On / Off")].iter().enumerate() {
                    let px = cx + 18 + i as i32 * (pw + gap);
                    let sel = *tog == is_toggle;
                    let id = HitId::ZoomModePill(*tog);
                    st.canvas.fill_squircle(px, cy + 56, pw, 34, 8.0, if sel { p.accent } else if st.hover.as_ref() == Some(&id) { p.hover } else { card_in }, Some((if sel { p.accent } else { p.border }, 1.0)));
                    st.hits.push(HitRect { x: px, y: cy + 56, w: pw, h: 34, id });
                    push_t(&mut texts, px, cy + 56, pw, 34, (*lbl).into(), if sel { p.accent_text } else { p.text }, Align::Center, 2);
                }
                cy += 118;
                draw_row_toggle(&mut st.canvas, &mut st.hits, &mut texts, cy, 62, "Remember Last Zoom", Some("Saves the zoom scale you adjusted live while zooming"), &st.toggle_grid, st.snap.config.hyperzoom_grid, HitId::ToggleHzGrid, &p);
                cy += 80;
                draw_btn(&mut st.canvas, &mut st.hits, &mut texts, cx, cy, 184, 38, "Zoom Screen Now", true, HitId::BtnZoomPreview, &st.hover, &p);
            }
            Tab::Pin => {
                use crate::pin_core::PinDensity;
                draw_hk_card(
                    &mut st.canvas, &mut st.hits, &mut texts, cy,
                    "Element Pin Shortcut", "Select buttons or areas on screen to copy notes, colors, and layout",
                    &st.snap.config.hotkey_pin, st.snap.config.enable_pin_hotkey, &st.toggle_hk_pin, HitId::ToggleHkPin,
                    &st.snap.hk_pin_err, st.recording == Some(RecordingTarget::Pin), HitId::RecPin,
                    &[("Alt+X", HitId::PresetPin("Alt+X".into())), ("Ctrl+Shift+X", HitId::PresetPin("Ctrl+Shift+X".into())), ("F10", HitId::PresetPin("F10".into()))],
                    &st.beam, &st.hover, &p,
                );
                cy += 116;
                st.canvas.fill_squircle(cx, cy, cw, 108, 10.0, card, Some((p.border, 1.0)));
                push_t(&mut texts, cx + 18, cy + 12, cw - 36, 20, "Prompt Density".into(), p.text, Align::Left, 2);
                push_t(&mut texts, cx + 18, cy + 33, cw - 36, 16, "Press Tab while picking to switch Lean or Style output".into(), p.text_secondary, Align::Left, 3);
                let active_d = st.snap.config.parsed_pin_density();
                let gap = 10;
                let pw = (cw - 36 - gap) / 2;
                for (i, (d, desc)) in [(PinDensity::Lean, "Lean (selector + note)"), (PinDensity::Style, "Style (+ bounds & stack)")].iter().enumerate() {
                    let px = cx + 18 + i as i32 * (pw + gap);
                    let sel = *d == active_d;
                    let id = HitId::PinDensityPill(*d);
                    st.canvas.fill_squircle(px, cy + 58, pw, 34, 8.0, if sel { p.accent } else if st.hover.as_ref() == Some(&id) { p.hover } else { card_in }, Some((if sel { p.accent } else { p.border }, 1.0)));
                    st.hits.push(HitRect { x: px, y: cy + 58, w: pw, h: 34, id });
                    push_t(&mut texts, px, cy + 58, pw, 34, (*desc).into(), if sel { p.accent_text } else { p.text }, Align::Center, 2);
                }
                cy += 122;
                draw_row_toggle(&mut st.canvas, &mut st.hits, &mut texts, cy, 62, "Save PNG Crops", Some("Saves tight element screenshots locally under pins\\"), &st.toggle_pin_crops, st.snap.config.pin_save_crops, HitId::TogglePinCrops, &p);
                cy += 76;
                st.canvas.fill_squircle(cx, cy, cw, 68, 10.0, card, Some((p.border, 1.0)));
                let cnt_lbl = match st.snap.pin_count {
                    0 => "Last Batch (empty)".to_string(),
                    1 => "Last Batch (1 pin saved)".to_string(),
                    n => format!("Last Batch ({n} pins saved)"),
                };
                push_t(&mut texts, cx + 18, cy + 13, cw - 320, 20, cnt_lbl, p.text, Align::Left, 2);
                push_t(&mut texts, cx + 18, cy + 34, cw - 320, 16, "Scroll walks parent tree · Shift+Click skips note".into(), p.text_secondary, Align::Left, 3);
                draw_btn(&mut st.canvas, &mut st.hits, &mut texts, cx + cw - 294, cy + 18, 104, 32, "Copy Again", false, HitId::BtnCopyPinBatch, &st.hover, &p);
                draw_btn(&mut st.canvas, &mut st.hits, &mut texts, cx + cw - 182, cy + 18, 92, 32, "Folder", false, HitId::BtnOpenPinsFolder, &st.hover, &p);
                draw_btn(&mut st.canvas, &mut st.hits, &mut texts, cx + cw - 82, cy + 18, 66, 32, "Clear", false, HitId::BtnClearPinBatch, &st.hover, &p);
                cy += 84;
                draw_btn(&mut st.canvas, &mut st.hits, &mut texts, cx, cy, 184, 38, "Pick Elements Now", true, HitId::BtnPinNow, &st.hover, &p);
            }
            Tab::Shortcuts => {
                draw_hk_card(
                    &mut st.canvas, &mut st.hits, &mut texts, cy,
                    "Quick Open Palette Shortcut", "Pick apps directly from your installed list, no File Explorer",
                    &st.snap.config.hotkey_launch, st.snap.config.enable_launch_hotkey, &st.toggle_hk_launch, HitId::ToggleHkLaunch,
                    &st.snap.hk_launch_err, st.recording == Some(RecordingTarget::Launch), HitId::RecLaunch,
                    &[("Alt+D", HitId::PresetLaunch("Alt+D".into())), ("Ctrl+Shift+L", HitId::PresetLaunch("Ctrl+Shift+L".into())), ("F7", HitId::PresetLaunch("F7".into()))],
                    &st.beam, &st.hover, &p,
                );
                cy += 116;
                push_t(&mut texts, cx, cy, 260, 32, format!("My Apps ({})", st.snap.entries.len()), p.text, Align::Left, 2);
                draw_btn(&mut st.canvas, &mut st.hits, &mut texts, cx + cw - 238, cy, 114, 32, "Open Palette", false, HitId::BtnLaunchPalette, &st.hover, &p);
                draw_btn(&mut st.canvas, &mut st.hits, &mut texts, cx + cw - 116, cy, 116, 32, if st.adding { "Done" } else { "+ Add App" }, !st.adding, HitId::BtnAddToggle, &st.hover, &p);
                let list_y = cy + 44;

                if st.adding {
                    // Built-in searchable Installed Apps Picker!
                    st.canvas.fill_squircle(cx, list_y, cw, h - list_y - 20, 12.0, card, Some((p.border, 1.0)));
                    let sw = cw - 122;
                    st.canvas.fill_squircle(cx + 12, list_y + 12, sw, 34, 8.0, card_in, Some((if st.app_search_focus { p.accent } else { p.border }, 1.0)));
                    st.canvas.draw_icon(IconKind::Search, cx as f32 + 28.0, list_y as f32 + 29.0, 13.0, p.text_secondary, 1.0);
                    st.hits.push(HitRect { x: cx + 12, y: list_y + 12, w: sw, h: 34, id: HitId::AppSearchBox });
                    push_t(&mut texts, cx + 44, list_y + 12, sw - 40, 34, if st.app_query.is_empty() { "Search installed apps…".into() } else { st.app_query.clone() }, if st.app_query.is_empty() { p.text_tertiary } else { p.text }, Align::Left, 1);
                    draw_btn(&mut st.canvas, &mut st.hits, &mut texts, cx + 20 + sw, list_y + 12, 90, 34, "Browse…", false, HitId::AddBrowse, &st.hover, &p);

                    let matches: Vec<DiscoveredApp> = filter_apps(&st.installed_apps, &st.app_query).into_iter().cloned().collect();
                    let row_h = 44;
                    let inner_y = list_y + 56;
                    let vis = ((h - inner_y - 26) / row_h).max(1) as usize;
                    let max_s = matches.len().saturating_sub(vis) as i32;
                    st.app_scroll = st.app_scroll.clamp(0, max_s);
                    for (idx, app) in matches.iter().skip(st.app_scroll as usize).take(vis).enumerate() {
                        let ry = inner_y + idx as i32 * row_h;
                        let id = HitId::PickInstalledApp(app.title.clone(), app.path.clone());
                        if st.hover.as_ref() == Some(&id) {
                            st.canvas.fill_squircle(cx + 10, ry, cw - 20, row_h - 4, 8.0, p.hover, None);
                        }
                        if st.icons.has_icon(&app.path) {
                            icon_draws.push((cx + 20, ry + 10, app.path.clone()));
                        } else {
                            st.canvas.draw_icon(IconKind::App, cx as f32 + 30.0, ry as f32 + 20.0, 14.0, p.text_secondary, 1.0);
                        }
                        push_t(&mut texts, cx + 50, ry, cw - 160, row_h - 4, app.title.clone(), p.text, Align::Left, 1);
                        push_t(&mut texts, cx + cw - 92, ry, 72, row_h - 4, "+ Add".into(), p.accent, Align::Right, 2);
                        st.hits.push(HitRect { x: cx + 10, y: ry, w: cw - 20, h: row_h - 4, id });
                    }
                } else if st.snap.entries.is_empty() {
                    st.canvas.fill_squircle(cx, list_y, cw, 150, 10.0, card, Some((p.border, 1.0)));
                    push_t(&mut texts, cx, list_y + 44, cw, 26, "No apps added yet".into(), p.text, Align::Center, 2);
                    push_t(&mut texts, cx, list_y + 74, cw, 22, "Click + Add App above to pick from your installed apps in one click.".into(), p.text_tertiary, Align::Center, 1);
                } else {
                    let row_h = 54;
                    let vis = ((h - list_y - 24) / row_h).max(1) as usize;
                    let max_s = st.snap.entries.len().saturating_sub(vis) as i32;
                    st.scroll_launcher = st.scroll_launcher.clamp(0, max_s);
                    let start = st.scroll_launcher as usize;
                    for (offset, entry) in st.snap.entries.iter().enumerate().skip(start).take(vis) {
                        let ry = list_y + (offset - start) as i32 * row_h;
                        st.canvas.fill_squircle(cx, ry, cw, row_h - 6, 10.0, card, Some((p.border, 1.0)));
                        st.canvas.fill_squircle(cx + 12, ry + 10, 28, 28, 7.0, card_in, Some((p.border, 1.0)));
                        if st.icons.has_icon(&entry.target) {
                            icon_draws.push((cx + 16, ry + 14, entry.target.clone()));
                        } else {
                            let ic = match entry.kind { LaunchKind::Folder => IconKind::Folder, _ => IconKind::App };
                            st.canvas.draw_icon(ic, cx as f32 + 26.0, ry as f32 + 24.0, 14.0, p.text_secondary, 1.0);
                        }
                        push_t(&mut texts, cx + 50, ry + 6, cw - 300, 19, entry.title.clone(), p.text, Align::Left, 2);
                        push_t(&mut texts, cx + 50, ry + 24, cw - 300, 16, entry.target.clone(), p.text_tertiary, Align::Left, 3);

                        let app_rec = st.recording == Some(RecordingTarget::App(offset));
                        let hk_txt = if app_rec { "Press keys…" } else { entry.hotkey.as_deref().filter(|s| !s.is_empty()).unwrap_or("Bind key") };
                        let hk_x = cx + cw - 238;
                        st.canvas.fill_squircle(hk_x, ry + 10, 112, 28, 7.0, if app_rec { blend_over_rgb(card_in, p.accent, 0.16) } else { card_in }, Some((if app_rec { p.accent } else { p.border }, 1.0)));
                        if app_rec { st.canvas.stroke_squircle_beam(hk_x, ry + 10, 112, 28, 7.0, st.beam.normalized(), p.accent, 0.85); }
                        st.hits.push(HitRect { x: hk_x, y: ry + 10, w: 112, h: 28, id: HitId::RecApp(offset) });
                        push_t(&mut texts, hk_x, ry + 10, 112, 28, hk_txt.into(), if entry.hotkey.is_some() || app_rec { p.text } else { p.text_tertiary }, Align::Center, 3);

                        draw_btn(&mut st.canvas, &mut st.hits, &mut texts, cx + cw - 118, ry + 10, 72, 28, "Open", false, HitId::BtnLaunchEntry(offset), &st.hover, &p);
                        let dx = cx + cw - 38;
                        st.canvas.fill_squircle(dx, ry + 10, 28, 28, 7.0, card_in, Some((p.border, 1.0)));
                        st.canvas.draw_icon(IconKind::Trash, dx as f32 + 14.0, ry as f32 + 24.0, 13.0, p.text_secondary, 0.9);
                        st.hits.push(HitRect { x: dx, y: ry + 10, w: 28, h: 28, id: HitId::BtnDeleteEntry(offset) });
                    }
                }
            }
            Tab::General => {
                draw_row_toggle(&mut st.canvas, &mut st.hits, &mut texts, cy, 56, "Start with Windows", None, &st.toggle_auto, st.snap.autostart_on, HitId::ToggleAutostart, &p);
                cy += 68;
                draw_row_toggle(&mut st.canvas, &mut st.hits, &mut texts, cy, 66, "Hold-Key Shortcut Guide", Some("Hold Alt or Ctrl without moving the mouse to preview shortcuts"), &st.toggle_hold, st.snap.config.hold_hint, HitId::ToggleHoldHint, &p);
                cy += 78;
                draw_row_toggle(&mut st.canvas, &mut st.hits, &mut texts, cy, 66, "Glass Sheen & Effects", Some("Subtle specular highlights across cards and overlays"), &st.toggle_glass, st.snap.config.glass_fx, HitId::ToggleGlass, &p);
                cy += 78;
                st.canvas.fill_squircle(cx, cy, cw, 66, 10.0, card, Some((p.border, 1.0)));
                push_t(&mut texts, cx + 18, cy + 12, cw - 130, 20, "See the welcome again".into(), p.text, Align::Left, 2);
                push_t(&mut texts, cx + 18, cy + 33, cw - 130, 18, "Walk through style & shortcut setup; your settings stay intact".into(), p.text_secondary, Align::Left, 3);
                draw_btn(&mut st.canvas, &mut st.hits, &mut texts, cx + cw - 98, cy + 17, 80, 32, "Start", false, HitId::BtnRestartOnboarding, &st.hover, &p);
                cy += 78;
                st.canvas.fill_squircle(cx, cy, cw, 66, 10.0, card, Some((p.border, 1.0)));
                push_t(&mut texts, cx + 18, cy + 12, cw - 130, 20, "Config folder".into(), p.text, Align::Left, 2);
                push_t(&mut texts, cx + 18, cy + 33, cw - 130, 18, "Your shortcuts, picked colors, and preferences stay local on disk".into(), p.text_secondary, Align::Left, 3);
                draw_btn(&mut st.canvas, &mut st.hits, &mut texts, cx + cw - 98, cy + 17, 80, 32, "Open", false, HitId::BtnOpenConfig, &st.hover, &p);
            }
            Tab::Appearance => {
                cy = draw_style_gallery(st, &mut texts, cx, cy, cw, &p);
                push_t(&mut texts, cx + 2, cy, cw - 4, 20, format!("Active theme: {}", st.snap.theme_name), p.text_secondary, Align::Left, 3);
                cy += 30;
                draw_row_toggle(&mut st.canvas, &mut st.hits, &mut texts, cy, 62, "Material", Some("Same as in Rusty Files (Mica, Acrylic, Glass or Solid)"), &st.toggle_mat, st.snap.config.follow_material, HitId::ToggleFollowMaterial, &p);
                cy += 72;
                draw_row_toggle(&mut st.canvas, &mut st.hits, &mut texts, cy, 62, "Accent", Some("Same as in Rusty Files"), &st.toggle_acc, st.snap.config.follow_accent, HitId::ToggleFollowAccent, &p);
                cy += 72;
                draw_row_toggle(&mut st.canvas, &mut st.hits, &mut texts, cy, 62, "Font", Some("Same as in Rusty Files"), &st.toggle_font, st.snap.config.follow_font, HitId::ToggleFollowFont, &p);
            }
            Tab::History => {
                let colors = st.snap.history.parsed();
                push_t(&mut texts, cx, cy, 320, 32, format!("Picked Colors ({} / 24)", colors.len()), p.text, Align::Left, 2);
                if !colors.is_empty() { draw_btn(&mut st.canvas, &mut st.hits, &mut texts, cx + cw - 94, cy, 94, 30, "Clear All", false, HitId::ClearHistory, &st.hover, &p); }
                cy += 44;
                if colors.is_empty() {
                    st.canvas.fill_squircle(cx, cy, cw, 150, 10.0, card, Some((p.border, 1.0)));
                    push_t(&mut texts, cx, cy, cw, 150, "No colors yet. Launch Color Picker to sample a pixel.".into(), p.text_tertiary, Align::Center, 1);
                } else {
                    let gap = 10;
                    let sw = (cw - gap * 2) / 3;
                    let sh = 62;
                    for (i, rgb) in colors.iter().enumerate() {
                        let sx = cx + (i as i32 % 3) * (sw + gap);
                        let sy = cy + (i as i32 / 3) * (sh + gap);
                        let id = HitId::Swatch(i);
                        st.canvas.fill_squircle(sx, sy, sw, sh, 10.0, card, Some((if st.hover.as_ref() == Some(&id) { p.accent } else { p.border }, 1.0)));
                        st.canvas.fill_squircle(sx + 9, sy + 9, 44, 44, 7.0, *rgb, Some((p.border, 1.0)));
                        st.hits.push(HitRect { x: sx, y: sy, w: sw, h: sh, id });
                        push_t(&mut texts, sx + 62, sy + 12, sw - 70, 20, rgb.to_hex_lower(), p.text, Align::Left, 4);
                        push_t(&mut texts, sx + 62, sy + 32, sw - 70, 16, format!("W {:.1}:1", contrast_ratio(*rgb, Rgb::WHITE)), p.text_secondary, Align::Left, 3);
                    }
                }
            }
            Tab::About => {
                st.canvas.fill_squircle(cx, cy, cw, 134, 12.0, card, Some((p.border, 1.0)));
                push_t(&mut texts, cx + 22, cy + 18, cw - 44, 28, "toolbx+  v0.6.0".into(), p.text, Align::Left, 0);
                push_t(&mut texts, cx + 22, cy + 52, cw - 44, 20, "Lightweight native Rust add-on for rustyfiles · 100% offline · zero telemetry.".into(), p.text_secondary, Align::Left, 1);
                push_t(&mut texts, cx + 22, cy + 80, cw - 44, 20, "MIT License · Adapts MIT code from mrpicker (c) 2026 MrNizzy & React Bits Crosshair.".into(), p.text_tertiary, Align::Left, 3);
            }
        }

        if let Some(item) = st.toasts.items().last() {
            let tw = (item.message.len() as i32 * 7 + 36).clamp(180, cw - 30);
            let tx = cx + (cw - tw) / 2;
            let ty = h - 54 + item.offset_y.value.round() as i32;
            let tbg = if p.is_dark { Rgb::new(34, 34, 40) } else { Rgb::WHITE };
            st.canvas.fill_squircle_alpha(tx, ty, tw, 36, 10.0, tbg, item.opacity.value.clamp(0.0, 1.0), Some((if item.is_error { p.danger } else { p.border }, 1.0)));
            push_t(&mut texts, tx + 14, ty, tw - 28, 36, item.message.clone(), if item.is_error { p.danger } else { p.text }, Align::Center, 2);
        }

        st.dib.ensure(w, h);
        st.dib.copy_from_slice(st.canvas.pixels());
        for (ix, iy, path) in icon_draws {
            let _ = st.icons.draw(st.dib.hdc, &path, ix, iy, 20);
        }
        if let Some(ref app_ico) = st.title_icon {
            unsafe {
                let _ = windows::Win32::UI::WindowsAndMessaging::DrawIconEx(
                    st.dib.hdc,
                    18,
                    22,
                    app_ico.handle(),
                    22,
                    22,
                    0,
                    windows::Win32::Graphics::Gdi::HBRUSH::default(),
                    windows::Win32::UI::WindowsAndMessaging::DI_NORMAL,
                );
            }
        }

        if uses_glass {
            for t in texts {
                let f = match t.kind { 0 | 6 => st.fonts.title, 2 => st.fonts.body_med, 3 => st.fonts.small, 4 => st.fonts.mono, 5 => st.fonts.mono_lg, _ => st.fonts.body };
                draw_text_glass(st.dib.bits, w, h, &mut st.mask_dib, f, &t.s, t.x, t.y, t.w, t.h, t.col, t.align);
            }
        } else {
            for t in texts {
                let f = match t.kind { 0 | 6 => st.fonts.title, 2 => st.fonts.body_med, 3 => st.fonts.small, 4 => st.fonts.mono, 5 => st.fonts.mono_lg, _ => st.fonts.body };
                draw_text(st.dib.hdc, f, &t.s, t.x, t.y, t.w, t.h, t.col, t.align);
            }
            fix_alpha_opaque(st.dib.bits, w, h);
        }
    }

    fn apply_hk(st: &mut State, target: RecordingTarget, fmt: String) {
        match target {
            RecordingTarget::Pick => {
                st.snap.config.hotkey_pick = fmt.clone();
                st.snap.config.enable_pick_hotkey = true;
                st.toggle_hk_pick.set(true);
                st.pending.push(SettingsAction::SaveConfig(st.snap.config.clone()));
                st.pending.push(SettingsAction::RebindHotkeys);
                push_toast(st, format!("Picker → {fmt}"), false);
            }
            RecordingTarget::Ruler => {
                st.snap.config.hotkey_ruler = fmt.clone();
                st.snap.config.enable_ruler_hotkey = true;
                st.toggle_hk_ruler.set(true);
                st.pending.push(SettingsAction::SaveConfig(st.snap.config.clone()));
                st.pending.push(SettingsAction::RebindHotkeys);
                push_toast(st, format!("Ruler → {fmt}"), false);
            }
            RecordingTarget::Zoom => {
                st.snap.config.hotkey_zoom = fmt.clone();
                st.snap.config.enable_zoom_hotkey = true;
                st.toggle_hk_zoom.set(true);
                st.pending.push(SettingsAction::SaveConfig(st.snap.config.clone()));
                st.pending.push(SettingsAction::RebindHotkeys);
                push_toast(st, format!("Zoom → {fmt}"), false);
            }
            RecordingTarget::Pin => {
                st.snap.config.hotkey_pin = fmt.clone();
                st.snap.config.enable_pin_hotkey = true;
                st.toggle_hk_pin.set(true);
                st.pending.push(SettingsAction::SaveConfig(st.snap.config.clone()));
                st.pending.push(SettingsAction::RebindHotkeys);
                push_toast(st, format!("Element Pin → {fmt}"), false);
            }
            RecordingTarget::Launch => {
                st.snap.config.hotkey_launch = fmt.clone();
                st.snap.config.enable_launch_hotkey = true;
                st.toggle_hk_launch.set(true);
                st.pending.push(SettingsAction::SaveConfig(st.snap.config.clone()));
                st.pending.push(SettingsAction::RebindHotkeys);
                push_toast(st, format!("Palette → {fmt}"), false);
            }
            RecordingTarget::App(idx) => {
                if let Some(entry) = st.snap.entries.get_mut(idx) {
                    entry.hotkey = Some(fmt.clone());
                    let title = entry.title.clone();
                    let entries = st.snap.entries.clone();
                    st.pending.push(SettingsAction::SaveLaunchEntries(entries));
                    st.pending.push(SettingsAction::RebindHotkeys);
                    push_toast(st, format!("{title} → {fmt}"), false);
                }
            }
        }
    }

    fn try_finish_record(st: &mut State, vk: u32) {
        let Some(target) = st.recording else { return; };
        if vk == VK_ESCAPE.0 as u32 {
            st.recording = None; st.beam.active = false;
            unsafe { let _ = InvalidateRect(st.hwnd, None, false); }
            return;
        }
        if is_modifier_vk(vk) { return; }
        let down = |k: u16| unsafe { (GetKeyState(k as i32) as u16 & 0x8000) != 0 };
        let mods = modifier_bits(down(VK_CONTROL.0), down(VK_MENU.0), down(VK_SHIFT.0), down(VK_LWIN.0) || down(VK_RWIN.0));
        let chord: Hotkey = match validate_chord(mods, vk) {
            Ok(h) => h,
            Err(ChordError::MissingModifier) => { push_toast(st, "Hold Alt, Ctrl, Shift, or Win + a key", true); return; }
            Err(e) => { push_toast(st, e.to_string(), true); return; }
        };
        st.recording = None; st.beam.active = false;
        apply_hk(st, target, chord.format());
        unsafe { let _ = InvalidateRect(st.hwnd, None, false); }
    }

    fn browse_file(hwnd: HWND, title: &str) -> Option<String> {
        use windows::Win32::UI::Shell::{BIF_BROWSEINCLUDEFILES, BIF_NEWDIALOGSTYLE, BROWSEINFOW, SHBrowseForFolderW, SHGetPathFromIDListW};
        let title_w: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
        let bi = BROWSEINFOW { hwndOwner: hwnd, lpszTitle: PCWSTR(title_w.as_ptr()), ulFlags: BIF_BROWSEINCLUDEFILES | BIF_NEWDIALOGSTYLE, ..Default::default() };
        unsafe {
            let pidl = SHBrowseForFolderW(&bi);
            if pidl.is_null() { return None; }
            let mut buf = [0u16; 260];
            let ok = SHGetPathFromIDListW(pidl, &mut buf);
            windows::Win32::System::Com::CoTaskMemFree(Some(pidl as *const _));
            if ok.0 == 0 { return None; }
            let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            Some(String::from_utf16_lossy(&buf[..len]))
        }
    }

    fn add_entry(st: &mut State, title: String, path: String) {
        let slug = title.to_ascii_lowercase().replace(' ', "-");
        let entry = LaunchEntry {
            id: if slug.is_empty() { format!("app-{}", st.snap.entries.len() + 1) } else { slug },
            title,
            kind: if std::path::Path::new(&path).is_dir() { LaunchKind::Folder } else { LaunchKind::Exe },
            target: path,
            args: Vec::new(), working_dir: None, hotkey: None,
        };
        if validate_entry(&entry).is_ok() {
            st.snap.entries.push(entry.clone());
            st.adding = false; st.app_query.clear(); st.app_search_focus = false;
            st.pending.push(SettingsAction::SaveLaunchEntries(st.snap.entries.clone()));
            push_toast(st, format!("Added {}", entry.title), false);
        }
    }

    fn begin_record(st: &mut State, target: RecordingTarget) {
        st.recording = Some(target); st.beam.active = true;
        unsafe { let _ = SetFocus(st.hwnd); }
        start_timer(st);
    }

    fn handle_click(st: &mut State, mx: i32, my: i32) {
        let hit = st.hits.iter().rev().find(|h| mx >= h.x && mx < h.x + h.w && my >= h.y && my < h.y + h.h).map(|h| h.id.clone());
        let Some(id) = hit else {
            if my < TITLE_H {
                let mut pt = POINT::default();
                let mut rc = RECT::default();
                unsafe { let _ = GetCursorPos(&mut pt); let _ = GetWindowRect(st.hwnd, &mut rc); SetCapture(st.hwnd); }
                st.dragging_win = true;
                st.drag_offset = POINT { x: pt.x - rc.left, y: pt.y - rc.top };
            }
            st.app_search_focus = false;
            return;
        };

        let mut rc = RECT::default();
        unsafe { let _ = GetClientRect(st.hwnd, &mut rc); }
        let wh = (rc.bottom - rc.top).max(WIN_H);

        match id {
            HitId::WinClose => { unsafe { let _ = DestroyWindow(st.hwnd); } return; }
            HitId::WinMin => { unsafe { let _ = ShowWindow(st.hwnd, SW_MINIMIZE); } return; }
            HitId::OnbBack => { if st.onb_step > 0 { st.onb_step -= 1; } }
            HitId::OnbNext => {
                if st.onb_step < 2 {
                    st.onb_step += 1;
                } else {
                    st.onboarding = false;
                    st.snap.config.onboarding_done = true;
                    st.snap.config.last_seen_version = env!("CARGO_PKG_VERSION").to_string();
                    st.tab = Tab::Tools;
                    st.pill_y = nav_row_y(Tab::Tools, wh) as f32;
                    st.pill_target_y = st.pill_y;
                    st.pending.push(SettingsAction::SaveConfig(st.snap.config.clone()));
                }
            }
            HitId::BtnRestartOnboarding => { st.onboarding = true; st.onb_step = 0; }
            HitId::Tab(t) => {
                if st.tab != t {
                    st.tab = t; st.recording = None; st.beam.active = false;
                    st.pill_target_y = nav_row_y(t, wh) as f32;
                    if t == Tab::Shortcuts && st.installed_apps.is_empty() {
                        st.installed_apps = discover_installed_apps();
                    }
                    start_timer(st);
                }
            }
            HitId::StyleCard(preset) => {
                st.snap.config.style_preset = preset.id().to_string();
                st.pending.push(SettingsAction::SaveConfig(st.snap.config.clone()));
                st.pending.push(SettingsAction::ResetLook);
            }
            HitId::ToggleFollowMaterial => {
                st.snap.config.follow_material = !st.snap.config.follow_material;
                st.toggle_mat.set(st.snap.config.follow_material);
                st.pending.push(SettingsAction::SaveConfig(st.snap.config.clone()));
                st.pending.push(SettingsAction::ResetLook);
                start_timer(st);
            }
            HitId::ToggleFollowAccent => {
                st.snap.config.follow_accent = !st.snap.config.follow_accent;
                st.toggle_acc.set(st.snap.config.follow_accent);
                st.pending.push(SettingsAction::SaveConfig(st.snap.config.clone()));
                st.pending.push(SettingsAction::ResetLook);
                start_timer(st);
            }
            HitId::ToggleFollowFont => {
                st.snap.config.follow_font = !st.snap.config.follow_font;
                st.toggle_font.set(st.snap.config.follow_font);
                st.pending.push(SettingsAction::SaveConfig(st.snap.config.clone()));
                st.pending.push(SettingsAction::ResetLook);
                start_timer(st);
            }
            HitId::ToggleHkPick => {
                st.snap.config.enable_pick_hotkey = !st.snap.config.enable_pick_hotkey;
                st.toggle_hk_pick.set(st.snap.config.enable_pick_hotkey);
                st.pending.push(SettingsAction::SaveConfig(st.snap.config.clone()));
                st.pending.push(SettingsAction::RebindHotkeys);
                start_timer(st);
            }
            HitId::ToggleHkRuler => {
                st.snap.config.enable_ruler_hotkey = !st.snap.config.enable_ruler_hotkey;
                st.toggle_hk_ruler.set(st.snap.config.enable_ruler_hotkey);
                st.pending.push(SettingsAction::SaveConfig(st.snap.config.clone()));
                st.pending.push(SettingsAction::RebindHotkeys);
                start_timer(st);
            }
            HitId::ToggleHkZoom => {
                st.snap.config.enable_zoom_hotkey = !st.snap.config.enable_zoom_hotkey;
                st.toggle_hk_zoom.set(st.snap.config.enable_zoom_hotkey);
                st.pending.push(SettingsAction::SaveConfig(st.snap.config.clone()));
                st.pending.push(SettingsAction::RebindHotkeys);
                start_timer(st);
            }
            HitId::ToggleHkPin => {
                st.snap.config.enable_pin_hotkey = !st.snap.config.enable_pin_hotkey;
                st.toggle_hk_pin.set(st.snap.config.enable_pin_hotkey);
                st.pending.push(SettingsAction::SaveConfig(st.snap.config.clone()));
                st.pending.push(SettingsAction::RebindHotkeys);
                start_timer(st);
            }
            HitId::ToggleHkLaunch => {
                st.snap.config.enable_launch_hotkey = !st.snap.config.enable_launch_hotkey;
                st.toggle_hk_launch.set(st.snap.config.enable_launch_hotkey);
                st.pending.push(SettingsAction::SaveConfig(st.snap.config.clone()));
                st.pending.push(SettingsAction::RebindHotkeys);
                start_timer(st);
            }
            HitId::RecPick => begin_record(st, RecordingTarget::Pick),
            HitId::RecRuler => begin_record(st, RecordingTarget::Ruler),
            HitId::RecZoom => begin_record(st, RecordingTarget::Zoom),
            HitId::RecPin => begin_record(st, RecordingTarget::Pin),
            HitId::RecLaunch => begin_record(st, RecordingTarget::Launch),
            HitId::RecApp(i) => begin_record(st, RecordingTarget::App(i)),
            HitId::PresetPick(s) => apply_hk(st, RecordingTarget::Pick, s),
            HitId::PresetRuler(s) => apply_hk(st, RecordingTarget::Ruler, s),
            HitId::PresetZoom(s) => apply_hk(st, RecordingTarget::Zoom, s),
            HitId::PresetPin(s) => apply_hk(st, RecordingTarget::Pin, s),
            HitId::PresetLaunch(s) => apply_hk(st, RecordingTarget::Launch, s),
            HitId::FmtPill(f) => {
                st.snap.config.color_format = f.id().to_string();
                st.pending.push(SettingsAction::SaveConfig(st.snap.config.clone()));
                push_toast(st, format!("Format → {}", f.label()), false);
            }
            HitId::ZoomMinus => {
                st.snap.config.loupe_zoom = st.snap.config.clamped_zoom().saturating_sub(2).max(6);
                st.zoom_anim.set_target(st.snap.config.loupe_zoom as f32);
                st.pending.push(SettingsAction::SaveConfig(st.snap.config.clone()));
                start_timer(st);
            }
            HitId::ZoomPlus => {
                st.snap.config.loupe_zoom = (st.snap.config.clamped_zoom() + 2).min(24);
                st.zoom_anim.set_target(st.snap.config.loupe_zoom as f32);
                st.pending.push(SettingsAction::SaveConfig(st.snap.config.clone()));
                start_timer(st);
            }
            HitId::BtnPickNow => st.pending.push(SettingsAction::PickNow),
            HitId::UnitPill(u) => {
                st.snap.config.ruler_unit = u.id().to_string();
                st.pending.push(SettingsAction::SaveConfig(st.snap.config.clone()));
                push_toast(st, format!("Unit → {}", u.label()), false);
            }
            HitId::ToggleAngleSnap => {
                st.snap.config.ruler_angle_snap = !st.snap.config.ruler_angle_snap;
                st.toggle_snap.set(st.snap.config.ruler_angle_snap);
                st.pending.push(SettingsAction::SaveConfig(st.snap.config.clone()));
                start_timer(st);
            }
            HitId::BtnRulerNow => st.pending.push(SettingsAction::RulerNow),
            HitId::HzMinus => {
                st.snap.config.hyperzoom_scale = st.snap.config.clamped_hyperzoom().saturating_sub(1).max(2);
                st.hz_anim.set_target(st.snap.config.hyperzoom_scale as f32);
                st.pending.push(SettingsAction::SaveConfig(st.snap.config.clone()));
                start_timer(st);
            }
            HitId::HzPlus => {
                st.snap.config.hyperzoom_scale = (st.snap.config.clamped_hyperzoom() + 1).min(12);
                st.hz_anim.set_target(st.snap.config.hyperzoom_scale as f32);
                st.pending.push(SettingsAction::SaveConfig(st.snap.config.clone()));
                start_timer(st);
            }
            HitId::ZoomModePill(toggle) => {
                st.snap.config.zoom_mode = if toggle { "toggle".into() } else { "hold".into() };
                st.pending.push(SettingsAction::SaveConfig(st.snap.config.clone()));
                push_toast(st, if toggle { "Zoom mode: Toggle" } else { "Zoom mode: Hold" }, false);
            }
            HitId::ToggleHzGrid => {
                st.snap.config.hyperzoom_grid = !st.snap.config.hyperzoom_grid;
                st.toggle_grid.set(st.snap.config.hyperzoom_grid);
                st.pending.push(SettingsAction::SaveConfig(st.snap.config.clone()));
                start_timer(st);
            }
            HitId::BtnZoomPreview => st.pending.push(SettingsAction::ZoomPreview),
            HitId::PinDensityPill(d) => {
                st.snap.config.pin_density = d.id().to_string();
                st.pending.push(SettingsAction::SaveConfig(st.snap.config.clone()));
                push_toast(st, format!("Density → {}", d.label()), false);
            }
            HitId::TogglePinCrops => {
                st.snap.config.pin_save_crops = !st.snap.config.pin_save_crops;
                st.toggle_pin_crops.set(st.snap.config.pin_save_crops);
                st.pending.push(SettingsAction::SaveConfig(st.snap.config.clone()));
                start_timer(st);
            }
            HitId::BtnPinNow => st.pending.push(SettingsAction::PinNow),
            HitId::BtnCopyPinBatch => {
                st.pending.push(SettingsAction::CopyPinBatch);
                if st.snap.pin_count > 0 { push_toast(st, "Copied pinned batch", false); }
            }
            HitId::BtnOpenPinsFolder => st.pending.push(SettingsAction::OpenPinsFolder),
            HitId::BtnClearPinBatch => {
                st.pending.push(SettingsAction::ClearPinBatch);
                push_toast(st, "Cleared saved pins", false);
            }
            HitId::BtnLaunchPalette => st.pending.push(SettingsAction::LaunchNow),
            HitId::BtnLaunchEntry(i) => { if let Some(e) = st.snap.entries.get(i).cloned() { st.pending.push(SettingsAction::LaunchEntry(e)); } }
            HitId::BtnDeleteEntry(i) => {
                if i < st.snap.entries.len() {
                    let removed = st.snap.entries.remove(i);
                    st.pending.push(SettingsAction::SaveLaunchEntries(st.snap.entries.clone()));
                    st.pending.push(SettingsAction::RebindHotkeys);
                    push_toast(st, format!("Removed {}", removed.title), false);
                }
            }
            HitId::BtnAddToggle => {
                st.adding = !st.adding;
                if st.adding {
                    if st.installed_apps.is_empty() { st.installed_apps = discover_installed_apps(); }
                    st.app_search_focus = true; st.app_scroll = 0;
                    unsafe { let _ = SetFocus(st.hwnd); }
                } else {
                    st.app_search_focus = false;
                }
            }
            HitId::AppSearchBox => { st.app_search_focus = true; unsafe { let _ = SetFocus(st.hwnd); } }
            HitId::PickInstalledApp(title, path) => add_entry(st, title, path),
            HitId::AddBrowse => {
                if let Some(path) = browse_file(st.hwnd, "Select app or file") {
                    let title = std::path::Path::new(&path).file_stem().and_then(|s| s.to_str()).unwrap_or("App").to_string();
                    add_entry(st, title, path);
                }
            }
            HitId::Swatch(i) => {
                if let Some(rgb) = st.snap.history.parsed().get(i).copied() {
                    st.pending.push(SettingsAction::CopyColor(rgb));
                    push_toast(st, format!("Copied {}", st.snap.config.parsed_format().format(rgb)), false);
                }
            }
            HitId::ClearHistory => {
                st.snap.history.clear();
                st.pending.push(SettingsAction::ClearHistory);
                push_toast(st, "History cleared", false);
            }
            HitId::ToggleAutostart => {
                let target = !st.snap.autostart_on;
                st.snap.autostart_on = target;
                st.toggle_auto.set(target);
                st.pending.push(SettingsAction::SetAutostart(target));
                start_timer(st);
            }
            HitId::ToggleHoldHint => {
                st.snap.config.hold_hint = !st.snap.config.hold_hint;
                st.toggle_hold.set(st.snap.config.hold_hint);
                st.pending.push(SettingsAction::SaveConfig(st.snap.config.clone()));
                start_timer(st);
            }
            HitId::ToggleGlass => {
                st.snap.config.glass_fx = !st.snap.config.glass_fx;
                st.toggle_glass.set(st.snap.config.glass_fx);
                st.pending.push(SettingsAction::SaveConfig(st.snap.config.clone()));
                start_timer(st);
            }
            HitId::BtnOpenConfig => st.pending.push(SettingsAction::OpenConfigFolder),
        }
        unsafe { let _ = InvalidateRect(st.hwnd, None, false); }
    }

    unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        match msg {
            WM_SETCURSOR => { if let Ok(cur) = unsafe { LoadCursorW(None, IDC_ARROW) } { unsafe { let _ = SetCursor(cur); } } LRESULT(1) }
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
                SSTATE.with(|s| {
                    if let Ok(mut g) = s.try_borrow_mut() && let Some(st) = g.as_mut() {
                        render(st);
                        unsafe { let _ = BitBlt(hdc, 0, 0, st.dib.width, st.dib.height, st.dib.hdc, 0, 0, SRCCOPY); }
                    }
                });
                unsafe { let _ = EndPaint(hwnd, &ps); }
                LRESULT(0)
            }
            WM_TIMER => {
                let mut redraw = false;
                SSTATE.with(|s| {
                    if let Ok(mut g) = s.try_borrow_mut() && let Some(st) = g.as_mut() {
                        let now = std::time::Instant::now();
                        let dt = (now - st.last_tick).as_secs_f32().clamp(0.001, 0.05);
                        st.last_tick = now;
                        let mut active = false;
                        let dy = st.pill_target_y - st.pill_y;
                        if dy.abs() > 0.35 { st.pill_y += dy * (1.0 - (-dt / 0.024).exp()); active = true; } else { st.pill_y = st.pill_target_y; }
                        active |= st.zoom_anim.step(dt);
                        active |= st.hz_anim.step(dt);
                        active |= st.toggle_snap.step(dt);
                        active |= st.toggle_grid.step(dt);
                        active |= st.toggle_mat.step(dt);
                        active |= st.toggle_acc.step(dt);
                        active |= st.toggle_font.step(dt);
                        active |= st.toggle_hold.step(dt);
                        active |= st.toggle_glass.step(dt);
                        active |= st.toggle_auto.step(dt);
                        active |= st.toggle_hk_pick.step(dt);
                        active |= st.toggle_hk_ruler.step(dt);
                        active |= st.toggle_hk_zoom.step(dt);
                        active |= st.toggle_hk_launch.step(dt);
                        active |= st.toggle_hk_pin.step(dt);
                        active |= st.toggle_pin_crops.step(dt);
                        active |= st.toasts.step(dt);
                        active |= st.beam.step(dt);
                        redraw = active || st.toasts.has_active();
                        if !active { stop_timer(st); }
                    }
                });
                if redraw { unsafe { let _ = InvalidateRect(hwnd, None, false); } }
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                let mx = (lparam.0 & 0xFFFF) as i16 as i32;
                let my = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                SSTATE.with(|s| {
                    if let Ok(mut g) = s.try_borrow_mut() && let Some(st) = g.as_mut() {
                        if st.dragging_win {
                            let mut pt = POINT::default();
                            unsafe { let _ = GetCursorPos(&mut pt); let _ = SetWindowPos(hwnd, HWND::default(), pt.x - st.drag_offset.x, pt.y - st.drag_offset.y, 0, 0, SWP_NOSIZE | SWP_NOZORDER); }
                            return;
                        }
                        let h = st.hits.iter().rev().find(|r| mx >= r.x && mx < r.x + r.w && my >= r.y && my < r.y + r.h).map(|r| r.id.clone());
                        if h != st.hover { st.hover = h; unsafe { let _ = InvalidateRect(hwnd, None, false); } }
                    }
                });
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                let mx = (lparam.0 & 0xFFFF) as i16 as i32;
                let my = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                SSTATE.with(|s| { if let Ok(mut g) = s.try_borrow_mut() && let Some(st) = g.as_mut() { handle_click(st, mx, my); } });
                flush_pending();
                LRESULT(0)
            }
            WM_LBUTTONUP => {
                SSTATE.with(|s| { if let Ok(mut g) = s.try_borrow_mut() && let Some(st) = g.as_mut() && st.dragging_win { st.dragging_win = false; unsafe { let _ = ReleaseCapture(); } } });
                LRESULT(0)
            }
            WM_MOUSEWHEEL => {
                let delta = ((wparam.0 >> 16) as i16) as i32;
                SSTATE.with(|s| {
                    if let Ok(mut g) = s.try_borrow_mut() && let Some(st) = g.as_mut() && st.tab == Tab::Shortcuts {
                        if st.adding {
                            if delta < 0 { st.app_scroll += 2; } else { st.app_scroll = st.app_scroll.saturating_sub(2); }
                        } else if delta < 0 { st.scroll_launcher += 1; } else { st.scroll_launcher = st.scroll_launcher.saturating_sub(1); }
                        unsafe { let _ = InvalidateRect(hwnd, None, false); }
                    }
                });
                LRESULT(0)
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                let vk = wparam.0 as u32;
                let handled = SSTATE.with(|s| {
                    if let Ok(mut g) = s.try_borrow_mut() && let Some(st) = g.as_mut() {
                        if st.recording.is_some() { try_finish_record(st, vk); return true; }
                        if msg == WM_SYSKEYDOWN { return false; }
                        if st.adding && st.app_search_focus {
                            if vk == VK_BACK.0 as u32 { st.app_query.pop(); st.app_scroll = 0; unsafe { let _ = InvalidateRect(hwnd, None, false); } return true; }
                            if vk == VK_ESCAPE.0 as u32 { st.adding = false; st.app_search_focus = false; unsafe { let _ = InvalidateRect(hwnd, None, false); } return true; }
                        }
                        if vk == VK_ESCAPE.0 as u32 { unsafe { let _ = DestroyWindow(hwnd); } return true; }
                    }
                    false
                });
                flush_pending();
                if handled { LRESULT(0) } else { unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) } }
            }
            WM_CHAR => {
                if let Some(ch) = char::from_u32(wparam.0 as u32) && !ch.is_control() {
                    SSTATE.with(|s| {
                        if let Ok(mut g) = s.try_borrow_mut() && let Some(st) = g.as_mut() && st.recording.is_none() && st.adding && st.app_search_focus {
                            st.app_query.push(ch); st.app_scroll = 0;
                            unsafe { let _ = InvalidateRect(hwnd, None, false); }
                        }
                    });
                }
                LRESULT(0)
            }
            WM_CLOSE => { unsafe { let _ = DestroyWindow(hwnd); } LRESULT(0) }
            WM_DESTROY => { SSTATE.with(|s| { if let Ok(mut g) = s.try_borrow_mut() && let Some(mut st) = g.take() { stop_timer(&mut st); } }); LRESULT(0) }
            _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
        }
    }

    pub fn show(snap: SettingsSnapshot, on_action: Box<dyn FnMut(SettingsAction) -> Result<(), String>>) {
        let already = SSTATE.with(|s| s.try_borrow().ok().and_then(|g| g.as_ref().map(|st| st.hwnd)));
        if let Some(hwnd) = already && unsafe { IsWindow(hwnd).as_bool() } {
            SSTATE.with(|s| {
                if let Ok(mut g) = s.try_borrow_mut() && let Some(st) = g.as_mut() {
                    st.fonts = Fonts::new(&snap.palette.font, snap.palette.text_scale);
                    if snap.show_onboarding { st.onboarding = true; st.onb_step = 0; }
                    st.snap = snap;
                    st.on_action = Some(on_action);
                    if let Some(t) = st.snap.tab {
                        st.tab = t;
                        st.pill_target_y = nav_row_y(t, WIN_H) as f32;
                        if t == Tab::Shortcuts && st.installed_apps.is_empty() { st.installed_apps = discover_installed_apps(); }
                        start_timer(st);
                    }
                    apply_dwm_attrs(hwnd, &st.snap.palette);
                    unsafe {
                        let _ = ShowWindow(hwnd, if IsWindowVisible(hwnd).as_bool() { SW_RESTORE } else { SW_SHOW });
                        let _ = SetForegroundWindow(hwnd);
                        let _ = SetFocus(hwnd);
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
            });
            return;
        }

        let Ok(hinst) = (unsafe { GetModuleHandleW(PCWSTR::null()) }) else { return; };
        let cls: Vec<u16> = CLS_NAME.encode_utf16().chain(std::iter::once(0)).collect();
        let title: Vec<u16> = "hasp".encode_utf16().chain(std::iter::once(0)).collect();
        let arrow = unsafe { LoadCursorW(None, IDC_ARROW).unwrap_or_default() };
        let icon_big = crate::appicon::create_icon(32);
        let icon_small = crate::appicon::create_icon(16);
        let title_icon = crate::appicon::create_icon(22);
        let class_icon = icon_big.as_ref().map(|i| i.handle()).unwrap_or_default();
        unsafe {
            let _ = RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(wndproc),
                hInstance: hinst.into(),
                lpszClassName: PCWSTR(cls.as_ptr()),
                hCursor: arrow,
                hIcon: class_icon,
                ..Default::default()
            });
        }
        let sw = unsafe { GetSystemMetrics(SM_CXSCREEN) };
        let sh = unsafe { GetSystemMetrics(SM_CYSCREEN) };
        let x = ((sw - WIN_W) / 2).max(0);
        let y = ((sh - WIN_H) / 2).max(0);

        let Ok(hwnd) = (unsafe {
            CreateWindowExW(
                WS_EX_APPWINDOW,
                PCWSTR(cls.as_ptr()),
                PCWSTR(title.as_ptr()),
                WS_POPUP | WS_MINIMIZEBOX,
                x, y, WIN_W, WIN_H,
                HWND::default(), None, hinst, None,
            )
        }) else { return; };
        if let Some(ref bi) = icon_big {
            unsafe { let _ = SendMessageW(hwnd, WM_SETICON, WPARAM(ICON_BIG as usize), LPARAM(bi.handle().0 as isize)); }
        }
        if let Some(ref si) = icon_small {
            unsafe { let _ = SendMessageW(hwnd, WM_SETICON, WPARAM(ICON_SMALL as usize), LPARAM(si.handle().0 as isize)); }
        }

        let tab = snap.tab.unwrap_or(Tab::Tools);
        let py = nav_row_y(tab, WIN_H) as f32;
        let onboarding = snap.show_onboarding;
        let pal_for_dwm = snap.palette.clone();
        let installed_apps = if tab == Tab::Shortcuts { discover_installed_apps() } else { Vec::new() };
        let zoom = snap.config.clamped_zoom() as f32;
        let hz = snap.config.clamped_hyperzoom() as f32;
        let st = State {
            hwnd,
            fonts: Fonts::new(&snap.palette.font, snap.palette.text_scale),
            icons: IconCache::new(),
            _icon_big: icon_big,
            _icon_small: icon_small,
            title_icon,
            installed_apps,
            app_query: String::new(),
            app_search_focus: false,
            app_scroll: 0,
            adding: false,
            onboarding,
            onb_step: 0,
            canvas: Canvas::new(WIN_W, WIN_H, snap.palette.window),
            dib: CachedDib::default(),
            mask_dib: CachedDib::default(),
            toggle_snap: ToggleAnim::new(snap.config.ruler_angle_snap),
            toggle_grid: ToggleAnim::new(snap.config.hyperzoom_grid),
            toggle_mat: ToggleAnim::new(snap.config.follow_material),
            toggle_acc: ToggleAnim::new(snap.config.follow_accent),
            toggle_font: ToggleAnim::new(snap.config.follow_font),
            toggle_hold: ToggleAnim::new(snap.config.hold_hint),
            toggle_glass: ToggleAnim::new(snap.config.glass_fx),
            toggle_auto: ToggleAnim::new(snap.autostart_on),
            toggle_hk_pick: ToggleAnim::new(snap.config.enable_pick_hotkey),
            toggle_hk_ruler: ToggleAnim::new(snap.config.enable_ruler_hotkey),
            toggle_hk_zoom: ToggleAnim::new(snap.config.enable_zoom_hotkey),
            toggle_hk_pin: ToggleAnim::new(snap.config.enable_pin_hotkey),
            toggle_hk_launch: ToggleAnim::new(snap.config.enable_launch_hotkey),
            toggle_pin_crops: ToggleAnim::new(snap.config.pin_save_crops),
            snap,
            tab,
            pill_y: py,
            pill_target_y: py,
            zoom_anim: Spring::new(zoom, SpringConfig::NUMBER),
            hz_anim: Spring::new(hz, SpringConfig::NUMBER),
            toasts: ToastQueue::new(),
            beam: BorderBeam::new(0.32),
            hits: Vec::new(),
            hover: None,
            recording: None,
            scroll_launcher: 0,
            dragging_win: false,
            drag_offset: POINT::default(),
            timer_on: false,
            last_tick: std::time::Instant::now(),
            pending: Vec::new(),
            on_action: Some(on_action),
        };
        SSTATE.with(|s| *s.borrow_mut() = Some(st));
        apply_dwm_attrs(hwnd, &pal_for_dwm);
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetForegroundWindow(hwnd);
            let _ = SetFocus(hwnd);
            let _ = InvalidateRect(hwnd, None, false);
        }
    }

    pub fn refresh_look(palette: Palette, theme_name: String) {
        SSTATE.with(|s| {
            if let Ok(mut g) = s.try_borrow_mut() && let Some(st) = g.as_mut() && unsafe { IsWindow(st.hwnd).as_bool() } {
                st.fonts = Fonts::new(&palette.font, palette.text_scale);
                apply_dwm_attrs(st.hwnd, &palette);
                st.snap.palette = palette;
                st.snap.theme_name = theme_name;
                unsafe { let _ = InvalidateRect(st.hwnd, None, false); }
            }
        });
    }

    pub fn refresh_data(
        history: Option<crate::history::History>,
        config: Option<Config>,
        hk_errs: (Option<String>, Option<String>, Option<String>, Option<String>),
        hk_pin_err: Option<String>,
    ) {
        SSTATE.with(|s| {
            if let Ok(mut g) = s.try_borrow_mut() && let Some(st) = g.as_mut() && unsafe { IsWindow(st.hwnd).as_bool() } {
                if let Some(h) = history { st.snap.history = h; }
                if let Some(c) = config {
                    st.zoom_anim.set_target(c.clamped_zoom() as f32);
                    st.hz_anim.set_target(c.clamped_hyperzoom() as f32);
                    st.toggle_hk_pin.set(c.enable_pin_hotkey);
                    st.toggle_pin_crops.set(c.pin_save_crops);
                    st.snap.config = c;
                }
                st.snap.hk_pick_err = hk_errs.0;
                st.snap.hk_ruler_err = hk_errs.1;
                st.snap.hk_zoom_err = hk_errs.2;
                st.snap.hk_launch_err = hk_errs.3;
                st.snap.hk_pin_err = hk_pin_err;
                unsafe { let _ = InvalidateRect(st.hwnd, None, false); }
            }
        });
    }

    pub fn refresh_pin_count(count: usize) {
        SSTATE.with(|s| {
            if let Ok(mut g) = s.try_borrow_mut() && let Some(st) = g.as_mut() && unsafe { IsWindow(st.hwnd).as_bool() } {
                st.snap.pin_count = count;
                unsafe { let _ = InvalidateRect(st.hwnd, None, false); }
            }
        });
    }

    pub fn notify_toast(msg: String, is_error: bool) {
        SSTATE.with(|s| {
            if let Ok(mut g) = s.try_borrow_mut() && let Some(st) = g.as_mut() && unsafe { IsWindow(st.hwnd).as_bool() } {
                push_toast(st, msg, is_error);
            }
        });
    }

    pub fn close_if_open() {
        let hwnd = SSTATE.with(|s| s.try_borrow().ok().and_then(|g| g.as_ref().map(|st| st.hwnd)));
        if let Some(hwnd) = hwnd && unsafe { IsWindow(hwnd).as_bool() } {
            unsafe { let _ = DestroyWindow(hwnd); }
        }
    }
}
