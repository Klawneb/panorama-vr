//! Finding other apps' windows, and getting them ready to be clicked.
use crate::cursor;
use std::sync::mpsc::{channel, Receiver};
use windows::core::{BOOL, HSTRING, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
use windows::Win32::UI::Shell::{IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_ICONONLY};
use windows::Win32::UI::WindowsAndMessaging::*;

/// What a window is recognised by the next time Panorama runs.
#[derive(Clone, Debug, PartialEq)]
pub struct Name {
    pub exe: String,
    pub title: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Window {
    pub handle: HWND,
    pub name: Name,
}

/// Every Store app's window belongs to this, so it doesn't say which app it is.
const STORE_APPS: &str = "ApplicationFrameHost.exe";

fn process(w: HWND) -> u32 {
    let mut id = 0;
    unsafe { GetWindowThreadProcessId(w, Some(&mut id)) };
    id
}

fn path(w: HWND) -> Option<String> {
    let mut path = [0u16; 1024];
    let mut length = path.len() as u32;
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process(w)).ok()?;
        let found = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut length);
        let _ = CloseHandle(process);
        found.ok()?;
    }
    Some(String::from_utf16_lossy(&path[..length as usize]))
}

fn exe(w: HWND) -> Option<String> {
    path(w)?.rsplit('\\').next().map(Into::into)
}

pub fn name(w: HWND) -> Option<Name> {
    let mut title = [0u16; 256];
    let length = unsafe { GetWindowTextW(w, &mut title) } as usize;
    let title = String::from_utf16_lossy(&title[..length]).replace(char::is_control, " ").trim().to_string();
    (!title.is_empty()).then(|| Name { exe: exe(w).unwrap_or_default(), title })
}

fn styles(w: HWND) -> WINDOW_EX_STYLE {
    WINDOW_EX_STYLE(unsafe { GetWindowLongW(w, GWL_EXSTYLE) } as u32)
}

/// Whether it's a window of its own, as in the taskbar, and not a menu or dialog belonging to another.
fn stands_alone(w: HWND) -> bool {
    let style = styles(w);
    let owned = unsafe { GetWindow(w, GW_OWNER) }.is_ok_and(|o| !o.is_invalid());
    style.contains(WS_EX_APPWINDOW) || !(owned || style.contains(WS_EX_TOOLWINDOW) || style.contains(WS_EX_NOACTIVATE))
}

/// Hidden ones, like Store apps that are asleep or windows on another virtual desktop, still say they're visible.
fn cloaked(w: HWND) -> bool {
    let mut cloak = 0u32;
    unsafe { DwmGetWindowAttribute(w, DWMWA_CLOAKED, &mut cloak as *mut _ as _, 4) }.is_ok() && cloak != 0
}

unsafe extern "system" fn add(w: HWND, list: LPARAM) -> BOOL {
    (*(list.0 as *mut Vec<HWND>)).push(w);
    true.into()
}

/// Windows that could go on a screen, last used first.
pub fn list() -> Vec<Window> {
    let mut all: Vec<HWND> = Vec::new();
    let _ = unsafe { EnumWindows(Some(add), LPARAM(&mut all as *mut _ as isize)) };
    let us = std::process::id();
    let desktop = unsafe { GetShellWindow() };
    all.retain(|w| exists(*w) && *w != desktop && process(*w) != us && stands_alone(*w) && !cloaked(*w));
    all.into_iter().filter_map(|handle| Some(Window { handle, name: name(handle)? })).collect()
}

/// A picture of an app, with its colours already multiplied by alpha. Red first.
pub struct Image {
    pub size: (u32, u32),
    pub pixels: Vec<[u8; 4]>,
}

/// Pixels across, for icons that come in several sizes. A little over what the list draws.
const ICON: i32 = 48;

/// Finds windows' icons without waiting for them, as apps can be slow to answer. Each comes with its place in `windows`,
/// and any without one are left out.
pub fn icons(windows: Vec<HWND>) -> Receiver<(usize, Image)> {
    let (found, receiver) = channel();
    // They're only numbers, which any thread may use.
    let windows: Vec<usize> = windows.into_iter().map(|w| w.0 as usize).collect();
    let work = move || {
        let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
        for (i, w) in windows.into_iter().enumerate() {
            if icon(HWND(w as _)).is_some_and(|image| found.send((i, image)).is_err()) {
                // The list has been closed.
                break;
            }
        }
        if com {
            unsafe { CoUninitialize() };
        }
    };
    if let Err(e) = std::thread::Builder::new().name("icons".into()).spawn(work) {
        crate::log::note(format!("Couldn't look for icons: {e}"));
    }
    receiver
}

/// The one on the taskbar: a Store app's, the window's own, or failing those its program's.
fn icon(w: HWND) -> Option<Image> {
    let store = || exe(w).filter(|e| e == STORE_APPS).and_then(|_| store_icon(&app_id(w)?));
    store().or_else(|| own_icon(w)).or_else(|| program_icon(w))
}

fn own_icon(w: HWND) -> Option<Image> {
    let ask = |which: u32| {
        let mut answer = 0usize;
        unsafe { SendMessageTimeoutW(w, WM_GETICON, WPARAM(which as usize), LPARAM(0), SMTO_ABORTIFHUNG | SMTO_BLOCK, 100, Some(&mut answer)) };
        answer
    };
    let class = |which| unsafe { GetClassLongPtrW(w, which) };
    let some = |h: usize| (h != 0).then_some(h);
    let big = some(ask(ICON_BIG)).or_else(|| some(class(GCLP_HICON)));
    let handle = big.or_else(|| some(ask(ICON_SMALL2))).or_else(|| some(class(GCLP_HICONSM)))?;
    image(HICON(handle as _))
}

fn program_icon(w: HWND) -> Option<Image> {
    let mut file = [0u16; 260];
    let path: Vec<u16> = path(w)?.encode_utf16().collect();
    file.get_mut(..path.len()).filter(|f| f.len() < 260)?.copy_from_slice(&path);
    let mut handle = [HICON::default()];
    unsafe { PrivateExtractIconsW(&file, 0, ICON, ICON, Some(&mut handle), None, 0) };
    let found = image(handle[0]);
    let _ = unsafe { DestroyIcon(handle[0]) };
    found
}

fn image(handle: HICON) -> Option<Image> {
    let mut p = cursor::icon(handle)?;
    Some(Image { size: p.size, pixels: p.frames.swap_remove(0) })
}

/// What the taskbar knows a window's app by.
fn app_id(w: HWND) -> Option<String> {
    unsafe {
        let store: IPropertyStore = SHGetPropertyStoreForWindow(w).ok()?;
        Some(store.GetValue(&PKEY_AppUserModel_ID).ok()?.to_string()).filter(|id| !id.is_empty())
    }
}

/// Store apps' windows only have a blank one, so theirs comes from the Start menu.
fn store_icon(id: &str) -> Option<Image> {
    unsafe {
        let item: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(format!("shell:AppsFolder\\{id}")), None).ok()?;
        let bitmap = item.GetImage(windows::Win32::Foundation::SIZE { cx: ICON, cy: ICON }, SIIGBF_ICONONLY).ok()?;
        let mut b = BITMAP::default();
        GetObjectW(bitmap.into(), size_of::<BITMAP>() as i32, Some(&mut b as *mut _ as _));
        let (w, h) = (b.bmWidth, b.bmHeight.abs());
        let header = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() };
        let mut pixels = vec![[0u8; 4]; (w * h) as usize];
        let dc = CreateCompatibleDC(None);
        let rows = GetDIBits(dc, bitmap, 0, h as u32, Some(pixels.as_mut_ptr() as _), &mut BITMAPINFO { bmiHeader: header, ..Default::default() }, DIB_RGB_COLORS);
        let _ = (DeleteDC(dc), DeleteObject(bitmap.into()));
        // Windows puts blue first.
        pixels.iter_mut().for_each(|p| p.swap(0, 2));
        // Not always multiplied by alpha already. If a colour's stronger than its alpha, it can't have been.
        if pixels.iter().any(|p| p[..3].iter().any(|c| *c > p[3])) {
            pixels.iter_mut().for_each(|p| (0..3).for_each(|c| p[c] = (p[c] as u32 * p[3] as u32 / 255) as u8));
        }
        (rows == h && h > 0).then_some(Image { size: (w as u32, h as u32), pixels })
    }
}

/// The window that was called this, or another of the same app's if its title has changed.
pub fn find(name: &Name, open: &[Window], taken: &[HWND]) -> Option<HWND> {
    let free = || open.iter().filter(|w| !taken.contains(&w.handle));
    let same_app = |w: &&Window| !name.exe.is_empty() && name.exe != STORE_APPS && w.name.exe == name.exe;
    free().find(|w| w.name == *name).or_else(|| free().find(same_app)).map(|w| w.handle)
}

/// False once it's closed, or has hidden itself in the notification area.
pub fn exists(w: HWND) -> bool {
    unsafe { IsWindow(Some(w)).as_bool() && IsWindowVisible(w).as_bool() }
}

pub fn minimised(w: HWND) -> bool {
    unsafe { IsIconic(w) }.as_bool()
}

pub fn restore(w: HWND) {
    let _ = unsafe { ShowWindowAsync(w, SW_RESTORE) };
}

/// Where the part that's captured is on the desktop. None while it's minimised.
pub fn rect(w: HWND) -> Option<RECT> {
    let mut r = RECT::default();
    // Without the invisible edges that GetWindowRect includes.
    unsafe { DwmGetWindowAttribute(w, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as _, size_of::<RECT>() as u32) }.ok()?;
    (!minimised(w) && r.right > r.left && r.bottom > r.top).then_some(r)
}

/// Whether a click here would go to this window, or to one of its menus or dialogs.
fn receives(w: HWND, x: i32, y: i32) -> bool {
    let under = unsafe { GetAncestor(WindowFromPoint(POINT { x, y }), GA_ROOT) };
    under == w || (!under.is_invalid() && process(under) == process(w) && !stands_alone(under))
}

/// Puts it in front of whatever's covering it here. False if a click still wouldn't reach it, so shouldn't be sent.
pub fn uncover(w: HWND, x: i32, y: i32) -> bool {
    if minimised(w) {
        restore(w);
        return false;
    }
    if receives(w, x, y) {
        return true;
    }
    // Moving a stuck app's window would leave us stuck too.
    if unsafe { IsHungAppWindow(w) }.as_bool() {
        return false;
    }
    raise(w);
    receives(w, x, y)
}

/// Apps in the background aren't allowed to activate windows, but can reorder them. The click then activates it.
fn raise(w: HWND) {
    let order: &[HWND] = if styles(w).contains(WS_EX_TOPMOST) { &[HWND_TOP] } else { &[HWND_TOPMOST, HWND_NOTOPMOST] };
    for after in order {
        let _ = unsafe { SetWindowPos(w, Some(*after), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn store_apps_have_icons() {
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        // Settings is part of Windows, so it's always there.
        let i = store_icon("windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel").unwrap();
        assert_eq!(i.pixels.len(), (i.size.0 * i.size.1) as usize);
        assert!(i.pixels.iter().any(|p| p[3] == 255) && i.pixels.iter().any(|p| p[3] == 0), "a shape on nothing");
        assert!(i.pixels.iter().all(|p| p[..3].iter().all(|c| *c <= p[3])), "already multiplied by alpha");
        // Only says which apps set one, as there may be no windows at all.
        list().iter().filter_map(|w| Some((&w.name.exe, app_id(w.handle)?))).for_each(|found| println!("{found:?}"));
    }

    #[test]
    fn windows_are_found_again() {
        let window = |n: usize, exe: &str, title: &str| Window { handle: HWND(n as _), name: Name { exe: exe.into(), title: title.into() } };
        let open = [window(1, "a.exe", "One"), window(2, "a.exe", "Two"), window(3, STORE_APPS, "Clock"), window(4, "", "Odd")];
        let find = |exe: &str, title: &str, taken: &[HWND]| super::find(&Name { exe: exe.into(), title: title.into() }, &open, taken).map(|w| w.0 as usize);
        assert_eq!(find("a.exe", "Two", &[]), Some(2));
        assert_eq!(find("a.exe", "Renamed", &[]), Some(1));
        assert_eq!(find("a.exe", "Renamed", &[HWND(1 as _)]), Some(2), "not one that's on a screen already");
        assert_eq!(find("b.exe", "Two", &[]), None);
        assert_eq!(find(STORE_APPS, "Photos", &[]), None, "a different Store app");
        assert_eq!(find("", "Other", &[]), None);
    }
}
