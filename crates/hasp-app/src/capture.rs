//! Virtual-desktop BGRA capture and per-monitor DPI queries.
//! Fixes mrpicker's unchecked SelectObject return value.
//! Portions adapted from mrpicker (c) 2026 MrNizzy, MIT.

use crate::color_core::Rgb;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VirtualScreen {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl VirtualScreen {
    pub fn new(x: i32, y: i32, width: i32, height: i32) -> Option<Self> {
        if width > 0 && height > 0 {
            Some(Self { x, y, width, height })
        } else {
            None
        }
    }

    pub fn right(&self) -> i32 {
        self.x.saturating_add(self.width)
    }

    pub fn bottom(&self) -> i32 {
        self.y.saturating_add(self.height)
    }

    pub fn byte_len(&self) -> Option<usize> {
        usize::try_from(self.width)
            .ok()?
            .checked_mul(usize::try_from(self.height).ok()?)?
            .checked_mul(4)
    }

    pub fn bgra_offset(&self, x: i32, y: i32) -> Option<usize> {
        if x < self.x || y < self.y || x >= self.right() || y >= self.bottom() {
            return None;
        }
        let col = usize::try_from(x.checked_sub(self.x)?).ok()?;
        let row = usize::try_from(y.checked_sub(self.y)?).ok()?;
        row.checked_mul(usize::try_from(self.width).ok()?)?
            .checked_add(col)?
            .checked_mul(4)
    }
}

#[cfg(windows)]
pub fn current_virtual_screen() -> Option<VirtualScreen> {
    use windows::Win32::UI::WindowsAndMessaging::{
        GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
        SM_YVIRTUALSCREEN,
    };
    unsafe {
        VirtualScreen::new(
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN),
            GetSystemMetrics(SM_CYVIRTUALSCREEN),
        )
    }
}

#[cfg(windows)]
pub fn dpi_at_point(x: i32, y: i32) -> u32 {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromPoint};
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};

    unsafe {
        let mon = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let mut dx = 96u32;
        let mut dy = 96u32;
        if GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy).is_ok() && dx > 0 {
            dx
        } else {
            96
        }
    }
}

#[derive(Debug, Clone)]
pub struct Frame {
    pub screen: VirtualScreen,
    pub bytes: Vec<u8>,
}

impl Frame {
    pub fn sample(&self, x: i32, y: i32) -> Rgb {
        let Some(off) = self.screen.bgra_offset(x, y) else {
            return Rgb::BLACK;
        };
        if off + 4 > self.bytes.len() {
            return Rgb::BLACK;
        }
        Rgb::new(self.bytes[off + 2], self.bytes[off + 1], self.bytes[off])
    }
}

#[cfg(windows)]
pub fn capture_virtual_screen() -> Result<Frame, String> {
    use windows::Win32::Foundation::{HANDLE, HWND};
    use windows::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CAPTUREBLT, CreateCompatibleDC,
        CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, HDC, HGDIOBJ,
        ReleaseDC, ROP_CODE, SRCCOPY, SelectObject,
    };

    let screen = current_virtual_screen().ok_or_else(|| "invalid virtual screen".to_string())?;
    let len = screen.byte_len().ok_or_else(|| "virtual screen size overflow".to_string())?;

    struct ScreenDc(HDC);
    impl Drop for ScreenDc {
        fn drop(&mut self) {
            unsafe {
                ReleaseDC(HWND::default(), self.0);
            }
        }
    }
    struct MemDc(HDC);
    impl Drop for MemDc {
        fn drop(&mut self) {
            unsafe {
                let _ = DeleteDC(self.0);
            }
        }
    }
    struct DibGuard {
        hdc: HDC,
        bmp: HGDIOBJ,
        old: HGDIOBJ,
    }
    impl Drop for DibGuard {
        fn drop(&mut self) {
            unsafe {
                SelectObject(self.hdc, self.old);
                let _ = DeleteObject(self.bmp);
            }
        }
    }

    let sdc_raw = unsafe { GetDC(HWND::default()) };
    if sdc_raw.0.is_null() {
        return Err("GetDC failed".into());
    }
    let sdc = ScreenDc(sdc_raw);

    let mdc_raw = unsafe { CreateCompatibleDC(sdc.0) };
    if mdc_raw.0.is_null() {
        return Err("CreateCompatibleDC failed".into());
    }
    let mdc = MemDc(mdc_raw);

    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: screen.width,
            biHeight: -screen.height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };

    let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
    let bmp = unsafe {
        CreateDIBSection(mdc.0, &info, DIB_RGB_COLORS, &mut bits, HANDLE::default(), 0)
    }
    .map_err(|e| format!("CreateDIBSection failed: {e}"))?;
    if bits.is_null() {
        unsafe {
            let _ = DeleteObject(HGDIOBJ(bmp.0));
        }
        return Err("CreateDIBSection returned null bits".into());
    }

    let old = unsafe { SelectObject(mdc.0, bmp) };
    // Check SelectObject error (null or HGDI_ERROR = -1).
    if old.0.is_null() || old.0 as isize == -1 {
        unsafe {
            let _ = DeleteObject(HGDIOBJ(bmp.0));
        }
        return Err("SelectObject failed".into());
    }
    let _dib = DibGuard { hdc: mdc.0, bmp: HGDIOBJ(bmp.0), old };

    let rop = ROP_CODE(SRCCOPY.0 | CAPTUREBLT.0);
    unsafe {
        BitBlt(mdc.0, 0, 0, screen.width, screen.height, sdc.0, screen.x, screen.y, rop)
    }
    .map_err(|e| format!("BitBlt failed: {e}"))?;

    let mut bytes = vec![0u8; len];
    unsafe {
        std::ptr::copy_nonoverlapping(bits as *const u8, bytes.as_mut_ptr(), len);
    }
    Ok(Frame { screen, bytes })
}

#[cfg(not(windows))]
pub fn capture_virtual_screen() -> Result<Frame, String> {
    Err("unsupported platform".into())
}
