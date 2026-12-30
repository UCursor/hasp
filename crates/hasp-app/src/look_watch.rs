//! Zero-idle-CPU watcher for rustyfiles `look.json` using `ReadDirectoryChangesW`.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;

#[cfg(windows)]
pub struct LookWatcher {
    stop: Arc<AtomicBool>,
    stop_event: usize,
    thread: Option<JoinHandle<()>>,
}

#[cfg(windows)]
impl LookWatcher {
    pub fn spawn(
        look_path: PathBuf,
        hwnd_raw: isize,
        notify_msg: u32,
    ) -> Option<Self> {
        use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
        use windows::Win32::Storage::FileSystem::{
            CreateFileW, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OVERLAPPED, FILE_LIST_DIRECTORY,
            FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_SHARE_DELETE,
            FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING, ReadDirectoryChangesW,
        };
        use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
        use windows::Win32::System::Threading::{
            CreateEventW, ResetEvent, SetEvent, WaitForMultipleObjects,
        };
        use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
        use windows::core::PCWSTR;

        let dir = look_path.parent()?.to_path_buf();
        let file_name = look_path.file_name()?.to_string_lossy().to_ascii_lowercase();

        let stop_event = unsafe { CreateEventW(None, true, false, PCWSTR::null()) }.ok()?;
        let stop_raw = stop_event.0 as usize;
        let stop = Arc::new(AtomicBool::new(false));
        let stop_bg = Arc::clone(&stop);

        let handle = std::thread::Builder::new()
            .name("toolbx-look-watch".into())
            .spawn(move || {
                let dir_w: Vec<u16> = dir
                    .as_os_str()
                    .to_string_lossy()
                    .encode_utf16()
                    .chain(std::iter::once(0))
                    .collect();
                let dir_handle = match unsafe {
                    CreateFileW(
                        PCWSTR(dir_w.as_ptr()),
                        FILE_LIST_DIRECTORY.0,
                        FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                        None,
                        OPEN_EXISTING,
                        FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED,
                        HANDLE::default(),
                    )
                } {
                    Ok(h) => h,
                    Err(_) => return,
                };
                let io_event = match unsafe { CreateEventW(None, true, false, PCWSTR::null()) } {
                    Ok(e) => e,
                    Err(_) => {
                        unsafe {
                            let _ = CloseHandle(dir_handle);
                        }
                        return;
                    }
                };

                let mut buf = vec![0u8; 4096];
                let stop_h = HANDLE(stop_raw as *mut core::ffi::c_void);
                let mut last_bytes: Option<Vec<u8>> = std::fs::read(&look_path).ok();

                while !stop_bg.load(Ordering::Acquire) {
                    unsafe {
                        let _ = ResetEvent(io_event);
                    }
                    let mut overlapped = OVERLAPPED::default();
                    overlapped.hEvent = io_event;
                    let mut bytes = 0u32;
                    let issued = unsafe {
                        ReadDirectoryChangesW(
                            dir_handle,
                            buf.as_mut_ptr() as *mut core::ffi::c_void,
                            buf.len() as u32,
                            false,
                            FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_LAST_WRITE,
                            Some(&mut bytes),
                            Some(&mut overlapped),
                            None,
                        )
                    };
                    if issued.is_err() {
                        break;
                    }
                    let wait = unsafe {
                        WaitForMultipleObjects(&[stop_h, io_event], false, u32::MAX)
                    };
                    if wait == WAIT_OBJECT_0 || stop_bg.load(Ordering::Acquire) {
                        unsafe {
                            let _ = CancelIoEx(dir_handle, Some(&overlapped));
                        }
                        break;
                    }
                    let mut transferred = 0u32;
                    if unsafe { GetOverlappedResult(dir_handle, &overlapped, &mut transferred, false) }
                        .is_err()
                    {
                        continue;
                    }

                    // Filter quickly for look.json (or its atomic temp rename target).
                    let relevant = transferred == 0
                        || String::from_utf16_lossy(unsafe {
                            std::slice::from_raw_parts(
                                buf.as_ptr() as *const u16,
                                (transferred as usize / 2).min(buf.len() / 2),
                            )
                        })
                        .to_ascii_lowercase()
                        .contains(&file_name);

                    if relevant {
                        // Brief debounce for atomic rename replacement.
                        std::thread::sleep(std::time::Duration::from_millis(120));
                        if stop_bg.load(Ordering::Acquire) {
                            break;
                        }
                        let cur = std::fs::read(&look_path).ok();
                        if cur != last_bytes {
                            last_bytes = cur;
                            let hwnd = windows::Win32::Foundation::HWND(hwnd_raw as *mut core::ffi::c_void);
                            unsafe {
                                let _ = PostMessageW(
                                    hwnd,
                                    notify_msg,
                                    windows::Win32::Foundation::WPARAM(0),
                                    windows::Win32::Foundation::LPARAM(0),
                                );
                            }
                        }
                    }
                }

                unsafe {
                    let _ = CloseHandle(io_event);
                    let _ = CloseHandle(dir_handle);
                    let _ = SetEvent(stop_h);
                }
            })
            .ok()?;

        Some(Self {
            stop,
            stop_event: stop_raw,
            thread: Some(handle),
        })
    }
}

#[cfg(windows)]
impl Drop for LookWatcher {
    fn drop(&mut self) {
        use windows::Win32::Foundation::{CloseHandle, HANDLE};
        use windows::Win32::System::Threading::SetEvent;

        self.stop.store(true, Ordering::Release);
        let h = HANDLE(self.stop_event as *mut core::ffi::c_void);
        unsafe {
            let _ = SetEvent(h);
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        unsafe {
            let _ = CloseHandle(h);
        }
    }
}

#[cfg(not(windows))]
pub struct LookWatcher;
#[cfg(not(windows))]
impl LookWatcher {
    pub fn spawn(_look_path: PathBuf, _hwnd_raw: isize, _notify_msg: u32) -> Option<Self> {
        None
    }
}
