//! Safe native Windows app / folder / URL launcher (no shell concatenation for executables).

use crate::launch_spec::{LaunchEntry, LaunchKind, expand_env_vars, resolve_target, validate_entry};
use std::path::Path;

pub fn execute_entry(entry: &LaunchEntry) -> Result<(), String> {
    validate_entry(entry).map_err(|e| e.to_string())?;
    let target = resolve_target(entry, |var| std::env::var(var).ok());

    match entry.kind {
        LaunchKind::Exe => {
            let expanded_args: Vec<String> = entry
                .args
                .iter()
                .map(|a| expand_env_vars(a, |v| std::env::var(v).ok()))
                .collect();
            let expanded_wd = entry
                .working_dir
                .as_deref()
                .map(|wd| expand_env_vars(wd, |v| std::env::var(v).ok()));

            // Try direct spawn first (no shell); fall back to ShellExecuteExW for UWP aliases/PATH `.lnk`.
            let mut cmd = std::process::Command::new(&target);
            cmd.args(&expanded_args);
            if let Some(ref wd) = expanded_wd
                && !wd.is_empty()
            {
                cmd.current_dir(wd);
            } else if let Some(parent) = Path::new(&target).parent()
                && !parent.as_os_str().is_empty()
                && parent.exists()
            {
                cmd.current_dir(parent);
            }
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                // DETACHED_PROCESS prevents flashing console windows for GUI/CLI helpers.
                cmd.creation_flags(0x0000_0008);
            }
            match cmd.spawn() {
                Ok(_) => Ok(()),
                Err(_) => shell_open(&target, &expanded_args, expanded_wd.as_deref()),
            }
        }
        LaunchKind::Folder => shell_open(&target, &[], None),
        LaunchKind::Url => shell_open(&target, &[], None),
    }
}

#[cfg(windows)]
fn shell_open(target: &str, args: &[String], working_dir: Option<&str>) -> Result<(), String> {
    use windows::Win32::UI::Shell::{SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, ShellExecuteExW};
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    use windows::core::PCWSTR;

    let verb: Vec<u16> = "open".encode_utf16().chain(std::iter::once(0)).collect();
    let file_w: Vec<u16> = target.encode_utf16().chain(std::iter::once(0)).collect();
    let params_str = args
        .iter()
        .map(|a| {
            if a.contains(' ') {
                format!("\"{}\"", a.replace('"', "\\\""))
            } else {
                a.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    let params_w: Vec<u16> = params_str.encode_utf16().chain(std::iter::once(0)).collect();
    let dir_w: Option<Vec<u16>> = working_dir
        .filter(|s| !s.is_empty())
        .map(|s| s.encode_utf16().chain(std::iter::once(0)).collect());

    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC,
        lpVerb: PCWSTR(verb.as_ptr()),
        lpFile: PCWSTR(file_w.as_ptr()),
        lpParameters: if params_str.is_empty() {
            PCWSTR::null()
        } else {
            PCWSTR(params_w.as_ptr())
        },
        lpDirectory: dir_w
            .as_ref()
            .map(|d| PCWSTR(d.as_ptr()))
            .unwrap_or(PCWSTR::null()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };

    unsafe { ShellExecuteExW(&mut info) }
        .map_err(|e| format!("failed to open {target}: {e}"))
}

#[cfg(not(windows))]
fn shell_open(target: &str, _args: &[String], _working_dir: Option<&str>) -> Result<(), String> {
    Err(format!("unsupported platform to open {target}"))
}
