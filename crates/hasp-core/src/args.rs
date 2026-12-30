//! CLI argument parsing following the rustyfiles add-on contract.
//! Portions adapted from mrpicker (c) 2026 MrNizzy, MIT.

use crate::look::Theme;
use std::ffi::OsString;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Open,
    Pick,
    Measure,
    Zoom,
    Pin,
    Launch,
    Settings,
    Onboarding,
    Resident,
    Quit,
    Uninstall { purge: bool },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedArgs {
    pub command: Command,
    pub theme: Option<Theme>,
    pub lang: Option<String>,
    pub tab: Option<String>,
}

impl Default for ParsedArgs {
    fn default() -> Self {
        Self {
            command: Command::Open,
            theme: None,
            lang: None,
            tab: None,
        }
    }
}

pub fn parse_args<I>(args: I) -> ParsedArgs
where
    I: IntoIterator<Item = OsString>,
{
    let mut out = ParsedArgs::default();
    let mut uninstall = false;
    let mut purge = false;
    let mut iter = args.into_iter();
    while let Some(raw) = iter.next() {
        let s = raw.to_string_lossy();
        match s.as_ref() {
            "--pick" => out.command = Command::Pick,
            "--measure" | "--ruler" => out.command = Command::Measure,
            "--zoom" | "--hyperzoom" => out.command = Command::Zoom,
            "--pin" | "--snag" => out.command = Command::Pin,
            "--launch" | "--launcher" => out.command = Command::Launch,
            "--settings" => out.command = Command::Settings,
            "--onboarding" | "--welcome" => out.command = Command::Onboarding,
            "--tab" => {
                if let Some(v) = iter.next() {
                    let val = v.to_string_lossy().trim().to_ascii_lowercase();
                    if !val.is_empty() {
                        out.tab = Some(val);
                    }
                }
            }
            "--resident" => out.command = Command::Resident,
            "--quit" => out.command = Command::Quit,
            "--uninstall" => uninstall = true,
            "--purge" => purge = true,
            "--theme" => {
                if let Some(v) = iter.next() {
                    out.theme = Theme::parse(&v.to_string_lossy());
                }
            }
            "--lang" => {
                if let Some(v) = iter.next() {
                    let val = v.to_string_lossy().trim().to_string();
                    if !val.is_empty() {
                        out.lang = Some(val);
                    }
                }
            }
            other => {
                if let Some(v) = other.strip_prefix("--theme=") {
                    out.theme = Theme::parse(v);
                } else if let Some(v) = other.strip_prefix("--lang=") {
                    let val = v.trim();
                    if !val.is_empty() {
                        out.lang = Some(val.to_string());
                    }
                }
                // Unknown arguments are ignored per rustyfiles add-on contract.
            }
        }
    }
    if uninstall {
        out.command = Command::Uninstall { purge };
    }
    out
}

pub fn pack_version(version: &str) -> u32 {
    let mut parts = version.split('.').map(|p| p.parse::<u32>().unwrap_or(0));
    let major = parts.next().unwrap_or(0).min(1023);
    let minor = parts.next().unwrap_or(0).min(1023);
    let patch = parts.next().unwrap_or(0).min(4095);
    (major << 22) | (minor << 12) | patch
}

pub fn current_packed_version() -> u32 {
    pack_version(env!("CARGO_PKG_VERSION"))
}
