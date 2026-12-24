//! Finding monitors. Windows can add, remove or resize them at any time, and Virtual Desktop does.
use windows::core::BOOL;
use windows::Win32::Foundation::{LPARAM, POINT, RECT};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CMONITORS};

#[derive(Clone, Copy, PartialEq)]
pub struct Monitor {
    pub handle: HMONITOR,
    pub rect: RECT,
}

unsafe extern "system" fn add(m: HMONITOR, _: HDC, _: *mut RECT, list: LPARAM) -> BOOL {
    (*(list.0 as *mut Vec<HMONITOR>)).push(m);
    true.into()
}

pub fn count() -> usize {
    unsafe { GetSystemMetrics(SM_CMONITORS) }.max(0) as usize
}

/// 1 is the main monitor; the rest follow in Windows' order.
pub fn find(number: usize) -> Option<Monitor> {
    let mut all: Vec<HMONITOR> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(add), LPARAM(&mut all as *mut _ as isize));
        let main = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
        all.sort_by_key(|m| *m != main);
        let handle = *all.get(number.checked_sub(1)?)?;
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        GetMonitorInfoW(handle, &mut info).as_bool().then_some(Monitor { handle, rect: info.rcMonitor })
    }
}
