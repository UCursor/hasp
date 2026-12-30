<p align="center">
  <img src="assets/toolbx-plus-256.png" width="96" alt="toolbx+ icon" />
</p>

<h1 align="center">hasp</h1>

<p align="center">
  Fast, offline everyday utility tools for designers and AI workflows, built for <a href="https://github.com/gelenmedya/rustyfiles">rustyfiles</a>.<br />
  Pick colors, measure UI spacing, zoom in on details, pin elements for AI agents, view shortcuts, and launch apps.
</p>

<p align="center">
  <a href="https://github.com/UCursor/toolbx-plus/releases/latest"><strong>Download Latest Release</strong></a>
  &nbsp;&middot;&nbsp;
  <a href="#features">Features</a>
  &nbsp;&middot;&nbsp;
  <a href="#shortcuts">Shortcuts</a>
  &nbsp;&middot;&nbsp;
  <a href="#build-from-source">Build</a>
  &nbsp;&middot;&nbsp;
  <a href="LICENSE">MIT License</a>
</p>

---

## Screenshots

| Onboarding & Patch Notes | Tools Hub |
| :---: | :---: |
| ![Onboarding](assets/screenshots/onboarding.png) | ![Tools Hub](assets/screenshots/tools.png) |

| Color Picker | Appearance (Live rustyfiles Sync) |
| :---: | :---: |
| ![Color Picker](assets/screenshots/picker.png) | ![Appearance](assets/screenshots/appearance.png) |

---

## Features

- **Color Picker (`Alt+Q`):** Exact 1:1 pixel sampler with live mouse-wheel loupe zoom (`6x` to `24x`), `Tab` format cycling (`hex`, `HEX`, `rgb()`, `hsl()`, `hsv()`, `oklch()`, Rust `0x` hex, Rust `Rgb`), arrow-key 1px nudging, and a subtle expanding pulse on copy. Keeps picked history (24 colors) locally with WCAG contrast ratios.
- **UI-Wrapping Screen Ruler (`Alt+W`):** Uses Windows UI Automation plus a contrast-edge fallback to wrap buttons, cards, sidebar items, and controls with corner brackets and live dimensions. Drag anywhere for point-to-point measurements (`px`, `dip`, `in`, `cm`, `rem`), hold `Ctrl` for zero-lag freestyle mode, press `S` for solid/dashed/dotted crosshair lines, `Space` to toggle element wrap, `M` to compare against the previous measurement, and `G` to pin hairline guides.
- **Smooth Whole-Screen Zoom (`Alt+E`):** Captures a clean snapshot before opening (no recursive flicker) and uses pure-Rust fixed-point bilinear interpolation for crisp, wiggle-free magnification with no red/blue ClearType striping. Adjust zoom live with the mouse wheel or `+/-`, and press `G` at `>=5x` to toggle raw nearest-neighbor pixel mode.
- **App Launcher & Shortcuts (`Alt+D`):** Built-in searchable picker scanning your Start Menu apps with real Windows icons. No pre-populated defaults and no clunky File Explorer dialog needed.
- **Hold-Key Shortcut Guide:** Hold `Ctrl` or `Alt` alone without moving your mouse to see a fast radial countdown followed by a clean, theme-matched translucent keycap sheet showing built-in Windows shortcuts (`Ctrl+C`, `Ctrl+V`, `Ctrl+Z`, `Alt+Tab`, etc.) plus your enabled `toolbx+` shortcuts. Moves of more than `6px` cancel immediately.
- **Live rustyfiles Theme Sync:** Reads `look.json` in real time, supporting `Dark`, `Light`, `Black`, `Mica`, `Acrylic`, and custom accent/font settings, plus 6 built-in visual style presets (`Rusty Files`, `Classic`, `Smoked`, `Frosted`, `Liquid`, `Light`).
- **Privacy & Footprint:** Zero network calls, zero telemetry, zero admin rights, no WebView or JavaScript runtime. Written in native Rust (`~600 KB` release zip, ~18 MB idle RAM).

---

## Shortcuts

Every global shortcut can be rebound or toggled **On / Off** independently inside `toolbx+`.

| Tool | Default Shortcut | Quick Controls Inside Tool |
| :--- | :--- | :--- |
| **Color Picker** | `Alt+Q` | Mouse wheel zoom, `Tab` format, arrows nudge, click copy |
| **Screen Ruler** | `Alt+W` | Drag point-to-point, click wrapped item, `Ctrl` freestyle, `S` line style, `Space` wrap, `U` unit, `G` guide |
| **Screen Zoom** | `Alt+E` | Mouse wheel / `+/-` zoom, `G` smooth vs pixels, click / `Esc` close |
| **App Launcher** | `Alt+D` | Type to fuzzy-search, arrow keys move, `Enter` launch |

---

## Install

### From GitHub Releases
1. Download `toolbx-plus-0.6.0-x64.zip` from the [Releases](https://github.com/UCursor/toolbx-plus/releases/latest) page.
2. Extract it into `%LOCALAPPDATA%\rustyfiles-addons\toolbx-plus\0.6.0\`.
3. Create the `current` junction and `installed.json` (or install directly from `rustyfiles` once listed in the directory).

### CLI Flags (rustyfiles Add-on Contract)
```text
toolbx-plus.exe --resident        # start silently in the system tray
toolbx-plus.exe --settings        # open Tools & Settings window
toolbx-plus.exe --onboarding      # open the welcome & patch notes wizard
toolbx-plus.exe --pick            # open Color Picker immediately
toolbx-plus.exe --measure         # open Screen Ruler immediately
toolbx-plus.exe --zoom            # open Screen Zoom immediately
toolbx-plus.exe --launch          # open App Launcher palette immediately
toolbx-plus.exe --quit            # exit cleanly
toolbx-plus.exe --uninstall       # clean up autostart and shortcuts (--purge removes data)
```

---

## Build from Source

Requires Rust (2024 edition) targeting `x86_64-pc-windows-gnu`:

```powershell
cargo test --target x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu
.\tools\install_local.ps1 -SkipBuild
.\tools\package_addon.ps1 -SkipBuild
```

---

## Credits & License

Released under the [MIT License](LICENSE).

- Portions of the Win32 capture, tray, hotkey, and `look.json` patterns are adapted from [mrpicker](https://github.com/MrNizzy/mrpicker) (MIT).
- Ruler crosshair smoothing, gap, corner brackets, and click-pulse ring are ported from [React Bits Crosshair](https://reactbits.dev/).
- See [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) for full notices.
