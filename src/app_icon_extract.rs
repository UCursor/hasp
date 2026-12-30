//! Real native Windows app & folder icon extraction (`SHGetFileInfoW`) with RAII cache.

#[cfg(windows)]
pub mod win {
    use std::collections::HashMap;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Gdi::HDC;
    use windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES;
    use windows::Win32::UI::Shell::{
        SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGetFileInfoW,
    };
    use windows::Win32::UI::WindowsAndMessaging::{DI_NORMAL, DestroyIcon, DrawIconEx, HICON};
    use windows::core::PCWSTR;

    pub struct IconCache {
        map: HashMap<String, Option<HICON>>,
    }

    impl IconCache {
        pub fn new() -> Self {
            Self { map: HashMap::new() }
        }

        pub fn has_icon(&mut self, path: &str) -> bool {
            let expanded = crate::launch_spec::expand_env_vars(path, |v| std::env::var(v).ok());
            let key = expanded.to_ascii_lowercase();
            let hicon = *self.map.entry(key).or_insert_with(|| extract_icon(&expanded));
            hicon.is_some_and(|h| !h.0.is_null())
        }

        pub fn draw(&mut self, hdc: HDC, path: &str, x: i32, y: i32, size: i32) -> bool {
            let expanded = crate::launch_spec::expand_env_vars(path, |v| std::env::var(v).ok());
            let key = expanded.to_ascii_lowercase();
            let hicon = *self.map.entry(key).or_insert_with(|| extract_icon(&expanded));
            if let Some(h) = hicon
                && !h.0.is_null()
            {
                unsafe {
                    let _ = DrawIconEx(hdc, x, y, h, size, size, 0, None, DI_NORMAL);
                }
                return true;
            }
            let _ = HWND::default();
            false
        }
    }

    impl Drop for IconCache {
        fn drop(&mut self) {
            for (_, v) in self.map.drain() {
                if let Some(h) = v
                    && !h.0.is_null()
                {
                    unsafe {
                        let _ = DestroyIcon(h);
                    }
                }
            }
        }
    }

    fn extract_icon(path: &str) -> Option<HICON> {
        let trimmed = path.trim();
        if trimmed.is_empty()
            || trimmed.len() > 260
            || trimmed.contains('\0')
            || trimmed.starts_with(r"\\")
        {
            return None;
        }
        let w: Vec<u16> = trimmed.encode_utf16().chain(std::iter::once(0)).collect();
        let mut info = SHFILEINFOW::default();
        let res = unsafe {
            SHGetFileInfoW(
                PCWSTR(w.as_ptr()),
                FILE_FLAGS_AND_ATTRIBUTES(0),
                Some(&mut info),
                std::mem::size_of::<SHFILEINFOW>() as u32,
                SHGFI_ICON | SHGFI_LARGEICON,
            )
        };
        if res != 0 && !info.hIcon.0.is_null() {
            Some(info.hIcon)
        } else {
            None
        }
    }
}
