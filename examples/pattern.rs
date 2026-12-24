//! A window with a bar sliding across it, redrawn every display refresh or at --fps N.
//! Something steady to capture and to judge smoothness by eye.
use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::{Dwm::DwmFlush, Gdi::*};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

extern "system" fn wndproc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if m == WM_DESTROY {
            PostQuitMessage(0);
            return LRESULT(0);
        }
        DefWindowProcW(h, m, w, l)
    }
}

fn main() -> windows::core::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let arg = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).and_then(|v| v.parse::<f64>().ok());
    let period = arg("--fps").map(|f| (1e7 / f) as i64);
    let end = arg("--seconds").map(|s| panorama::stats::now() + (s * 1e7) as i64);
    unsafe {
        let hinst = GetModuleHandleW(None)?.into();
        let class = w!("PanoramaPattern");
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: hinst, lpszClassName: class, ..Default::default() });
        let hwnd = CreateWindowExW(WS_EX_NOACTIVATE, class, w!("Panorama test pattern"), WS_OVERLAPPEDWINDOW, 80, 80, 900, 200,
            None, None, Some(hinst), None)?;
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        let (back, bar) = (CreateSolidBrush(COLORREF(0x202020)), CreateSolidBrush(COLORREF(0xE0E0E0)));
        let (start, mut last) = (panorama::stats::now(), -1);
        let (mut draws, mut flushes) = (0u32, 0u32);
        loop {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_QUIT {
                    return Ok(());
                }
                DispatchMessageW(&msg);
            }
            let t = panorama::stats::now();
            if end.is_some_and(|e| t > e) {
                let s = (t - start) as f64 / 1e7;
                println!("pattern: drew {:.1} fps, desktop composed at {:.1} Hz", draws as f64 / s, flushes as f64 / s);
                return Ok(());
            }
            let step = (t - start) / period.unwrap_or(1);
            if step != last {
                last = step;
                draws += 1;
                let shown = if let Some(p) = period { step * p } else { t - start };
                let mut r = RECT::default();
                GetClientRect(hwnd, &mut r)?;
                let x = (shown / 25_000) as i32 % (r.right + 40).max(1) - 40;
                let dc = GetDC(Some(hwnd));
                FillRect(dc, &RECT { left: 0, right: x.max(0), ..r }, back);
                FillRect(dc, &RECT { left: x + 40, ..r }, back);
                FillRect(dc, &RECT { left: x, right: x + 40, ..r }, bar);
                ReleaseDC(Some(hwnd), dc);
            }
            DwmFlush()?;
            flushes += 1;
        }
    }
}
