//! Procedural minimalist OLED monochrome `toolbx+` HICON generator.

#[cfg(windows)]
pub struct AppIcon {
    handle: windows::Win32::UI::WindowsAndMessaging::HICON,
}

#[cfg(windows)]
impl AppIcon {
    pub fn handle(&self) -> windows::Win32::UI::WindowsAndMessaging::HICON {
        self.handle
    }
}

#[cfg(windows)]
impl Drop for AppIcon {
    fn drop(&mut self) {
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::DestroyIcon(self.handle);
        }
    }
}

/// Renders a crisp pure-black OLED squircle with a 1px hairline border and monochrome `+` crosshair.
pub fn render_icon_bgra(size: i32) -> Vec<u8> {
    let mut c = crate::raster::Canvas::transparent(size, size);
    let pad = (size / 16).max(1);
    let inner = size - pad * 2;
    let r = (size as f32 * 0.24).max(2.0);
    c.fill_squircle(
        pad,
        pad,
        inner,
        inner,
        r,
        crate::color_core::Rgb::BLACK,
        Some((crate::color_core::Rgb::new(220, 220, 225), 1.2)),
    );

    // Subtle crisp crosshair `+` mark in the center.
    let cx = size as f32 / 2.0;
    let cy = size as f32 / 2.0;
    let arm = size as f32 * 0.22;
    let thick = (size as f32 * 0.085).max(1.4);
    let white = crate::color_core::Rgb::WHITE;
    c.draw_line_aa(cx - arm, cy, cx + arm, cy, thick, white, 1.0);
    c.draw_line_aa(cx, cy - arm, cx, cy + arm, thick, white, 1.0);

    // Small corner measurement tick.
    let tick = (size as f32 * 0.07).max(1.0);
    let corner_r = pad as f32 + size as f32 * 0.22;
    c.fill_circle_aa(size as f32 - corner_r, corner_r, tick, white, 0.85);

    c.into_pixels()
}

#[cfg(windows)]
const EMBEDDED_ICO: &[u8] = include_bytes!("../../../assets/toolbx-plus.ico");

#[cfg(windows)]
fn load_embedded_ico(size: i32) -> Option<windows::Win32::UI::WindowsAndMessaging::HICON> {
    use windows::Win32::UI::WindowsAndMessaging::{CreateIconFromResourceEx, LR_DEFAULTCOLOR};
    if EMBEDDED_ICO.len() < 6 {
        return None;
    }
    let count = u16::from_le_bytes([EMBEDDED_ICO[4], EMBEDDED_ICO[5]]) as usize;
    let target = size.clamp(16, 256);
    let mut best: Option<(i32, i32, usize, usize)> = None;
    for i in 0..count {
        let base = 6 + i * 16;
        if base + 16 > EMBEDDED_ICO.len() {
            break;
        }
        let w = match EMBEDDED_ICO[base] {
            0 => 256,
            v => v as i32,
        };
        let sz = u32::from_le_bytes(EMBEDDED_ICO[base + 8..base + 12].try_into().ok()?) as usize;
        let off = u32::from_le_bytes(EMBEDDED_ICO[base + 12..base + 16].try_into().ok()?) as usize;
        if off.checked_add(sz).is_none_or(|end| end > EMBEDDED_ICO.len()) {
            continue;
        }
        let diff = (w - target).abs();
        let prefer = match best {
            None => true,
            Some((bd, bw, _, _)) => diff < bd || (diff == bd && w > bw),
        };
        if prefer {
            best = Some((diff, w, off, sz));
        }
    }
    let (_, _, off, sz) = best?;
    unsafe {
        CreateIconFromResourceEx(
            &EMBEDDED_ICO[off..off + sz],
            true,
            0x0003_0000,
            target,
            target,
            LR_DEFAULTCOLOR,
        )
        .ok()
        .filter(|h| !h.0.is_null())
    }
}

#[cfg(windows)]
pub fn create_icon(size: i32) -> Option<AppIcon> {
    use windows::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPV5HEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS, DeleteObject,
        GetDC, HGDIOBJ, ReleaseDC,
    };
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateIconIndirect, HICON, ICONINFO, IMAGE_ICON, LR_LOADFROMFILE, LoadImageW,
    };
    use windows::core::PCWSTR;

    // 1. Prefer an adjacent toolbx-plus.ico / hasp.ico override if present.
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        for name in ["hasp.ico", "toolbx-plus.ico"] {
            let ico = dir.join(name);
            if ico.is_file() {
                let wide: Vec<u16> = ico.to_string_lossy().encode_utf16().chain(std::iter::once(0)).collect();
                if let Ok(h) = unsafe { LoadImageW(None, PCWSTR(wide.as_ptr()), IMAGE_ICON, size, size, LR_LOADFROMFILE) }
                    && !h.0.is_null()
                {
                    return Some(AppIcon { handle: HICON(h.0) });
                }
            }
        }
    }

    // 2. Always fall back to the real embedded hasp frosted toolbox ICO (works in bare hasp.exe too!).
    if let Some(handle) = load_embedded_ico(size) {
        return Some(AppIcon { handle });
    }

    let bgra = render_icon_bgra(size);
    let hdc = unsafe { GetDC(HWND::default()) };
    if hdc.0.is_null() {
        return None;
    }

    let header = BITMAPV5HEADER {
        bV5Size: std::mem::size_of::<BITMAPV5HEADER>() as u32,
        bV5Width: size,
        bV5Height: -size,
        bV5Planes: 1,
        bV5BitCount: 32,
        bV5Compression: BI_RGB,
        bV5RedMask: 0x00FF_0000,
        bV5GreenMask: 0x0000_FF00,
        bV5BlueMask: 0x0000_00FF,
        bV5AlphaMask: 0xFF00_0000,
        ..Default::default()
    };

    let mut bits = std::ptr::null_mut();
    let color_bmp = unsafe {
        CreateDIBSection(
            hdc,
            &header as *const _ as *const _,
            DIB_RGB_COLORS,
            &mut bits,
            windows::Win32::Foundation::HANDLE::default(),
            0,
        )
    };
    unsafe {
        ReleaseDC(HWND::default(), hdc);
    }
    let Ok(color_bmp) = color_bmp else {
        return None;
    };
    if bits.is_null() {
        unsafe {
            let _ = DeleteObject(HGDIOBJ(color_bmp.0));
        }
        return None;
    }
    unsafe {
        std::ptr::copy_nonoverlapping(bgra.as_ptr(), bits as *mut u8, bgra.len());
    }

    let mask_bytes = vec![0u8; ((size as usize + 15) / 16) * 2 * size as usize];
    let mask_bmp = unsafe { CreateBitmap(size, size, 1, 1, Some(mask_bytes.as_ptr() as *const _)) };
    let info = ICONINFO {
        fIcon: true.into(),
        xHotspot: 0,
        yHotspot: 0,
        hbmMask: mask_bmp,
        hbmColor: color_bmp,
    };
    let hicon = unsafe { CreateIconIndirect(&info) }.ok();
    unsafe {
        let _ = DeleteObject(HGDIOBJ(color_bmp.0));
        let _ = DeleteObject(HGDIOBJ(mask_bmp.0));
    }
    hicon.map(|handle| AppIcon { handle })
}
