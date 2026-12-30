# hasp (hasp-gemini)

Ultra-light offline desktop utility suite for designers and AI workflows. Built as a two-crate Rust workspace (`hasp-core` with zero external dependencies + `hasp-app` with thin platform backends) alongside a standalone Blood v0.0.24.0 math package (`blood-core/`).

## Highlights

- **Zero-dependency core (`crates/hasp-core`)**: Replaces `serde`, `serde_json`, `toml`, and `toml_edit` with pure-Rust `toml_mini` and `json_mini` modules. Total `Cargo.lock` dropped from 36 packages to 21 (2 workspace crates + 19 `windows*` build/runtime crates).
- **Binary size**: Release `hasp.exe` (`x86_64-pc-windows-gnu`, `opt-level = "z"`, `lto = "fat"`, `codegen-units = 1`, `panic = "abort"`, `strip = true`) is **787,456 bytes (769 KB)**, down **43.8%** from the `1,402,368`-byte reference baseline (**-43.9%** from `1,402,880` bytes post-`6c38305`).
- **Memory & latency (live Windows release measurement)**:
  - Cold start to host window: **149 ms**
  - Idle resident memory: **2.07 MB** private (**10.69 MB** working set)
  - Ruler open settled idle CPU: **0.0 ms/s** (window 1), **15.6 ms/s** (window 2)
- **Zero modal `WM_QUIT` leaks**: `PostQuitMessage(0)` exists only in `crates/hasp-app/src/main.rs` (`WM_DESTROY`). All modal overlays (`overlay_pick`, `overlay_pin`, `overlay_ruler`, `hyperzoom`, `launcher_popup`) exit via local state flags.
- **100% offline**: Zero network calls, zero telemetry, zero web sockets, zero MCP server, zero keyloggers. Autostart is strictly opt-in.

## Workspace Layout

```text
hasp-gemini/
  Cargo.toml                 # Workspace (v0.7.1, edition 2024, opt-level="z", fat LTO, abort, strip)
  crates/hasp-core/          # Zero-dependency pure Rust core (93 unit tests)
  crates/hasp-app/           # Platform shell + full Win32 UI/overlays (17 unit tests)
    src/platform/            # windows.rs, macos.rs, linux.rs, mod.rs
  blood-core/                # Standalone Blood v0.0.24.0 package (6 @export functions, 5 tests)
  .github/workflows/ci.yml   # Windows GNU, macOS, and Linux CI definitions
  THIRD_PARTY_NOTICES.md     # Verified dependency and asset license notices
  ARCHITECTURE.md            # Crate boundaries, Blood probe evidence, and platform status
```

## Build & Test (Windows GNU)

```sh
cargo test --workspace --target x86_64-pc-windows-gnu
cargo build --release --workspace --target x86_64-pc-windows-gnu
```

Verified result on `rustc 1.101.0` (`x86_64-pc-windows-gnu`): **110 passed, 0 failed** (`hasp-core`: 93 passed, `hasp-app`: 17 passed).

## Blood v0.0.24.0 Status

`blood-core/` passes `blood check` (`ok: check`, exit 0). Static library emission for Windows GNU is not supported by Blood v0.0.24.0 (`--staticlib` supports arm64 Apple and Linux ELF targets only), and `blood test` / `cdylib` require MSVC/Windows SDK libraries not present on this machine. The active Windows runtime therefore runs pure Rust. See [blood-core/README.md](blood-core/README.md) for exact command outputs.
