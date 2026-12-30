# Third-Party Notices (`hasp`)

`hasp-core` has **zero** external Cargo dependencies (pure Rust `std`, including zero-dep `toml_mini` and `json_mini`).
`hasp-app` depends only on `hasp-core` plus target-gated platform bindings:
- Windows (`cfg(windows)`): `windows` `0.58.0` (19 Win32 features, including `Win32_Security`).
- Linux (`cfg(target_os = "linux")`): `x11rb` `0.13.2` (`default-features = false`, pure Rust X11 protocol).
- macOS (`cfg(target_os = "macos")`): zero external Cargo crates (direct FFI to Apple `CoreGraphics`, `CoreFoundation`, and `ApplicationServices` system frameworks).

## Summary

- **Copyleft licenses (GPL, AGPL, LGPL, SSPL):** None.
- **Other restrictive license terms:** `DavidHDev/react-bits` (`<Crosshair />` ported into `overlay_ruler.rs`) uses **MIT + Commons Clause License Condition v1.0** (`Copyright (c) 2026 David Haz`). Use inside an end-user app like `hasp` is permitted; redistributing the components themselves as a standalone library, bundle, or ported version is restricted.
- **Apache-2.0 `NOTICE` files:** None present in the cached crate directories.

## Verified Upstream Dependencies & Adapted Code

| Item | Version / Scope | License | Copyright / Upstream |
| :--- | :--- | :--- | :--- |
| `windows` family (`windows`, `windows-core`, `windows-implement`, `windows-interface`, `windows-result`, `windows-strings`, `windows-targets`, `windows_*`) | `0.58.0` / `0.52.6` (Windows only) | `MIT OR Apache-2.0` | `Copyright (c) Microsoft Corporation.` |
| `proc-macro2` | `1.0.113` (build-time dep of `windows`) | `MIT OR Apache-2.0` | `David Tolnay; Alex Crichton` |
| `quote` | `1.0.47` (build-time dep of `windows`) | `MIT OR Apache-2.0` | `David Tolnay` |
| `syn` | `2.0.119` (build-time dep of `windows`) | `MIT OR Apache-2.0` | `David Tolnay` |
| `unicode-ident` | `1.0.27` (build-time dep of `windows`) | `(MIT OR Apache-2.0) AND Unicode-3.0` | `Unicode, Inc.; David Tolnay` |
| `x11rb` | `0.13.2` (Linux only, pure Rust) | `MIT OR Apache-2.0` | `psychon/x11rb` contributors |
| `x11rb-protocol` | `0.13.2` (Linux only, dep of `x11rb`) | `MIT OR Apache-2.0` | `psychon/x11rb` contributors |
| `gethostname` | `1.1.0` (Linux only, dep of `x11rb`) | `Apache-2.0` | `Sebastian Wiesner` (`swsnr/gethostname.rs`) |
| `rustix` | `1.1.7` (Linux only, dep of `x11rb`) | `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT` | `Bytecode Alliance` (`bytecodealliance/rustix`) |
| `bitflags` | `2.13.3` (Linux only, dep of `rustix`) | `MIT OR Apache-2.0` | `bitflags` contributors |
| `errno` | `0.3.15` (Linux only, dep of `rustix`) | `MIT OR Apache-2.0` | `Chris Wong` (`lambda-fairy/rust-errno`) |
| `libc` | `0.2.192` (Linux only, dep of `gethostname`) | `MIT OR Apache-2.0` | `The Rust Project Developers` |
| `linux-raw-sys` | `0.12.1` (Linux only, dep of `rustix`) | `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT` | `Dan Gohman` (`sunfishcode/linux-raw-sys`) |
| `mrpicker` | Adapted Win32 helpers | `MIT License` | `Copyright (c) 2026 MrNizzy` |
| React Bits `<Crosshair />` | Ported in `overlay_ruler.rs` | `MIT + Commons Clause License Condition v1.0` | `Copyright (c) 2026 David Haz` |
| First-party assets (`assets/*`) | App icons & screenshots | `MIT License` | `Copyright (c) 2026 toolbx+ / hasp contributors` |
