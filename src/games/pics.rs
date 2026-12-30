//! Pictures: made a sensible size with Windows' own image tools, kept on disk, and handed to
//! the pages by name.
use super::net::{self, Fail};
use std::path::{Path, PathBuf};
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::SHCreateMemStream;

pub fn dir() -> PathBuf {
    super::dir().join("art")
}
fn hash(b: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(b)[..10].iter().map(|b| format!("{b:02x}")).collect()
}
/// Shrinks a picture to fit, if it's bigger. See-through ones stay PNG, the rest become JPEG.
fn fit(b: &[u8], w: u32, h: u32, clear: bool) -> windows::core::Result<Vec<u8>> {
    unsafe {
        let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let s = SHCreateMemStream(Some(b)).ok_or(windows::core::Error::empty())?;
        let frame = f.CreateDecoderFromStream(&s, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?.GetFrame(0)?;
        let (mut iw, mut ih) = (0, 0);
        frame.GetSize(&mut iw, &mut ih)?;
        let k = (w as f64 / iw as f64).min(h as f64 / ih as f64).min(1.0);
        let (ow, oh) = (((iw as f64 * k) as u32).max(1), ((ih as f64 * k) as u32).max(1));
        let c = f.CreateFormatConverter()?;
        let kind = if clear { GUID_WICPixelFormat32bppBGRA } else { GUID_WICPixelFormat24bppBGR };
        c.Initialize(&frame, &kind, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let scale = f.CreateBitmapScaler()?;
        scale.Initialize(&c, ow, oh, WICBitmapInterpolationModeFant)?;
        let out = SHCreateMemStream(None).ok_or(windows::core::Error::empty())?;
        let enc = f.CreateEncoder(if clear { &GUID_ContainerFormatPng } else { &GUID_ContainerFormatJpeg }, std::ptr::null())?;
        enc.Initialize(&out, WICBitmapEncoderNoCache)?;
        let mut frame = None;
        enc.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
        let frame = frame.ok_or(windows::core::Error::empty())?;
        frame.Initialize(None)?;
        frame.SetSize(ow, oh)?;
        let mut kind = kind;
        frame.SetPixelFormat(&mut kind)?;
        frame.WriteSource(&scale, std::ptr::null())?;
        frame.Commit()?;
        enc.Commit()?;
        read_all(&out)
    }
}
/// The middle of a picture as a small square JPEG.
pub fn square(b: &[u8], side: u32) -> Option<Vec<u8>> {
    let cut = || unsafe {
        let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let s = SHCreateMemStream(Some(b)).ok_or(windows::core::Error::empty())?;
        let frame = f.CreateDecoderFromStream(&s, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?.GetFrame(0)?;
        let (mut w, mut h) = (0, 0);
        frame.GetSize(&mut w, &mut h)?;
        let n = w.min(h);
        let c = f.CreateBitmapClipper()?;
        // Covers have their title near the top, so tall ones are cut a little above the middle.
        c.Initialize(&frame, &WICRect { X: ((w - n) / 2) as i32, Y: ((h - n) / 3) as i32, Width: n as i32, Height: n as i32 })?;
        write(&f, &c, n, side)
    };
    cut().ok()
}
unsafe fn write(f: &IWICImagingFactory, src: &IWICBitmapClipper, n: u32, side: u32) -> windows::core::Result<Vec<u8>> {
    let mut kind = GUID_WICPixelFormat24bppBGR;
    let c = f.CreateFormatConverter()?;
    c.Initialize(src, &kind, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
    let scale = f.CreateBitmapScaler()?;
    let n = side.min(n).max(1);
    scale.Initialize(&c, n, n, WICBitmapInterpolationModeFant)?;
    let out = SHCreateMemStream(None).ok_or(windows::core::Error::empty())?;
    let enc = f.CreateEncoder(&GUID_ContainerFormatJpeg, std::ptr::null())?;
    enc.Initialize(&out, WICBitmapEncoderNoCache)?;
    let mut frame = None;
    enc.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
    let frame = frame.ok_or(windows::core::Error::empty())?;
    frame.Initialize(None)?;
    frame.SetSize(n, n)?;
    frame.SetPixelFormat(&mut kind)?;
    frame.WriteSource(&scale, std::ptr::null())?;
    frame.Commit()?;
    enc.Commit()?;
    read_all(&out)
}
unsafe fn read_all(out: &IStream) -> windows::core::Result<Vec<u8>> {
    let mut st = STATSTG::default();
    out.Stat(&mut st, STATFLAG_NONAME)?;
    out.Seek(0, STREAM_SEEK_SET, None)?;
    let mut v = vec![0u8; st.cbSize as usize];
    let mut n = 0;
    out.Read(v.as_mut_ptr() as *mut _, v.len() as u32, Some(&mut n)).ok()?;
    v.truncate(n as usize);
    Ok(v)
}
/// How each kind of picture is kept: widest, tallest, may be see-through.
fn room(kind: &str) -> (u32, u32, bool) {
    match kind {
        "cover" => (620, 900, false),
        "logo" => (900, 500, true),
        "shot" => (1280, 1280, false),
        "machine" => (1100, 1100, true),
        _ => (2400, 1400, false),
    }
}
fn sort(b: &[u8]) -> Option<&'static str> {
    match b {
        [0x89, b'P', b'N', b'G', ..] => Some("png"),
        [0xFF, 0xD8, 0xFF, ..] => Some("jpg"),
        [b'G', b'I', b'F', b'8', ..] => Some("gif"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some("webp"),
        _ => None,
    }
}
/// Saves a picture and gives back its name.
pub fn keep(b: &[u8], kind: &str) -> Option<String> {
    let ext = sort(b)?;
    let (w, h, clear) = room(kind);
    let (src, small) = (b.to_vec(), ext != "gif");
    let made = small.then(|| crate::search::shell(move || fit(&src, w, h, clear).ok())).flatten().flatten().filter(|m| sort(m).is_some());
    let (b, ext) = match &made {
        Some(m) => (m.as_slice(), sort(m).unwrap()),
        None => (b, ext),
    };
    let name = format!("{}.{ext}", hash(b));
    std::fs::create_dir_all(dir()).ok()?;
    let to = dir().join(&name);
    if !to.is_file() {
        std::fs::write(&to, b).ok()?;
    }
    Some(name)
}
pub fn keep_file(p: &Path, kind: &str) -> Option<String> {
    if std::fs::metadata(p).ok()?.len() > 40_000_000 {
        return None;
    }
    keep(&std::fs::read(p).ok()?, kind)
}
pub fn fetch(url: &str, kind: &str) -> Result<String, Fail> {
    keep(&net::get(url, None)?, kind).ok_or(Fail::None)
}
pub fn good_name(n: &str) -> bool {
    n.len() < 60 && !n.starts_with('.') && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '.')
}

/// Answers http://art.localhost/<name>. Achievement badges are fetched the first time they're
/// looked at: /ra/... and /steam/...
pub fn serve(path: &str) -> Option<(Vec<u8>, &'static str)> {
    let path = path.trim_start_matches('/');
    let b = if good_name(path) {
        std::fs::read(dir().join(path)).ok()?
    } else {
        let ok = !path.contains("..") && path.len() < 200 && path.chars().all(|c| c.is_ascii_alphanumeric() || "/._-".contains(c));
        let (site, rest) = path.split_once('/').filter(|_| ok)?;
        let url = match site {
            "ra" => format!("https://media.retroachievements.org/{rest}"),
            "steam" => format!("https://shared.steamstatic.com/community_assets/images/apps/{rest}"),
            _ => return None,
        };
        let file = dir().join("web").join(format!("{}.img", hash(url.as_bytes())));
        match std::fs::read(&file) {
            Ok(b) => b,
            Err(_) => {
                let allowed = super::with(|l| if site == "ra" { l.accounts.ra_key.is_some() } else { l.art == Some(true) });
                let b = allowed.then(|| net::get(&url, None).ok()).flatten().filter(|b| sort(b).is_some())?;
                let _ = std::fs::create_dir_all(dir().join("web"));
                let _ = std::fs::write(&file, &b);
                b
            }
        }
    };
    let mime = match sort(&b)? {
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        _ => "image/jpeg",
    };
    Some((b, mime))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_stay_inside() {
        assert!(good_name("0a1b.jpg") && !good_name("..") && !good_name("a/b.png") && !good_name("..\\x.png"));
        assert!(serve("../library.json").is_none() && serve("ra/../../x").is_none() && serve("other/x.png").is_none());
    }
    #[test]
    fn shrinks() {
        let mut out = vec![];
        {
            let mut e = png::Encoder::new(&mut out, 1200, 300);
            e.set_color(png::ColorType::Rgba);
            e.write_header().unwrap().write_image_data(&vec![120u8; 1200 * 300 * 4]).unwrap();
        }
        let n = keep(&out, "cover").unwrap();
        assert!(n.ends_with(".jpg"), "{n}");
        assert_eq!(serve(&n).unwrap().1, "image/jpeg");
        assert!(keep(&out, "logo").unwrap().ends_with(".png"));
        assert!(keep(b"<html>", "cover").is_none());
    }
}
