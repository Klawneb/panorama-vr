//! Panorama: your desktop in SteamVR. This file is the small control window; engine.rs does the work.
// Released, it opens without a console. Started from one, it still prints there.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use panorama::engine::{Command, Engine, View};
use panorama::menu::Action;
use panorama::settings::{Gauge, Knob, SavedScreen, Settings, Switch, MAX_ARC};
use panorama::{capture, log, monitor, stats, vr};
use std::cell::{Cell, RefCell};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::WindowsAndMessaging::*;

/// Missing from the windows crate.
const TBM_GETPOS: u32 = WM_USER;
const ID_WRAP: usize = 10;
const ID_FRONT: usize = 11;
const ID_TOGGLE: usize = 12;
const ID_WRIST: usize = 13;
/// Checkboxes count up from here.
const ID_SWITCH: usize = 20;
const ROW: i32 = 36;
/// Label, setting, slider range, and what one slider step is worth.
const SLIDERS: [(PCWSTR, Knob, isize, isize, f32); 12] = [
    (w!("Curve"), Knob::Arc, 0, 100, MAX_ARC / 100.0),
    (w!("Size"), Knob::Width, 30, 600, 0.01),
    (w!("Opacity"), Knob::Opacity, 10, 100, 0.01),
    (w!("Glide"), Knob::Glide, 5, 80, 0.01),
    (w!("Keep level"), Knob::Level, 0, 30, 1.0),
    (w!("Keep facing"), Knob::Face, 0, 45, 1.0),
    (w!("Laser"), Knob::Laser, 0, 100, 0.01),
    (w!("Cursor size"), Knob::Cursor, 50, 250, 0.01),
    (w!("Key opacity"), Knob::KeyOpacity, 20, 100, 0.01),
    (w!("Key sound"), Knob::Sound, 0, 100, 0.01),
    (w!("Vibration"), Knob::Buzz, 0, 100, 0.01),
    (w!("Wrist twist"), Knob::WristAngle, 15, 90, 1.0),
];
const SWITCHES: [(PCWSTR, Switch); 12] = [
    (w!("Keyboard"), Switch::Keyboard),
    (w!("Block game input while pointing"), Switch::BlockGame),
    (w!("Wrist menu on right hand"), Switch::RightWrist),
    (w!("Wrist menu while screens are hidden"), Switch::WristWhileHidden),
    (w!("Time on wrist menu"), Switch::WristTime),
    (w!("Date on wrist menu"), Switch::WristDate),
    (w!("Time in VR on wrist menu"), Switch::WristTimer),
    (w!("CPU usage on wrist menu"), Switch::Shows(Gauge::Cpu)),
    (w!("GPU usage on wrist menu"), Switch::Shows(Gauge::Gpu)),
    (w!("RAM usage on wrist menu"), Switch::Shows(Gauge::Ram)),
    (w!("VRAM usage on wrist menu"), Switch::Shows(Gauge::Vram)),
    (w!("Text on screen control buttons"), Switch::BarText),
];
/// The engine changed something the window shows.
const WM_VIEW: u32 = WM_APP;

struct Panel {
    commands: Sender<Command>,
    stats: Arc<Mutex<stats::Stats>>,
    view: Arc<Mutex<Option<View>>>,
    sliders: Vec<HWND>,
    toggle: HWND,
    switches: Vec<HWND>,
    status: HWND,
    visible: Cell<bool>,
}

thread_local!(static PANEL: RefCell<Option<Panel>> = const { RefCell::new(None) });

fn send(h: HWND, msg: u32, w: usize, l: isize) -> isize {
    unsafe { SendMessageW(h, msg, Some(WPARAM(w)), Some(LPARAM(l))).0 }
}

impl Panel {
    fn show(&self, v: View) {
        for (h, (_, knob, _, _, step)) in self.sliders.iter().zip(SLIDERS) {
            send(*h, TBM_SETPOS, 1, (v.knob(knob) / step).round() as isize);
        }
        for (h, (_, switch)) in self.switches.iter().zip(SWITCHES) {
            send(*h, BM_SETCHECK, v.settings.switch(switch) as usize, 0);
        }
        self.visible.set(v.visible);
        let _ = unsafe { SetWindowTextW(self.toggle, if v.visible { w!("Hide") } else { w!("Show") }) };
        self.tick();
    }

    fn tick(&self) {
        // Every change redraws part of the desktop, which then has to be captured again.
        if unsafe { IsIconic(GetParent(self.status).unwrap_or_default()) }.as_bool() {
            return;
        }
        let text = match self.stats.lock().unwrap().summary(stats::now()) {
            _ if !self.visible.get() => "Hidden".into(),
            Some(s) => s.to_string(),
            None => "Nothing on screen is changing".into(),
        };
        let _ = unsafe { SetWindowTextW(self.status, &HSTRING::from(text)) };
    }

    fn slid(&self, slider: isize) {
        let Some(i) = self.sliders.iter().position(|h| h.0 as isize == slider) else { return };
        let (_, knob, _, _, step) = SLIDERS[i];
        let _ = self.commands.send(Command::Set(knob, send(self.sliders[i], TBM_GETPOS, 0, 0) as f32 * step));
    }

    fn clicked(&self, id: usize) {
        let command = match id {
            ID_WRAP => Command::Do(Action::Wrap),
            ID_FRONT => Command::Do(Action::Front),
            ID_TOGGLE => Command::Do(Action::Toggle),
            ID_WRIST => Command::ResetWrist,
            _ => {
                let Some(i) = id.checked_sub(ID_SWITCH).filter(|i| *i < SWITCHES.len()) else { return };
                Command::Switch(SWITCHES[i].1, send(self.switches[i], BM_GETCHECK, 0, 0) == 1)
            }
        };
        let _ = self.commands.send(command);
    }
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let with = |f: &dyn Fn(&Panel)| PANEL.with_borrow(|p| p.as_ref().map(f));
    match msg {
        WM_HSCROLL => drop(with(&|p| p.slid(lp.0))),
        WM_COMMAND => drop(with(&|p| p.clicked(wp.0 & 0xffff))),
        WM_TIMER => drop(with(&|p| p.tick())),
        WM_VIEW => drop(with(&|p| {
            let view = p.view.lock().unwrap().take();
            if let Some(v) = view {
                p.show(v);
            }
        })),
        WM_DESTROY => unsafe { PostQuitMessage(0) },
        _ => return unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
    LRESULT(0)
}

fn bench(number: usize, seconds: u64) -> Result<(), String> {
    let monitor = monitor::find(number).ok_or(format!("There's no monitor {number}."))?;
    let device = capture::create_device(None).map_err(|e| e.to_string())?;
    let stats = Arc::new(Mutex::new(stats::Stats::default()));
    let sink = stats.clone();
    let _capture = capture::Capture::new(&device, capture::Subject::Monitor(monitor.handle), move |_, t| sink.lock().unwrap().add(t, stats::now()))
        .map_err(|e| e.to_string())?;
    for _ in 0..seconds {
        std::thread::sleep(Duration::from_secs(1));
        match stats.lock().unwrap().summary(stats::now()) {
            Some(s) => println!("{s}"),
            None => println!("no frames"),
        }
    }
    Ok(())
}

fn run(number: Option<usize>, dry: bool) -> Result<(), String> {
    if number.is_some_and(|n| monitor::find(n).is_none()) {
        return Err(format!("There's no monitor {}.", number.unwrap()));
    }
    let mut vr = vr::Vr::connect()?;
    vr.ghost = dry;
    let result = run_connected(vr, number);
    vr.shutdown();
    result
}

fn run_connected(vr: vr::Vr, number: Option<usize>) -> Result<(), String> {
    let stats = Arc::new(Mutex::new(stats::Stats::default()));
    let view = Arc::new(Mutex::new(None));
    let (commands, receiver) = channel();
    let window = create_panel(commands, stats.clone(), view.clone(), !vr.ghost).map_err(|e| e.to_string())?;
    let target = window.0 as isize;
    let post = move |msg| {
        let _ = unsafe { PostMessageW(Some(HWND(target as *mut _)), msg, WPARAM(0), LPARAM(0)) };
    };
    let engine = std::thread::Builder::new().name("engine".into()).spawn(move || {
        let result = Engine::new(vr, Settings::load().with_monitor(number), stats).and_then(|e| {
            e.run(receiver, |v| {
                *view.lock().unwrap() = Some(v);
                post(WM_VIEW);
            })
        });
        // SteamVR closed or something failed: the window has nothing left to control.
        post(WM_CLOSE);
        result
    });
    let engine = engine.map_err(|e| e.to_string())?;
    unsafe {
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            if !IsDialogMessageW(window, &msg).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
    // Dropping the command sender tells the engine to finish.
    PANEL.with_borrow_mut(|p| *p = None);
    engine.join().map_err(|_| "Panorama's VR thread crashed.".to_string())?
}

/// Shows the window for five seconds with nothing behind it, to check its layout.
fn preview() -> Result<(), String> {
    let (commands, _receiver) = channel();
    let view = Arc::new(Mutex::new(Some(View { settings: Settings { screens: vec![SavedScreen::new(1)], ..Default::default() }, visible: true, focus: 0 })));
    let window = create_panel(commands, Default::default(), view, true).map_err(|e| e.to_string())?;
    let _ = unsafe { SetWindowTextW(window, w!("Panorama preview")) };
    send(window, WM_VIEW, 0, 0);
    let end = std::time::Instant::now() + Duration::from_secs(5);
    let mut msg = MSG::default();
    while std::time::Instant::now() < end && unsafe { GetMessageW(&mut msg, None, 0, 0) }.as_bool() {
        unsafe { DispatchMessageW(&msg) };
    }
    Ok(())
}

fn create_panel(commands: Sender<Command>, stats: Arc<Mutex<stats::Stats>>, view: Arc<Mutex<Option<View>>>, show: bool) -> windows::core::Result<HWND> {
    unsafe {
        InitCommonControlsEx(&INITCOMMONCONTROLSEX { dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32, dwICC: ICC_BAR_CLASSES }).ok()?;
        let hinst: HINSTANCE = GetModuleHandleW(None)?.into();
        let class = w!("PanoramaPanel");
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: hinst,
            lpszClassName: class,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            // Put there by build.rs.
            hIcon: LoadIconW(Some(hinst), PCWSTR(1 as _)).unwrap_or_default(),
            hbrBackground: HBRUSH((COLOR_BTNFACE.0 + 1) as usize as *mut _),
            ..Default::default()
        });
        let window = CreateWindowExW(WINDOW_EX_STYLE(0), class, w!("Panorama"), WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX,
            CW_USEDEFAULT, CW_USEDEFAULT, 640, 792, None, None, Some(hinst), None)?;
        let font = GetStockObject(DEFAULT_GUI_FONT);
        let child = |class: PCWSTR, text: PCWSTR, style: i32, x: i32, y: i32, cx: i32, id: usize| -> windows::core::Result<HWND> {
            let h = CreateWindowExW(WINDOW_EX_STYLE(0), class, text, WS_CHILD | WS_VISIBLE | WINDOW_STYLE(style as u32), x, y, cx, 30,
                Some(window), Some(HMENU(id as *mut _)), Some(hinst), None)?;
            send(h, WM_SETFONT, font.0 as usize, 1);
            Ok(h)
        };
        let mut sliders = Vec::new();
        let mut y = 10;
        for (label, _, min, max, _) in SLIDERS {
            child(w!("STATIC"), label, 0, 14, y + 6, 76, 0)?;
            let h = child(w!("msctls_trackbar32"), w!(""), TBS_NOTICKS as i32, 90, y, 524, 0)?;
            send(h, TBM_SETRANGEMIN, 0, min);
            send(h, TBM_SETRANGEMAX, 0, max);
            // How far a click on the track moves it.
            send(h, TBM_SETPAGESIZE, 0, ((max - min) / 20).max(1));
            sliders.push(h);
            y += ROW;
        }
        y += 6;
        child(w!("BUTTON"), w!("Wrap around me"), 0, 96, y, 124, ID_WRAP)?;
        child(w!("BUTTON"), w!("Bring in front"), 0, 226, y, 124, ID_FRONT)?;
        let toggle = child(w!("BUTTON"), w!("Hide"), 0, 356, y, 124, ID_TOGGLE)?;
        child(w!("BUTTON"), w!("Reset wrist menu"), 0, 486, y, 124, ID_WRIST)?;
        y += ROW + 2;
        let mut switches = Vec::new();
        for (i, (label, _)) in SWITCHES.into_iter().enumerate() {
            let (x, y) = (100 + 256 * (i as i32 % 2), y + ROW * (i as i32 / 2));
            switches.push(child(w!("BUTTON"), label, BS_AUTOCHECKBOX, x, y, 250, ID_SWITCH + i)?);
        }
        y += ROW * SWITCHES.len().div_ceil(2) as i32;
        let status = child(w!("STATIC"), w!(""), 0, 14, y + 6, 600, 0)?;
        let panel = Panel { commands, stats, view, sliders, toggle, switches, status, visible: Cell::new(true) };
        PANEL.with_borrow_mut(|p| *p = Some(panel));
        SetTimer(Some(window), 1, 1000, None);
        if show {
            let _ = ShowWindow(window, SW_SHOWNORMAL);
        }
        Ok(window)
    }
}

/// Says so from a new process, because this one is about to end and take its frozen screens with it.
fn crashed() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::process::Command::new(exe).arg("--crashed").spawn();
    }
}

fn main() {
    unsafe {
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--crashed") {
        let text = w!("Panorama crashed. Open it again to carry on.\n\nWhat happened is in %APPDATA%\\Panorama\\log.txt.");
        unsafe { MessageBoxW(None, text, w!("Panorama"), MB_ICONERROR) };
        return;
    }
    log::start(crashed);
    let arg = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).and_then(|v| v.parse::<u64>().ok());
    let number = arg("--monitor").map(|n| n as usize);
    let result = match arg("--bench") {
        Some(seconds) => bench(number.unwrap_or(1), seconds),
        None if args.iter().any(|a| a == "--window") => preview(),
        None => run(number, args.iter().any(|a| a == "--hidden")),
    };
    if let Err(e) = result {
        log::note(&e);
        unsafe { MessageBoxW(None, &HSTRING::from(e), w!("Panorama"), MB_ICONERROR) };
        std::process::exit(1);
    }
}
