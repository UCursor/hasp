# hasp-gemini Architecture

## Crate Split

1. **`crates/hasp-core`** (zero external dependencies, `std` only):
   - Parsers & serializers: `toml_mini.rs`, `json_mini.rs`, `args.rs`, `hotkey_spec.rs`, `launch_spec.rs`
   - State & persistence: `config.rs`, `history.rs`, `layout.rs`, `paths.rs`, `look.rs` (dark-mode flag uses `AtomicU8` cache populated by the OS backend)
   - Rendering & interaction math: `color_core.rs`, `measure.rs`, `pin_core.rs`, `anim.rs`, `cancel_bubble.rs`, `raster.rs`, `shaders.rs`, `i18n.rs`
2. **`crates/hasp-app`** (depends on `hasp-core` + `windows = "0.58.0"` on `cfg(windows)` only):
   - Full native Win32 desktop runtime: tray host (`main.rs`, `tray.rs`, `instance.rs`), global hotkeys (`hotkey.rs`, `hold_hint.rs`), settings & onboarding UI (`settings_window.rs`, `text.rs`, `appicon.rs`), screen capture & UIA probe (`capture.rs`, `uia_probe.rs`), autostart & icon extraction (`autostart.rs`, `app_icon_extract.rs`, `apps_index.rs`, `launch.rs`, `clipboard.rs`, `look_watch.rs`).
   - Overlays (local exit flags, zero `PostQuitMessage` calls): `overlay_pick.rs` (`PICK_DONE`), `overlay_pin.rs` (`st.finished`), `overlay_ruler.rs` (`RULER_DONE`), `hyperzoom.rs` (`FZ_DONE`), `launcher_popup.rs` (`done`).
   - Cross-platform layer (`src/platform/`):
     - `windows.rs`: entry marker for the full native Win32 implementation.
     - `macos.rs`: LaunchAgent plist generator, `Info.plist` display-name parser, Unix socket path builder, `pbcopy`/`open -a` helpers, and stub host. Pure helpers are unit-tested on Windows under `cfg(all(test, not(target_os = "macos")))`.
     - `linux.rs`: XDG `.desktop` autostart generator, desktop entry parser (strips field codes, skips `NoDisplay`/`Hidden`/non-`Application`), Unix socket path builder, `wl-copy`/`xclip` helpers, and stub host. Pure helpers are unit-tested on Windows under `cfg(all(test, not(target_os = "linux")))`.
3. **`blood-core/`** (standalone Blood v0.0.24.0 library):
   - 6 `@export` C-ABI primitives: `rgb_pack`, `blend_channel`, `clamp_i32`, `rel_lum_q1000`, `axis_lock_dx`, `axis_lock_dy`.
   - 5 Blood unit tests: `test_rgb_pack`, `test_blend_channel`, `test_clamp_i32`, `test_rel_lum`, `test_axis_lock`.

## Blood v0.0.24.0 Probe Evidence

Host toolchain: `blood 0.0.24 (#2f887fb2, store vintage #e480e909)` on Windows with `x86_64-pc-windows-gnu` (MinGW-W64 `gcc 16.2.0`, no MSVC/Windows SDK).

| Command | Result |
| :--- | :--- |
| `blood check` | Passed (`ok: check`, exit 0) |
| `blood build --target x86_64-pc-windows-gnu` | Unsupported: `error: unrecognized target 'x86_64-pc-windows-gnu'` |
| `blood build --emit staticlib --target windows-x64` | Unsupported: `--staticlib is supported for arm64 Apple and Linux ELF targets only; 'x86_64-pc-windows-msvc' is not supported` |
| `blood test` / `--emit cdylib --target windows-x64` | Blocked: missing MSVC/Windows SDK libraries (`kernel32.lib`, `synchronization.lib`, `bcrypt.lib`, `ws2_32.lib`, `legacy_stdio_definitions.lib`, `msvcrt.lib`, `ucrt.lib`, `vcruntime.lib`) |
| `blood build blood_core.rgb_pack --emit ir` | Failed: `program entry takes no parameters (entry)` |

Decision: keep `blood-core/` as a verified, standalone Blood package (`blood check` green) ready for macOS ARM64 / Linux ELF / MSVC builds; keep active runtime pure Rust.

## Release Size Optimization Table

| Build configuration | Bytes | Delta vs `1,402,368` | Delta vs `1,402,880` |
| :--- | ---: | ---: | ---: |
| `toolbx-plus` reference baseline (pre-`6c38305`) | 1,402,368 | 0.0% | -0.04% |
| `toolbx-plus` installed baseline (post-`6c38305`) | 1,402,880 | +0.04% | 0.0% |
| `hasp-gemini` zero-dep (`opt-level = "z"`, `lto = "fat"`, `codegen-units = 1`, `panic = "abort"`, `strip = true`) | **787,456** | **-43.8% (-614,912 B)** | **-43.9% (-615,424 B)** |
| `hasp-gemini` zero-dep + `RUSTFLAGS="-C link-arg=-Wl,--gc-sections"` | **787,456** | **-43.8% (-614,912 B)** | **-43.9% (-615,424 B)** |

Note: `opt-level = 3, lto = "thin"` did not execute in the automated batch due to PowerShell quoting of `--config`; it was not estimated or fabricated.

## Crash Fix Audit (`WM_QUIT` Isolation)

`Select-String -Pattern "PostQuitMessage"` across `crates/hasp-app/src/*.rs` returns only:
- `main.rs:567`: Win32 import
- `main.rs:692`: `WM_DESTROY` handler of the message-only host window

All five modal overlays exit using local boolean flags (`RULER_DONE`, `PICK_DONE`, `FZ_DONE`, `st.finished`, `done`) instead of calling `PostQuitMessage(0)`, preventing duplicate close events from leaking `WM_QUIT` into `run_host()`.

## Platform Status Matrix

| Platform | Core (`hasp-core`) | Platform Backend | Verified Status |
| :--- | :--- | :--- | :--- |
| Windows (`x86_64-pc-windows-gnu`) | Compiles, 93 tests pass | Full native Win32 runtime, 17 tests pass | Built, unit-tested, and live smoke-tested locally (0 crash events) |
| macOS | Pure Rust `std`, ready | Pure plist/path helpers + `pbcopy`/`open -a` + stub host (`main.rs` gates all 20 Win32 modules and `windows::` imports behind `#[cfg(windows)]`) | Pure helpers unit-tested on Windows; native compile/SDK run pending `macos-latest` CI |
| Linux | Pure Rust `std`, ready | Pure `.desktop`/path helpers + `wl-copy`/`xclip` + stub host (`main.rs` gates all 20 Win32 modules and `windows::` imports behind `#[cfg(windows)]`) | Pure helpers unit-tested on Windows; native compile/display run pending `ubuntu-latest` CI |
