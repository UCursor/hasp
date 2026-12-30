//! Zero-dependency pure-Rust core library for `hasp`.
//! Every module here compiles and tests identically on Windows, macOS, and Linux.

pub mod anim;
pub mod args;
pub mod cancel_bubble;
pub mod color_core;
pub mod config;
pub mod history;
pub mod hotkey_spec;
#[allow(dead_code)]
pub mod i18n;
pub mod json_mini;
pub mod launch_spec;
pub mod layout;
pub mod look;
pub mod measure;
pub mod paths;
pub mod pin_core;
pub mod raster;
pub mod shaders;
pub mod toml_mini;
