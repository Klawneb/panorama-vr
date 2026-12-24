//! Checks capturing and uncovering windows, using its own ones off the edge of the desktop where nobody sees them.
use panorama::capture::{create_device, Capture, Subject};
use panorama::window;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::w;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct3D11::D3D11_TEXTURE2D_DESC;
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::WindowsAndMessaging::*;

const AT: (i32, i32) = (-20000, -20000);

fn make(owner: Option<HWND>, x: i32, y: i32, cx: i32, cy: i32) -> HWND {
    let (extra, style) = (WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, WS_POPUP | WS_VISIBLE);
    unsafe { CreateWindowExW(extra, w!("BUTTON"), w!("Panorama check"), style, AT.0 + x, AT.1 + y, cx, cy, owner, None, None, None) }.unwrap()
}

fn pump(ms: u64) {
    let end = Instant::now() + Duration::from_millis(ms);
    let mut msg = MSG::default();
    while Instant::now() < end {
        while unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
            unsafe { DispatchMessageW(&msg) };
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn main() {
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    if std::env::args().any(|a| a == "--cover") {
        make(None, 0, 0, 900, 500);
        return pump(4000);
    }
    let mine = make(None, 0, 0, 800, 400);
    let device = create_device(None).unwrap();
    let sizes = Arc::new(Mutex::new(Vec::new()));
    let sink = sizes.clone();
    let start = || {
        let sink = sink.clone();
        Capture::new(&device, Subject::Window(mine), move |texture, _| {
        let mut d = D3D11_TEXTURE2D_DESC::default();
        unsafe { texture.GetDesc(&mut d) };
        sink.lock().unwrap().push((d.Width, d.Height));
        })
        .unwrap()
    };
    let mut _capture = start();
    let report = |what: &str| println!("{what}: frames {:?}, rect {:?}", std::mem::take(&mut *sizes.lock().unwrap()), window::rect(mine));
    pump(400);
    report("to begin with");
    unsafe { SetWindowPos(mine, None, AT.0, AT.1, 600, 500, SWP_NOACTIVATE | SWP_NOZORDER) }.unwrap();
    pump(400);
    report("resized");
    _capture = start();
    pump(400);
    report("started again");
    let popup = make(Some(mine), 500, 400, 400, 300);
    pump(400);
    report("with a menu past its edge");
    println!("a click on the menu is let through: {}", window::uncover(mine, AT.0 + 550, AT.1 + 450));
    unsafe { DestroyWindow(popup) }.unwrap();

    let mut cover = std::process::Command::new(std::env::current_exe().unwrap()).arg("--cover").spawn().unwrap();
    pump(800);
    let top = || unsafe { WindowFromPoint(windows::Win32::Foundation::POINT { x: AT.0 + 50, y: AT.1 + 50 }) } == mine;
    println!("covered: {}", !top());
    println!("uncovered: {}, on top: {}", window::uncover(mine, AT.0 + 50, AT.1 + 50), top());
    println!("a click beside it is stopped: {}", !window::uncover(mine, AT.0 + 850, AT.1 + 450));
    let _ = cover.kill();
    println!("{} windows could go on a screen", window::list().len());
    for w in window::list() {
        println!("  {} ({} letters), {:?}", w.name.exe, w.name.title.len(), window::rect(w.handle));
    }
}
