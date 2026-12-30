# Third-Party Notices (`hasp-gemini`)

`hasp-core` has **zero** external Cargo dependencies (pure Rust `std`, including zero-dep `toml_mini` and `json_mini`).
`hasp-app` depends only on `hasp-core` and, on Windows (`cfg(windows)`), `windows` `0.58.0` (19 Win32 features, including `Win32_Security`; `serde`, `serde_json`, `toml`, and `toml_edit` were completely removed).

## Summary

- **Copyleft licenses (GPL, AGPL, LGPL, SSPL):** None.
- **Other restrictive license terms:** `DavidHDev/react-bits` (`<Crosshair />` ported into `overlay_ruler.rs`) uses **MIT + Commons Clause License Condition v1.0** (`Copyright (c) 2026 David Haz`). Use inside an end-user app like `hasp` is permitted; redistributing the components themselves as a standalone library, bundle, or ported version is restricted.
- **Apache-2.0 `NOTICE` files:** None present in the cached crate directories.

## Verified Upstream Dependencies & Adapted Code

| Item | Version / Scope | License | Copyright |
| :--- | :--- | :--- | :--- |
| `windows` family (`windows`, `windows-core`, `windows-implement`, `windows-interface`, `windows-result`, `windows-strings`, `windows-targets`, `windows_*`) | `0.58.0` / `0.52.6` (Windows only) | `MIT OR Apache-2.0` | `Copyright (c) Microsoft Corporation.` |
| `proc-macro2` | `1.0.113` (build-time dep of `windows`) | `MIT OR Apache-2.0` | Omitted in upstream `LICENSE-MIT`; Cargo `authors`: `David Tolnay <dtolnay@gmail.com>; Alex Crichton <alex@alexcrichton.com>` |
| `quote` | `1.0.47` (build-time dep of `windows`) | `MIT OR Apache-2.0` | Omitted in upstream `LICENSE-MIT`; Cargo `authors`: `David Tolnay <dtolnay@gmail.com>` |
| `syn` | `2.0.119` (build-time dep of `windows`) | `MIT OR Apache-2.0` | Omitted in upstream `LICENSE-MIT`; Cargo `authors`: `David Tolnay <dtolnay@gmail.com>` |
| `unicode-ident` | `1.0.27` (build-time dep of `windows`) | `(MIT OR Apache-2.0) AND Unicode-3.0` | Unicode data: `Copyright (c) 1991-2023 Unicode, Inc.`; crate code `LICENSE-MIT` omits holder line; Cargo `authors`: `David Tolnay <dtolnay@gmail.com>` |
| `mrpicker` | Adapted Win32 helpers | `MIT License` | `Copyright (c) 2026 MrNizzy` |
| React Bits `<Crosshair />` | Ported in `overlay_ruler.rs` | `MIT + Commons Clause License Condition v1.0` | `Copyright (c) 2026 David Haz` |
| First-party assets (`assets/*`) | App icons & screenshots | `MIT License` | `Copyright (c) 2026 toolbx+ / hasp contributors` |

See `C:\Users\youce\OneDrive\Desktop\toolbx-plus\THIRD_PARTY_NOTICES.md` for full verbatim MIT, Apache-2.0, Unicode-3.0, and MIT + Commons Clause v1.0 license texts.
