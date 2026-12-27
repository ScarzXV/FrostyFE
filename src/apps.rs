//! What goes in the dock: taskbar pins plus open windows, and their icons.
use base64::Engine;
use serde::Serialize;
use std::collections::HashMap;
use windows::core::{w, BOOL, HSTRING, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::{Dwm::*, Gdi::*};
use windows::Win32::Storage::EnhancedStorage::*;
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::System::Com::{StructuredStorage::PropVariantToStringAlloc, *};
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{Common::ITEMIDLIST, PropertiesSystem::*, *};
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Default, Debug)]
pub struct Ident {
    pub aumid: String,
    pub exe: String,
}

#[derive(Clone, Default, Debug)]
pub struct Pin {
    pub id: String,
    pub name: String,
    pub ident: Ident,
    pub args: String,
    pub pidl: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct Win {
    pub hwnd: isize,
    pub title: String,
    pub ident: Ident,
    pub rect: RECT,
    pub minimized: bool,
    /// Has a frame you can drag to resize, or is simply maximized. Discord, browsers and the
    /// like fill a monitor this way, and drop the frame only when they go truly fullscreen.
    pub framed: bool,
}

#[derive(Serialize, Clone, PartialEq, Debug)]
pub struct WinRef {
    pub hwnd: isize,
    pub title: String,
}

#[derive(Serialize, Clone, PartialEq, Debug)]
pub struct Item {
    pub id: String,
    pub name: String,
    pub pinned: bool,
    pub active: bool,
    pub windows: Vec<WinRef>,
}

impl Item {
    pub fn same_but_titles(&self, o: &Item) -> bool {
        self.id == o.id
            && self.name == o.name
            && self.pinned == o.pinned
            && self.active == o.active
            && self.windows.len() == o.windows.len()
            && self.windows.iter().zip(&o.windows).all(|(a, b)| a.hwnd == b.hwnd)
    }
}

#[derive(Clone)]
pub enum Target {
    Pidl(Vec<u8>),
    Path(String),
    /// A program and its arguments.
    Run(String, String),
}

// ---------- pins ----------

/// Taskband\Favorites: repeated [0x00][u32 length][item id list], ending in 0xFF.
pub fn split_favorites(b: &[u8]) -> Vec<Vec<u8>> {
    let mut out = vec![];
    let mut i = 0;
    while i + 5 <= b.len() && b[i] == 0 {
        let n = u32::from_le_bytes([b[i + 1], b[i + 2], b[i + 3], b[i + 4]]) as usize;
        i += 5;
        if n < 2 || n > b.len() - i {
            break;
        }
        if valid_pidl(&b[i..i + n]) {
            out.push(b[i..i + n].to_vec());
        }
        i += n;
    }
    out
}

/// Walks the list so a damaged entry can never be read past its end.
fn valid_pidl(b: &[u8]) -> bool {
    let mut i = 0;
    while i + 2 <= b.len() {
        let cb = u16::from_le_bytes([b[i], b[i + 1]]) as usize;
        if cb == 0 {
            return i > 0;
        }
        if cb < 2 {
            return false;
        }
        i += cb;
    }
    false
}

pub fn favorites_blob() -> Vec<u8> {
    let key = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Taskband");
    unsafe {
        let mut n = 0u32;
        if RegGetValueW(HKEY_CURRENT_USER, key, w!("Favorites"), RRF_RT_REG_BINARY, None, None, Some(&mut n)).is_err() {
            return vec![];
        }
        let mut b = vec![0u8; n as usize];
        let p = b.as_mut_ptr() as *mut _;
        if RegGetValueW(HKEY_CURRENT_USER, key, w!("Favorites"), RRF_RT_REG_BINARY, None, Some(p), Some(&mut n)).is_err() {
            return vec![];
        }
        b.truncate(n as usize);
        b
    }
}

pub unsafe fn take(p: PWSTR) -> String {
    if p.is_null() {
        return String::new();
    }
    let s = p.to_string().unwrap_or_default();
    CoTaskMemFree(Some(p.0 as *const _));
    s
}

fn pin_from_item(item: &IShellItem2, pidl: Vec<u8>) -> Pin {
    unsafe {
        let get = |k: &PROPERTYKEY| item.GetString(k).map(|p| take(p)).unwrap_or_default();
        let name = item.GetDisplayName(SIGDN_NORMALDISPLAY).map(|p| take(p)).unwrap_or_default();
        let path = item.GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING).map(|p| take(p)).unwrap_or_default();
        Pin {
            id: format!("pin:{}", path.to_lowercase()),
            name: name.trim_end_matches(".lnk").trim_end_matches(".url").to_string(),
            ident: Ident {
                aumid: get(&PKEY_AppUserModel_ID).to_lowercase(),
                exe: get(&PKEY_Link_TargetParsingPath).to_lowercase(),
            },
            args: get(&PKEY_Link_Arguments).to_lowercase(),
            pidl,
        }
    }
}

fn pidl_bytes(p: *const ITEMIDLIST) -> Vec<u8> {
    unsafe {
        let n = ILGetSize(Some(p)) as usize;
        std::slice::from_raw_parts(p as *const u8, n).to_vec()
    }
}

pub fn load_pins(blob: &[u8]) -> Vec<Pin> {
    let mut pins: Vec<Pin> = vec![];
    let lists = split_favorites(blob);
    let expected = lists.len();
    for pidl in lists {
        unsafe {
            if let Ok(it) = SHCreateItemFromIDList::<IShellItem2>(pidl.as_ptr() as *const ITEMIDLIST) {
                pins.push(pin_from_item(&it, pidl));
            }
        }
    }
    // If any entry didn't resolve, use the pinned shortcuts folder to fill the holes.
    if pins.is_empty() || pins.len() < expected {
        let dir = std::path::PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default())
            .join("Microsoft\\Internet Explorer\\Quick Launch\\User Pinned\\TaskBar");
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            if p.extension().map(|x| x.eq_ignore_ascii_case("lnk")) != Some(true) {
                continue;
            }
            unsafe {
                if let Ok(it) = SHCreateItemFromParsingName::<_, _, IShellItem2>(&HSTRING::from(p.as_os_str()), None) {
                    if let Ok(raw) = SHGetIDListFromObject(&it) {
                        let pin = pin_from_item(&it, pidl_bytes(raw));
                        CoTaskMemFree(Some(raw as *const _));
                        if !pins.iter().any(|x| x.id == pin.id) {
                            pins.push(pin);
                        }
                    }
                }
            }
        }
    }
    let mut seen = std::collections::HashSet::new();
    pins.retain(|p| seen.insert(p.id.clone()));
    pins
}

fn file_name(p: &str) -> &str {
    p.rsplit('\\').next().unwrap_or(p)
}

/// Does this open window belong to this pin?
pub fn matches(pin: &Pin, w: &Ident) -> bool {
    if !pin.ident.aumid.is_empty() && pin.ident.aumid == w.aumid {
        return true;
    }
    // Web apps share the browser's exe but are their own thing.
    if w.aumid.contains("_crx_") || pin.args.contains("--app-id") || pin.args.contains("--app=") {
        return false;
    }
    if w.exe.is_empty() || pin.ident.exe.is_empty() {
        return false;
    }
    if pin.ident.exe == w.exe {
        return true;
    }
    // Discord and friends: the pin runs "Update.exe --processStart Discord.exe".
    if file_name(&pin.ident.exe) == "update.exe" {
        if let Some((_, rest)) = pin.args.split_once("--processstart") {
            let target = rest.trim_start_matches(['=', ' ', '"']).split(['"', ' ']).next().unwrap_or("");
            let root = &pin.ident.exe[..pin.ident.exe.len() - "update.exe".len()];
            return !target.is_empty() && w.exe.starts_with(root) && file_name(&w.exe) == target;
        }
    }
    false
}

// ---------- open windows ----------

/// File name of the program a window belongs to, for decisions and the log.
pub fn owner(h: HWND) -> String {
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
    exe_path(pid).map(|p| file_name(&p).to_string()).unwrap_or_else(|| format!("pid {pid}"))
}
/// Full path of a running program, lowercase.
pub fn exe_path(pid: u32) -> Option<String> {
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut b = [0u16; 1024];
        let mut n = b.len() as u32;
        let ok = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(b.as_mut_ptr()), &mut n).is_ok();
        let _ = CloseHandle(p);
        ok.then(|| String::from_utf16_lossy(&b[..n as usize]).to_lowercase())
    }
}

/// Full path of the program a window belongs to, lowercase.
pub fn program(h: HWND) -> String {
    identify(h).exe
}

fn identify(h: HWND) -> Ident {
    let mut id = Ident::default();
    unsafe {
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, Some(&mut pid));
        if let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
            let mut b = [0u16; 1024];
            let mut n = b.len() as u32;
            if QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(b.as_mut_ptr()), &mut n).is_ok() {
                id.exe = String::from_utf16_lossy(&b[..n as usize]).to_lowercase();
            }
            let mut n = b.len() as u32;
            if GetApplicationUserModelId(p, &mut n, Some(PWSTR(b.as_mut_ptr()))).is_ok() && n > 1 {
                id.aumid = String::from_utf16_lossy(&b[..n as usize - 1]).to_lowercase();
            }
            let _ = CloseHandle(p);
        }
        // An ID set on the window itself wins.
        if let Ok(ps) = SHGetPropertyStoreForWindow::<IPropertyStore>(h) {
            if let Ok(v) = ps.GetValue(&PKEY_AppUserModel_ID) {
                if let Ok(s) = PropVariantToStringAlloc(&v) {
                    let s = take(s);
                    if !s.is_empty() {
                        id.aumid = s.to_lowercase();
                    }
                }
            }
        }
        if id.aumid.is_empty() && file_name(&id.exe) == "explorer.exe" {
            id.aumid = "microsoft.windows.explorer".into();
        }
    }
    id
}

/// Windows the normal taskbar would show, front to back.
pub fn open_windows(cache: &mut HashMap<isize, Ident>) -> Vec<Win> {
    unsafe extern "system" fn cb(h: HWND, l: LPARAM) -> BOOL {
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, Some(&mut pid));
        if pid == std::process::id() || !IsWindowVisible(h).as_bool() {
            return TRUE;
        }
        let ex = WINDOW_EX_STYLE(GetWindowLongW(h, GWL_EXSTYLE) as u32);
        let app = ex.contains(WS_EX_APPWINDOW);
        let owned = GetWindow(h, GW_OWNER).map(|o| !o.is_invalid()).unwrap_or(false);
        if ex.contains(WS_EX_TOOLWINDOW) || (!app && (owned || ex.contains(WS_EX_NOACTIVATE))) {
            return TRUE;
        }
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut _ as *mut _, 4);
        if cloaked == 0 && GetWindowTextLengthW(h) > 0 {
            (*(l.0 as *mut Vec<HWND>)).push(h);
        }
        TRUE
    }
    let mut hs: Vec<HWND> = vec![];
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&mut hs as *mut _ as isize));
    }
    cache.retain(|k, _| hs.iter().any(|h| h.0 as isize == *k));
    hs.into_iter()
        .filter(|h| !matches!(crate::taskbar::class_of(*h).as_str(), "Progman" | "WorkerW"))
        .map(|h| unsafe {
            let key = h.0 as isize;
            let mut t = [0u16; 256];
            let n = GetWindowTextW(h, &mut t) as usize;
            let mut rect = RECT::default();
            let _ = GetWindowRect(h, &mut rect);
            let style = WINDOW_STYLE(GetWindowLongW(h, GWL_STYLE) as u32);
            Win {
                hwnd: key,
                title: String::from_utf16_lossy(&t[..n]),
                ident: cache.entry(key).or_insert_with(|| identify(h)).clone(),
                rect,
                minimized: IsIconic(h).as_bool(),
                framed: style.contains(WS_THICKFRAME) || (style.contains(WS_CAPTION) && IsZoomed(h).as_bool()),
            }
        })
        .collect()
}

pub fn covers(w: &Win, m: &RECT) -> bool {
    !w.minimized
        && !w.framed
        && w.rect.left <= m.left
        && w.rect.top <= m.top
        && w.rect.right >= m.right
        && w.rect.bottom >= m.bottom
}

/// The front-most app window on this monitor, if it's fullscreen.
pub fn fullscreen_on<'a>(wins: &'a [Win], m: &RECT) -> Option<&'a Win> {
    wins.iter()
        .filter(|w| !w.minimized)
        .find(|w| {
            let (x, y) = ((w.rect.left + w.rect.right) / 2, (w.rect.top + w.rect.bottom) / 2);
            covers(w, m) || (x >= m.left && x < m.right && y >= m.top && y < m.bottom)
        })
        .filter(|w| covers(w, m))
}

/// Pins in taskbar order, then everything else in the order it was opened.
pub fn build_items(pins: &[Pin], wins: &[Win], order: &mut Vec<String>, active: isize) -> (Vec<Item>, HashMap<String, Ident>) {
    let mut items: Vec<Item> = pins
        .iter()
        .map(|p| Item { id: p.id.clone(), name: p.name.clone(), pinned: true, active: false, windows: vec![] })
        .collect();
    let mut idents = HashMap::new();
    let mut extra: Vec<Item> = vec![];
    let mut sorted: Vec<&Win> = wins.iter().collect();
    sorted.sort_by_key(|w| w.hwnd); // steady order, so icons never shuffle on focus
    for w in sorted {
        let r = WinRef { hwnd: w.hwnd, title: w.title.clone() };
        let it = if let Some(i) = pins.iter().position(|p| matches(p, &w.ident)) {
            &mut items[i]
        } else {
            let key = if !w.ident.aumid.is_empty() {
                format!("app:{}", w.ident.aumid)
            } else if !w.ident.exe.is_empty() {
                format!("app:{}", w.ident.exe)
            } else {
                format!("win:{}", w.hwnd)
            };
            idents.entry(key.clone()).or_insert_with(|| w.ident.clone());
            let i = extra.iter().position(|e| e.id == key).unwrap_or_else(|| {
                extra.push(Item { id: key, name: w.title.clone(), pinned: false, active: false, windows: vec![] });
                extra.len() - 1
            });
            &mut extra[i]
        };
        it.active |= w.hwnd == active && !w.minimized;
        it.windows.push(r);
    }
    order.retain(|k| extra.iter().any(|e| e.id == *k));
    for e in &extra {
        if !order.contains(&e.id) {
            order.push(e.id.clone());
        }
    }
    extra.sort_by_key(|e| order.iter().position(|k| *k == e.id));
    items.extend(extra);
    (items, idents)
}

// ---------- icons ----------

pub fn item_for(t: &Target) -> Option<IShellItem> {
    unsafe {
        match t {
            Target::Pidl(p) => SHCreateItemFromIDList(p.as_ptr() as *const ITEMIDLIST).ok(),
            Target::Path(p) | Target::Run(p, _) => SHCreateItemFromParsingName(&HSTRING::from(p.as_str()), None).ok(),
        }
    }
}

/// Friendly app name and a way to launch it, for something that isn't pinned.
pub fn target_for(id: &Ident) -> (Option<Target>, Option<String>) {
    let mut tries = vec![];
    if !id.aumid.is_empty() {
        tries.push(format!("shell:AppsFolder\\{}", id.aumid));
    }
    if !id.exe.is_empty() {
        tries.push(id.exe.clone());
    }
    for p in tries {
        let t = Target::Path(p);
        if let Some(it) = item_for(&t) {
            let name = unsafe {
                it.cast2()
                    .and_then(|i| i.GetString(&PKEY_FileDescription).ok().map(|p| take(p)))
                    .filter(|s| !s.trim().is_empty())
                    .or_else(|| it.GetDisplayName(SIGDN_NORMALDISPLAY).ok().map(|p| take(p)))
            };
            return (Some(t), name.map(|n| n.trim_end_matches(".exe").to_string()));
        }
    }
    (None, None)
}

trait Cast2 {
    fn cast2(&self) -> Option<IShellItem2>;
}
impl Cast2 for IShellItem {
    fn cast2(&self) -> Option<IShellItem2> {
        windows::core::Interface::cast(self).ok()
    }
}

pub fn icon_png(t: &Target, size: i32) -> Option<String> {
    picture(t, size, false)
}
/// An item's icon, or with `thumb` a small view of what's in it.
pub fn picture(t: &Target, size: i32, thumb: bool) -> Option<String> {
    unsafe {
        let f: IShellItemImageFactory = windows::core::Interface::cast(&item_for(t)?).ok()?;
        let bmp = f.GetImage(SIZE { cx: size, cy: size }, if thumb { SIIGBF_RESIZETOFIT } else { SIIGBF_ICONONLY }).ok()?;
        let mut info = BITMAP::default();
        GetObjectW(bmp.into(), std::mem::size_of::<BITMAP>() as i32, Some(&mut info as *mut _ as *mut _));
        let (w, h) = (info.bmWidth, info.bmHeight.abs());
        let mut px = vec![0u8; (w * h * 4).max(0) as usize];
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
        let dc = GetDC(None);
        let ok = GetDIBits(dc, bmp, 0, h as u32, Some(px.as_mut_ptr() as *mut _), &mut bi, DIB_RGB_COLORS);
        ReleaseDC(None, dc);
        let _ = DeleteObject(bmp.into());
        if ok == 0 || px.is_empty() {
            return None;
        }
        encode(px, w as u32, h as u32, true)
    }
}

/// BGRA to a PNG data URL. `pre` means color was already multiplied by alpha.
pub fn encode(mut px: Vec<u8>, w: u32, h: u32, pre: bool) -> Option<String> {
    let opaque = px.chunks(4).all(|c| c[3] == 0);
    for c in px.chunks_mut(4) {
        c.swap(0, 2);
        if opaque {
            c[3] = 255;
        } else if pre && c[3] != 0 && c[3] != 255 {
            let a = c[3] as u32;
            for v in &mut c[..3] {
                *v = (*v as u32 * 255 / a).min(255) as u8;
            }
        }
    }
    let mut out = vec![];
    {
        let mut e = png::Encoder::new(&mut out, w, h);
        e.set_color(png::ColorType::Rgba);
        e.set_depth(png::BitDepth::Eight);
        e.write_header().ok()?.write_image_data(&px).ok()?;
    }
    Some(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(out)))
}

// ---------- actions ----------

/// Run on its own short-lived thread: launching can block on a slow app.
pub fn launch(t: Target) {
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        let mut i = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        let (path, args);
        match &t {
            Target::Pidl(p) => {
                i.fMask |= SEE_MASK_IDLIST;
                i.lpIDList = p.as_ptr() as *mut _;
            }
            Target::Path(p) => {
                path = HSTRING::from(p.as_str());
                i.lpFile = windows::core::PCWSTR(path.as_ptr());
            }
            Target::Run(p, a) => {
                (path, args) = (HSTRING::from(p.as_str()), HSTRING::from(a.as_str()));
                i.lpFile = windows::core::PCWSTR(path.as_ptr());
                i.lpParameters = windows::core::PCWSTR(args.as_ptr());
            }
        }
        allow_foreground();
        if let Err(e) = ShellExecuteExW(&mut i) {
            crate::log!("WARN", "could not open something: {}", e.message());
        }
        CoUninitialize();
    });
}

/// The click lands in the WebView2 process, so Windows doesn't see FrostyFE as the
/// app being used and may refuse a focus change. An empty input event fixes that.
pub fn allow_foreground() {
    unsafe {
        let i = INPUT { r#type: INPUT_MOUSE, ..Default::default() };
        SendInput(&[i], std::mem::size_of::<INPUT>() as i32);
    }
}

pub fn activate(hwnd: isize) {
    let h = HWND(hwnd as *mut _);
    unsafe {
        if IsIconic(h).as_bool() {
            let _ = ShowWindowAsync(h, SW_RESTORE);
        }
        allow_foreground();
        let _ = SetForegroundWindow(h);
    }
}

pub fn minimize(hwnd: isize) {
    unsafe {
        let _ = ShowWindowAsync(HWND(hwnd as *mut _), SW_MINIMIZE);
    }
}

pub fn close(hwnd: isize) {
    unsafe {
        let _ = PostMessageW(Some(HWND(hwnd as *mut _)), WM_CLOSE, WPARAM(0), LPARAM(0));
    }
}

/// Win + key, for the built-in Windows flyouts.
pub fn win_key(vk: Option<VIRTUAL_KEY>) {
    let key = |k: VIRTUAL_KEY, up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: k, dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, dwExtraInfo: crate::engine::TAG, ..Default::default() },
        },
    };
    let mut v = vec![key(VK_LWIN, false)];
    if let Some(k) = vk {
        v.push(key(k, false));
        v.push(key(k, true));
    }
    v.push(key(VK_LWIN, true));
    unsafe {
        SendInput(&v, std::mem::size_of::<INPUT>() as i32);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn pin(a: &str, e: &str, args: &str) -> Pin {
        Pin { id: format!("pin:{e}{args}"), ident: Ident { aumid: a.into(), exe: e.into() }, args: args.into(), ..Default::default() }
    }
    fn id(a: &str, e: &str) -> Ident {
        Ident { aumid: a.into(), exe: e.into() }
    }
    fn win(h: isize, i: Ident, r: [i32; 4]) -> Win {
        Win { hwnd: h, title: format!("w{h}"), ident: i, rect: RECT { left: r[0], top: r[1], right: r[2], bottom: r[3] }, minimized: false, framed: false }
    }
    #[test]
    fn favorites() {
        let one = [4u8, 0, 9, 9, 0, 0];
        let mut b = vec![];
        for _ in 0..2 {
            b.push(0);
            b.extend((one.len() as u32).to_le_bytes());
            b.extend(one);
        }
        b.push(0xFF);
        assert_eq!(split_favorites(&b).len(), 2);
        assert_eq!(split_favorites(&b[..b.len() - 4]).len(), 1); // cut short
        assert!(split_favorites(&[0, 255, 255, 255, 255, 1]).is_empty());
        assert!(split_favorites(&[]).is_empty());
        assert!(!valid_pidl(&[200, 0, 1, 1])); // claims more than it has
    }
    #[test]
    fn matching() {
        let chrome = pin("", "c:\\g\\chrome.exe", "");
        assert!(matches(&chrome, &id("chrome", "c:\\g\\chrome.exe")));
        assert!(!matches(&chrome, &id("chrome._crx_abc", "c:\\g\\chrome.exe")));
        let discord = pin("com.squirrel.discord.discord", "c:\\d\\update.exe", "--processstart discord.exe");
        assert!(matches(&discord, &id("", "c:\\d\\app-1.0\\discord.exe")));
        assert!(!matches(&discord, &id("", "c:\\other\\discord.exe")));
    }
    #[test]
    fn grouping_and_order() {
        let pins = [pin("", "c:\\a.exe", "")];
        let mut order = vec![];
        let mk = |h, e: &str| win(h, id("", e), [0, 0, 1, 1]);
        let (i, _) = build_items(&pins, &[mk(9, "c:\\z.exe"), mk(2, "c:\\a.exe")], &mut order, 2);
        assert_eq!(i.len(), 2);
        assert!(i[0].pinned && i[0].active && i[0].windows.len() == 1);
        let (i, _) = build_items(&pins, &[mk(3, "c:\\b.exe"), mk(9, "c:\\z.exe")], &mut order, 0);
        assert_eq!(i[1].id, "app:c:\\z.exe"); // opened first stays first
        assert_eq!(i[2].id, "app:c:\\b.exe");
    }
    #[test]
    fn fullscreen_per_monitor() {
        let a = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
        let portrait = RECT { left: 1920, top: -400, right: 3000, bottom: 1520 };
        let game = win(1, id("", "g"), [0, 0, 1920, 1080]);
        let chat = win(2, id("", "d"), [1950, 0, 2900, 900]);
        let v = [chat.clone(), game.clone()];
        assert!(fullscreen_on(&v, &a).is_some());
        assert!(fullscreen_on(&v, &portrait).is_none());
        let over = win(3, id("", "n"), [100, 100, 500, 500]);
        assert!(fullscreen_on(&[over, game.clone()], &a).is_none());
        // Discord filling a side monitor is maximized, not fullscreen.
        let big = Win { framed: true, ..game };
        assert!(!covers(&big, &a) && fullscreen_on(&[big], &a).is_none());
    }
    #[test]
    fn real_icon_and_windows() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        let (t, name) = target_for(&id("", "c:\\windows\\explorer.exe"));
        assert!(name.is_some());
        assert!(icon_png(&t.unwrap(), 48).unwrap().starts_with("data:image/png"));
        open_windows(&mut HashMap::new());
        load_pins(&favorites_blob());
        assert!(!crate::monitors::all().is_empty());
    }
}
