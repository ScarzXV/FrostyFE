//! Small pictures of what's on screen, used as the blurred layer behind the glass.
use base64::Engine;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;

/// Copies a screen area, shrunk to w by h. Pixels come back as BGRA, top row first.
pub fn grab(r: &RECT, w: i32, h: i32) -> Option<Vec<u8>> {
    let (rw, rh) = (r.right - r.left, r.bottom - r.top);
    if w < 1 || h < 1 || rw < 1 || rh < 1 {
        return None;
    }
    unsafe {
        let scr = GetDC(None);
        let mem = CreateCompatibleDC(Some(scr));
        let bmp = CreateCompatibleBitmap(scr, w, h);
        let old = SelectObject(mem, bmp.into());
        SetStretchBltMode(mem, HALFTONE);
        let ok = StretchBlt(mem, 0, 0, w, h, Some(scr), r.left, r.top, rw, rh, SRCCOPY).as_bool();
        SelectObject(mem, old);
        let mut px = vec![0u8; (w * h * 4) as usize];
        let mut bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let n = GetDIBits(scr, bmp, 0, h as u32, Some(px.as_mut_ptr() as *mut _), &mut bi, DIB_RGB_COLORS);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(mem);
        ReleaseDC(None, scr);
        (ok && n > 0).then_some(px)
    }
}

/// A plain BMP data URL: nothing to compress, so nothing to wait for.
pub fn bmp_url(px: &[u8], w: i32, h: i32) -> String {
    let stride = ((w * 3 + 3) & !3) as usize;
    let size = stride * h as usize;
    let mut b = Vec::with_capacity(54 + size);
    b.extend(b"BM");
    b.extend(((54 + size) as u32).to_le_bytes());
    b.extend([0; 4]);
    b.extend(54u32.to_le_bytes());
    b.extend(40u32.to_le_bytes());
    b.extend(w.to_le_bytes());
    b.extend(h.to_le_bytes());
    b.extend(1u16.to_le_bytes());
    b.extend(24u16.to_le_bytes());
    b.extend([0; 24]);
    for y in (0..h as usize).rev() {
        let row = &px[y * w as usize * 4..][..w as usize * 4];
        for c in row.chunks(4) {
            b.extend(&c[..3]);
        }
        b.resize(b.len() + stride - w as usize * 3, 0);
    }
    format!("data:image/bmp;base64,{}", base64::engine::general_purpose::STANDARD.encode(b))
}

/// Colors just outside a pop-out: top, bottom, left, right, `N` of each as RGB. The page
/// blends them inward, which looks like heavy blur and moves with whatever is behind.
pub const N: i32 = 10;
pub fn ring(r: &RECT, inside: &RECT) -> Option<Vec<u8>> {
    let (l, t) = ((r.left - 3).max(inside.left), (r.top - 3).max(inside.top));
    let (rt, b) = ((r.right + 3).min(inside.right), (r.bottom + 3).min(inside.bottom));
    let mut out = vec![];
    for (rc, w, h) in [
        (RECT { left: l, top: t, right: rt, bottom: t + 2 }, N, 1),
        (RECT { left: l, top: b - 2, right: rt, bottom: b }, N, 1),
        (RECT { left: l, top: t, right: l + 2, bottom: b }, 1, N),
        (RECT { left: rt - 2, top: t, right: rt, bottom: b }, 1, N),
    ] {
        out.extend(grab(&rc, w, h)?.chunks(4).flat_map(|c| [c[2], c[1], c[0]]));
    }
    Some(out)
}

/// Asks Windows to blur whatever is behind a window, live. False if it's not available,
/// for example with transparency effects turned off in Settings.
pub fn live_blur(h: HWND) -> bool {
    use windows::core::{s, w};
    use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    use windows::Win32::System::Registry::*;
    #[repr(C)]
    struct Accent {
        state: u32,
        flags: u32,
        color: u32,
        animation: u32,
    }
    #[repr(C)]
    struct Data {
        attribute: u32,
        data: *mut Accent,
        size: usize,
    }
    unsafe {
        let (mut on, mut n) = (1u32, 4u32);
        let key = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
        let _ = RegGetValueW(HKEY_CURRENT_USER, key, w!("EnableTransparency"), RRF_RT_REG_DWORD, None, Some(&mut on as *mut _ as *mut _), Some(&mut n));
        if on == 0 {
            return false;
        }
        let Some(f) = GetModuleHandleW(w!("user32.dll")).ok().and_then(|m| GetProcAddress(m, s!("SetWindowCompositionAttribute"))) else { return false };
        let f: unsafe extern "system" fn(HWND, *mut Data) -> i32 = std::mem::transmute(f);
        // 4 is acrylic. It needs a color that isn't fully clear, so this is the faintest one.
        let mut a = Accent { state: 4, flags: 0, color: 0x0100_0000, animation: 0 };
        f(h, &mut Data { attribute: 19, data: &mut a, size: std::mem::size_of::<Accent>() }) != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bmp_layout() {
        let u = bmp_url(&[1, 2, 3, 0, 4, 5, 6, 0, 7, 8, 9, 0], 3, 1);
        let b = base64::engine::general_purpose::STANDARD.decode(u.split(',').nth(1).unwrap()).unwrap();
        assert_eq!(b.len(), 54 + 12);
        assert_eq!(&b[54..63], &[1, 2, 3, 4, 5, 6, 7, 8, 9]);
        assert_eq!(u32::from_le_bytes(b[2..6].try_into().unwrap()) as usize, b.len());
    }
    #[test]
    fn screen() {
        let r = RECT { left: 0, top: 0, right: 200, bottom: 100 };
        assert_eq!(grab(&r, 20, 10).unwrap().len(), 800);
        let edge = RECT { left: 0, top: 0, right: 640, bottom: 480 };
        assert_eq!(ring(&r, &edge).unwrap().len(), 4 * N as usize * 3); // even against the edge
    }
}
