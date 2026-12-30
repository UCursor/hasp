//! HKCU Run autostart management and safe uninstall cleanup.
//! Portions adapted from mrpicker (c) 2026 MrNizzy, MIT.

use std::fmt;

pub const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
pub const RUN_VALUE_NAME: &str = "toolbx-plus";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutostartError {
    pub operation: &'static str,
    pub code: u32,
}

impl fmt::Display for AutostartError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "autostart {} failed (error {})", self.operation, self.code)
    }
}

impl std::error::Error for AutostartError {}

#[cfg(windows)]
pub use platform::{forget_inside, is_on, set};

#[cfg(windows)]
mod platform {
    use super::{AutostartError, RUN_KEY, RUN_VALUE_NAME};
    use crate::layout::{Layout, format_run_value, run_value_inside};
    use std::path::Path;
    use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ,
        RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW,
        RegSetValueExW,
    };
    use windows::core::PCWSTR;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    struct KeyGuard(HKEY);
    impl Drop for KeyGuard {
        fn drop(&mut self) {
            unsafe {
                let _ = RegCloseKey(self.0);
            }
        }
    }

    fn read_value() -> Result<Option<String>, AutostartError> {
        let sub = wide(RUN_KEY);
        let name = wide(RUN_VALUE_NAME);
        let mut hkey = HKEY::default();
        let st = unsafe {
            RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(sub.as_ptr()), 0, KEY_QUERY_VALUE, &mut hkey)
        };
        if st == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        if st != ERROR_SUCCESS {
            return Err(AutostartError { operation: "open key", code: st.0 });
        }
        let _guard = KeyGuard(hkey);

        let mut size = 0u32;
        let st = unsafe {
            RegQueryValueExW(hkey, PCWSTR(name.as_ptr()), None, None, None, Some(&mut size))
        };
        if st == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        if st != ERROR_SUCCESS {
            return Err(AutostartError { operation: "query size", code: st.0 });
        }

        let mut buf = vec![0u16; (size as usize).div_ceil(2).max(1)];
        let mut actual = size;
        let st = unsafe {
            RegQueryValueExW(
                hkey,
                PCWSTR(name.as_ptr()),
                None,
                None,
                Some(buf.as_mut_ptr() as *mut u8),
                Some(&mut actual),
            )
        };
        if st != ERROR_SUCCESS {
            return Err(AutostartError { operation: "query value", code: st.0 });
        }
        let units = (actual as usize / 2).min(buf.len());
        let mut text = String::from_utf16_lossy(&buf[..units]);
        while text.ends_with('\0') {
            text.pop();
        }
        Ok(Some(text))
    }

    fn write_value(cmd: Option<&str>) -> Result<bool, AutostartError> {
        let sub = wide(RUN_KEY);
        let name = wide(RUN_VALUE_NAME);
        match cmd {
            Some(cmd) => {
                let mut hkey = HKEY::default();
                let st = unsafe {
                    RegCreateKeyExW(
                        HKEY_CURRENT_USER,
                        PCWSTR(sub.as_ptr()),
                        0,
                        PCWSTR::null(),
                        REG_OPTION_NON_VOLATILE,
                        KEY_SET_VALUE,
                        None,
                        &mut hkey,
                        None,
                    )
                };
                if st != ERROR_SUCCESS {
                    return Err(AutostartError { operation: "create key", code: st.0 });
                }
                let _guard = KeyGuard(hkey);
                let data = wide(cmd);
                let bytes = unsafe {
                    std::slice::from_raw_parts(data.as_ptr() as *const u8, data.len() * 2)
                };
                let st = unsafe {
                    RegSetValueExW(hkey, PCWSTR(name.as_ptr()), 0, REG_SZ, Some(bytes))
                };
                if st != ERROR_SUCCESS {
                    return Err(AutostartError { operation: "set value", code: st.0 });
                }
                Ok(true)
            }
            None => {
                let mut hkey = HKEY::default();
                let st = unsafe {
                    RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(sub.as_ptr()), 0, KEY_SET_VALUE, &mut hkey)
                };
                if st == ERROR_FILE_NOT_FOUND {
                    return Ok(false);
                }
                if st != ERROR_SUCCESS {
                    return Err(AutostartError { operation: "open key", code: st.0 });
                }
                let _guard = KeyGuard(hkey);
                let st = unsafe { RegDeleteValueW(hkey, PCWSTR(name.as_ptr())) };
                if st == ERROR_FILE_NOT_FOUND {
                    return Ok(false);
                }
                if st != ERROR_SUCCESS {
                    return Err(AutostartError { operation: "delete value", code: st.0 });
                }
                Ok(true)
            }
        }
    }

    pub fn is_on() -> bool {
        matches!(read_value(), Ok(Some(_)))
    }

    pub fn set(on: bool) -> Result<(), AutostartError> {
        if !on {
            let _ = write_value(None)?;
            return Ok(());
        }
        let exe = std::env::current_exe().map_err(|e| AutostartError {
            operation: "current_exe",
            code: e.raw_os_error().unwrap_or(0) as u32,
        })?;
        let layout = Layout::detect(&exe);
        let target = layout.run_target(&exe);
        let cmd = format_run_value(&target, &["--resident"]);
        let _ = write_value(Some(&cmd))?;
        Ok(())
    }

    pub fn forget_inside(root: &Path) -> Result<bool, AutostartError> {
        let existing = read_value()?;
        if !existing.as_deref().is_some_and(|v| run_value_inside(v, root)) {
            return Ok(false);
        }
        write_value(None)
    }
}

#[cfg(not(windows))]
pub fn is_on() -> bool {
    false
}
#[cfg(not(windows))]
pub fn set(_on: bool) -> Result<(), AutostartError> {
    Ok(())
}
#[cfg(not(windows))]
pub fn forget_inside(_root: &Path) -> Result<bool, AutostartError> {
    Ok(false)
}
