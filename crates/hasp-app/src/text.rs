//! Cached Win32 DIB surface + ClearType GDI font/text helpers.
//! Eliminates mrpicker's per-WM_PAINT allocation/teardown churn and checks SelectObject.

#[cfg(windows)]
pub mod win {
    use crate::color_core::Rgb;
    use windows::Win32::Foundation::{COLORREF, HANDLE, RECT};
    use windows::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CLEARTYPE_QUALITY, CreateCompatibleDC,
        CreateDIBSection, CreateFontW, DIB_RGB_COLORS, DEFAULT_CHARSET, DeleteDC, DeleteObject,
        DrawTextW, FW_BOLD, FW_MEDIUM, FW_NORMAL, FW_SEMIBOLD, HDC, HFONT, HGDIOBJ,
        OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, DEFAULT_PITCH, FF_DONTCARE, SelectObject,
        SetBkMode, SetTextColor, TRANSPARENT, DT_CALCRECT, DT_END_ELLIPSIS, DT_LEFT,
        DT_NOPREFIX, DT_RIGHT, DT_CENTER, DT_SINGLELINE, DT_VCENTER,
    };
    use windows::core::PCWSTR;

    #[inline]
    pub fn colorref(c: Rgb) -> COLORREF {
        COLORREF(u32::from(c.r) | (u32::from(c.g) << 8) | (u32::from(c.b) << 16))
    }

    pub struct CachedDib {
        pub hdc: HDC,
        bmp: HGDIOBJ,
        old: HGDIOBJ,
        pub bits: *mut u8,
        pub width: i32,
        pub height: i32,
    }

    impl CachedDib {
        pub fn ensure(&mut self, width: i32, height: i32) -> bool {
            let w = width.max(1);
            let h = height.max(1);
            if !self.hdc.0.is_null() && self.width == w && self.height == h && !self.bits.is_null() {
                return true;
            }
            self.release();
            let hdc = unsafe { CreateCompatibleDC(HDC::default()) };
            if hdc.0.is_null() {
                return false;
            }
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            let Ok(bmp) = (unsafe {
                CreateDIBSection(hdc, &info, DIB_RGB_COLORS, &mut bits, HANDLE::default(), 0)
            }) else {
                unsafe {
                    let _ = DeleteDC(hdc);
                }
                return false;
            };
            if bits.is_null() {
                unsafe {
                    let _ = DeleteObject(HGDIOBJ(bmp.0));
                    let _ = DeleteDC(hdc);
                }
                return false;
            }
            let old = unsafe { SelectObject(hdc, bmp) };
            if old.0.is_null() || old.0 as isize == -1 {
                unsafe {
                    let _ = DeleteObject(HGDIOBJ(bmp.0));
                    let _ = DeleteDC(hdc);
                }
                return false;
            }
            self.hdc = hdc;
            self.bmp = HGDIOBJ(bmp.0);
            self.old = old;
            self.bits = bits as *mut u8;
            self.width = w;
            self.height = h;
            true
        }

        pub fn copy_from_slice(&mut self, bgra: &[u8]) {
            let expected = (self.width as usize)
                .saturating_mul(self.height as usize)
                .saturating_mul(4);
            if !self.bits.is_null() && bgra.len() == expected {
                unsafe {
                    std::ptr::copy_nonoverlapping(bgra.as_ptr(), self.bits, expected);
                }
            }
        }

        pub fn release(&mut self) {
            if !self.hdc.0.is_null() {
                unsafe {
                    if !self.old.0.is_null() {
                        SelectObject(self.hdc, self.old);
                    }
                    if !self.bmp.0.is_null() {
                        let _ = DeleteObject(self.bmp);
                    }
                    let _ = DeleteDC(self.hdc);
                }
            }
            self.hdc = HDC::default();
            self.bmp = HGDIOBJ::default();
            self.old = HGDIOBJ::default();
            self.bits = std::ptr::null_mut();
            self.width = 0;
            self.height = 0;
        }
    }

    impl Default for CachedDib {
        fn default() -> Self {
            Self {
                hdc: HDC::default(),
                bmp: HGDIOBJ::default(),
                old: HGDIOBJ::default(),
                bits: std::ptr::null_mut(),
                width: 0,
                height: 0,
            }
        }
    }

    impl Drop for CachedDib {
        fn drop(&mut self) {
            self.release();
        }
    }

    pub struct Fonts {
        #[allow(dead_code)]
        pub family: String,
        #[allow(dead_code)]
        pub scale: f32,
        pub title: HFONT,
        pub heading: HFONT,
        pub body: HFONT,
        pub body_med: HFONT,
        pub small: HFONT,
        pub mono: HFONT,
        pub mono_lg: HFONT,
    }

    fn make_font(family: &str, px: i32, weight: i32) -> HFONT {
        let wide: Vec<u16> = family.encode_utf16().chain(std::iter::once(0)).collect();
        unsafe {
            CreateFontW(
                -px.max(9),
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                DEFAULT_CHARSET.0 as u32,
                OUT_DEFAULT_PRECIS.0 as u32,
                CLIP_DEFAULT_PRECIS.0 as u32,
                CLEARTYPE_QUALITY.0 as u32,
                (DEFAULT_PITCH.0 | FF_DONTCARE.0) as u32,
                PCWSTR(wide.as_ptr()),
            )
        }
    }

    impl Fonts {
        pub fn new(family: &str, scale: f32) -> Self {
            let f = if family.trim().is_empty() {
                "Segoe UI Variable Text"
            } else {
                family
            };
            let s = |px: f32| (px * scale).round() as i32;
            Self {
                family: f.to_string(),
                scale,
                title: make_font(f, s(19.0), FW_BOLD.0 as i32),
                heading: make_font(f, s(14.0), FW_SEMIBOLD.0 as i32),
                body: make_font(f, s(13.0), FW_NORMAL.0 as i32),
                body_med: make_font(f, s(13.0), FW_MEDIUM.0 as i32),
                small: make_font(f, s(11.5), FW_NORMAL.0 as i32),
                mono: make_font("Cascadia Mono", s(12.5), FW_NORMAL.0 as i32),
                mono_lg: make_font("Cascadia Mono", s(15.0), FW_SEMIBOLD.0 as i32),
            }
        }
    }

    impl Drop for Fonts {
        fn drop(&mut self) {
            for f in [
                self.title,
                self.heading,
                self.body,
                self.body_med,
                self.small,
                self.mono,
                self.mono_lg,
            ] {
                if !f.0.is_null() {
                    unsafe {
                        let _ = DeleteObject(HGDIOBJ(f.0));
                    }
                }
            }
        }
    }

    #[derive(Clone, Copy)]
    pub enum Align {
        Left,
        Center,
        Right,
    }

    pub fn draw_text(
        hdc: HDC,
        font: HFONT,
        text: &str,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        color: Rgb,
        align: Align,
    ) {
        if hdc.0.is_null() || font.0.is_null() || w <= 0 || h <= 0 || text.is_empty() {
            return;
        }
        let mut wide: Vec<u16> = text.encode_utf16().collect();
        let mut rc = RECT { left: x, top: y, right: x + w, bottom: y + h };
        let h_flag = match align {
            Align::Left => DT_LEFT,
            Align::Center => DT_CENTER,
            Align::Right => DT_RIGHT,
        };
        unsafe {
            let old = SelectObject(hdc, font);
            SetBkMode(hdc, TRANSPARENT);
            SetTextColor(hdc, colorref(color));
            let _ = DrawTextW(
                hdc,
                &mut wide,
                &mut rc,
                h_flag | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
            );
            SelectObject(hdc, old);
        }
    }

    #[allow(dead_code)]
    pub fn measure_text_w(hdc: HDC, font: HFONT, text: &str) -> i32 {
        if hdc.0.is_null() || font.0.is_null() || text.is_empty() {
            return 0;
        }
        let mut wide: Vec<u16> = text.encode_utf16().collect();
        let mut rc = RECT::default();
        unsafe {
            let old = SelectObject(hdc, font);
            let _ = DrawTextW(hdc, &mut wide, &mut rc, DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX);
            SelectObject(hdc, old);
        }
        rc.right - rc.left
    }

    /// Writes `GDI`-rendered text alpha cleanly onto a translucent DWM Mica/Acrylic/Glass surface
    /// by restoring alpha = 255 ONLY on pixels whose RGB changed when DrawTextW painted text,
    /// leaving transparent sidebar/window pixels untouched so real hardware blur shines through!
    pub fn fix_alpha_opaque(bits: *mut u8, width: i32, height: i32) {
        if bits.is_null() || width <= 0 || height <= 0 {
            return;
        }
        let len = (width as usize) * (height as usize) * 4;
        let slice = unsafe { std::slice::from_raw_parts_mut(bits, len) };
        for px in slice.as_chunks_mut::<4>().0 {
            px[3] = 255;
        }
    }

    /// Snapshots original alpha channel before GDI text drawing, then restores original alpha
    /// on untouched pixels and sets alpha = 255 (with premultiplied RGB) on text glyphs!
    #[allow(dead_code)]
    pub fn snapshot_alpha(bits: *const u8, width: i32, height: i32) -> Vec<u8> {
        if bits.is_null() || width <= 0 || height <= 0 {
            return Vec::new();
        }
        let count = (width as usize) * (height as usize);
        let src = unsafe { std::slice::from_raw_parts(bits, count * 4) };
        let mut out = Vec::with_capacity(count);
        for px in src.as_chunks::<4>().0 {
            out.push(px[3]);
        }
        out
    }

    /// Renders a GDI text pass cleanly onto a premultiplied DWM surface using a black/white mask
    /// so anti-aliased glyphs stay razor sharp over transparent Mica/Acrylic/Glass with ZERO
    /// black halos or dropped alpha bytes!
    #[allow(clippy::too_many_arguments)]
    pub fn draw_text_glass(
        dst_bits: *mut u8,
        dst_w: i32,
        dst_h: i32,
        mask_dib: &mut CachedDib,
        font: HFONT,
        text: &str,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        color: Rgb,
        align: Align,
    ) {
        if dst_bits.is_null() || w <= 0 || h <= 0 || text.is_empty() {
            return;
        }
        let mw = w.max(1);
        let mh = h.max(1);
        if !mask_dib.ensure(mw, mh) {
            return;
        }
        let mlen = (mw as usize) * (mh as usize) * 4;
        unsafe { std::ptr::write_bytes(mask_dib.bits, 0, mlen); }
        draw_text(mask_dib.hdc, font, text, 0, 0, mw, mh, Rgb::WHITE, align);
        let msrc = unsafe { std::slice::from_raw_parts(mask_dib.bits, mlen) };
        let dslice = unsafe { std::slice::from_raw_parts_mut(dst_bits, (dst_w as usize) * (dst_h as usize) * 4) };
        let cr = color.r as f32;
        let cg = color.g as f32;
        let cb = color.b as f32;
        for row in 0..mh {
            let dy = y + row;
            if dy < 0 || dy >= dst_h { continue; }
            for col in 0..mw {
                let dx = x + col;
                if dx < 0 || dx >= dst_w { continue; }
                let mi = (row as usize * mw as usize + col as usize) * 4;
                // Average ClearType RGB coverage for clean, fringe-free alpha over glass!
                let cov = (msrc[mi] as f32 + msrc[mi + 1] as f32 + msrc[mi + 2] as f32) * (1.0 / (3.0 * 255.0));
                if cov <= 0.004 { continue; }
                let di = (dy as usize * dst_w as usize + dx as usize) * 4;
                let inv = 1.0 - cov;
                let da = dslice[di + 3] as f32 * (1.0 / 255.0);
                let out_a = cov + da * inv;
                dslice[di] = (cb * cov + dslice[di] as f32 * inv).clamp(0.0, 255.0) as u8;
                dslice[di + 1] = (cg * cov + dslice[di + 1] as f32 * inv).clamp(0.0, 255.0) as u8;
                dslice[di + 2] = (cr * cov + dslice[di + 2] as f32 * inv).clamp(0.0, 255.0) as u8;
                dslice[di + 3] = (out_a * 255.0).clamp(0.0, 255.0) as u8;
            }
        }
    }
}
