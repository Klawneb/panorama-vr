//! What went wrong, kept in a file, because the released app has no console to print to.
use std::fmt::Display;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;
use windows::core::{w, PCWSTR};
use windows::Win32::Globalization::{GetDateFormatEx, GetTimeFormatEx, ENUM_DATE_FORMATS_FLAGS, TIME_FORMAT_FLAGS};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};

/// Past this, the next start moves it to log-old.txt.
const FULL: u64 = 256 * 1024;

struct Log {
    /// None until `start`, so tests don't write to it.
    path: Option<PathBuf>,
    last: String,
}
static LOG: Mutex<Log> = Mutex::new(Log { path: None, last: String::new() });

/// Starts writing to the file, and records crashes there too.
pub fn start(crashed: fn()) {
    if let Some(folder) = std::env::var_os("APPDATA").map(|p| PathBuf::from(p).join("Panorama")) {
        let _ = fs::create_dir_all(&folder);
        let path = folder.join("log.txt");
        if fs::metadata(&path).is_ok_and(|m| m.len() > FULL) {
            let _ = fs::rename(&path, folder.join("log-old.txt"));
        }
        LOG.lock().unwrap_or_else(|e| e.into_inner()).path = Some(path);
    }
    note(format!("Panorama {} started, Windows build {}", env!("CARGO_PKG_VERSION"), windows_build().unwrap_or("unknown".into())));
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        note(format!("Crashed: {info}"));
        usual(info);
        crashed();
    }));
}

/// Something that repeats, such as every frame failing, is only written once.
pub fn note(text: impl Display) {
    let text = text.to_string();
    // Not `eprintln!`, which panics when there's nowhere to print.
    let _ = writeln!(std::io::stderr(), "{text}");
    // A crash while this was held would otherwise hang here instead of being reported.
    let Ok(mut log) = LOG.try_lock().or_else(|e| match e {
        std::sync::TryLockError::Poisoned(p) => Ok(p.into_inner()),
        busy => Err(busy),
    }) else { return };
    if log.last == text {
        return;
    }
    if let Some(mut file) = log.path.as_ref().and_then(|p| OpenOptions::new().create(true).append(true).open(p).ok()) {
        let _ = writeln!(file, "{}  {text}", when());
    }
    log.last = text;
}

fn when() -> String {
    let (mut d, mut t) = ([0u16; 32], [0u16; 32]);
    unsafe {
        let n = GetDateFormatEx(PCWSTR::null(), ENUM_DATE_FORMATS_FLAGS(0), None, w!("yyyy-MM-dd"), Some(&mut d), PCWSTR::null());
        let m = GetTimeFormatEx(PCWSTR::null(), TIME_FORMAT_FLAGS(0), None, w!("HH:mm:ss"), Some(&mut t));
        let text = |b: &[u16], n: i32| String::from_utf16_lossy(&b[..(n.max(1) - 1) as usize]);
        format!("{} {}", text(&d, n), text(&t, m))
    }
}

fn windows_build() -> Option<String> {
    let mut text = [0u16; 32];
    let mut bytes = size_of_val(&text) as u32;
    let found = unsafe {
        RegGetValueW(HKEY_LOCAL_MACHINE, w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion"), w!("CurrentBuildNumber"), RRF_RT_REG_SZ,
            None, Some(text.as_mut_ptr() as _), Some(&mut bytes))
    };
    found.is_ok().then(|| String::from_utf16_lossy(&text[..(bytes as usize / 2).saturating_sub(1)]))
}
