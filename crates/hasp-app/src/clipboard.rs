//! Clipboard CF_UNICODETEXT writer with bounded OpenClipboard retries.
//! Portions adapted from mrpicker (c) 2026 MrNizzy, MIT.

use std::fmt;

pub const MAX_OPEN_ATTEMPTS: u32 = 5;
pub const RETRY_DELAY_MS: u32 = 25;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClipboardError {
    OpenFailed { attempts: u32, code: u32 },
    EmptyFailed(u32),
    AllocateFailed(u32),
    LockFailed,
    SetFailed(u32),
    #[allow(dead_code)]
    Unsupported,
}

impl fmt::Display for ClipboardError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ClipboardError::OpenFailed { attempts, code } => {
                write!(f, "clipboard busy after {attempts} tries (error {code})")
            }
            ClipboardError::EmptyFailed(code) => write!(f, "EmptyClipboard failed (error {code})"),
            ClipboardError::AllocateFailed(code) => write!(f, "GlobalAlloc failed (error {code})"),
            ClipboardError::LockFailed => f.write_str("GlobalLock failed"),
            ClipboardError::SetFailed(code) => write!(f, "SetClipboardData failed (error {code})"),
            ClipboardError::Unsupported => f.write_str("clipboard unsupported on this platform"),
        }
    }
}

impl std::error::Error for ClipboardError {}

#[cfg(windows)]
#[allow(unused_imports)]
pub use platform::{read_text, write_text};

#[cfg(not(windows))]
pub fn write_text(_text: &str) -> Result<(), ClipboardError> {
    Err(ClipboardError::Unsupported)
}
#[cfg(not(windows))]
pub fn read_text() -> Result<String, ClipboardError> {
    Err(ClipboardError::Unsupported)
}

#[cfg(windows)]
mod platform {
    use super::{ClipboardError, MAX_OPEN_ATTEMPTS, RETRY_DELAY_MS};
    use std::time::Duration;
    use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND};
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData,
    };
    use windows::Win32::System::Memory::{
        GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock,
    };

    const CF_UNICODETEXT: u32 = 13;

    struct ClipboardGuard;
    impl Drop for ClipboardGuard {
        fn drop(&mut self) {
            unsafe {
                let _ = CloseClipboard();
            }
        }
    }

    struct GlobalMem {
        handle: HGLOBAL,
        locked: bool,
        owned: bool,
    }
    impl Drop for GlobalMem {
        fn drop(&mut self) {
            if self.locked {
                unsafe {
                    let _ = GlobalUnlock(self.handle);
                }
            }
            if self.owned {
                unsafe {
                    let _ = GlobalFree(self.handle);
                }
            }
        }
    }

    fn open_clipboard() -> Result<(), ClipboardError> {
        let mut last_code = 0u32;
        for attempt in 0..MAX_OPEN_ATTEMPTS {
            match unsafe { OpenClipboard(HWND::default()) } {
                Ok(()) => return Ok(()),
                Err(e) => {
                    last_code = e.code().0 as u32;
                    if attempt + 1 < MAX_OPEN_ATTEMPTS {
                        std::thread::sleep(Duration::from_millis(u64::from(RETRY_DELAY_MS)));
                    }
                }
            }
        }
        Err(ClipboardError::OpenFailed {
            attempts: MAX_OPEN_ATTEMPTS,
            code: last_code,
        })
    }

    pub fn write_text(text: &str) -> Result<(), ClipboardError> {
        open_clipboard()?;
        let _cb = ClipboardGuard;
        unsafe { EmptyClipboard() }
            .map_err(|e| ClipboardError::EmptyFailed(e.code().0 as u32))?;

        let mut wide: Vec<u16> = text.encode_utf16().collect();
        wide.push(0);
        let bytes = wide.len() * std::mem::size_of::<u16>();
        let handle = unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes) }
            .map_err(|e| ClipboardError::AllocateFailed(e.code().0 as u32))?;
        let mut mem = GlobalMem { handle, locked: false, owned: true };
        let ptr = unsafe { GlobalLock(mem.handle) } as *mut u16;
        if ptr.is_null() {
            return Err(ClipboardError::LockFailed);
        }
        mem.locked = true;
        unsafe {
            std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
            let _ = GlobalUnlock(mem.handle);
        }
        mem.locked = false;

        match unsafe { SetClipboardData(CF_UNICODETEXT, HANDLE(mem.handle.0)) } {
            Ok(_) => {
                mem.owned = false;
                Ok(())
            }
            Err(e) => Err(ClipboardError::SetFailed(e.code().0 as u32)),
        }
    }

    #[allow(dead_code)]
    pub fn read_text() -> Result<String, ClipboardError> {
        open_clipboard()?;
        let _cb = ClipboardGuard;
        let handle = unsafe { GetClipboardData(CF_UNICODETEXT) }
            .map_err(|e| ClipboardError::SetFailed(e.code().0 as u32))?;
        let hg = HGLOBAL(handle.0);
        let bytes = unsafe { GlobalSize(hg) };
        if bytes < 2 {
            return Ok(String::new());
        }
        let ptr = unsafe { GlobalLock(hg) } as *const u16;
        if ptr.is_null() {
            return Err(ClipboardError::LockFailed);
        }
        let units = bytes / 2;
        let slice = unsafe { std::slice::from_raw_parts(ptr, units) };
        let len = slice.iter().position(|&u| u == 0).unwrap_or(units);
        let text = String::from_utf16_lossy(&slice[..len]);
        unsafe { let _ = GlobalUnlock(hg); }
        Ok(text)
    }
}
