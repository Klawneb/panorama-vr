//! The time and date, written the way Windows is set to show them, and how long they've been in VR.
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows::core::{w, Owned, PCWSTR};
use windows::Win32::Foundation::FILETIME;
use windows::Win32::Globalization::*;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};

pub fn now() -> (String, String) {
    let text = |b: &[u16], n: i32| String::from_utf16_lossy(&b[..(n.max(1) - 1) as usize]);
    let (mut t, mut d) = ([0u16; 32], [0u16; 64]);
    unsafe {
        let n = GetTimeFormatEx(PCWSTR::null(), TIME_NOSECONDS, None, PCWSTR::null(), Some(&mut t));
        let m = GetDateFormatEx(PCWSTR::null(), ENUM_DATE_FORMATS_FLAGS(0), None, w!("ddd d MMM"), Some(&mut d), PCWSTR::null());
        (text(&t, n), text(&d, m))
    }
}

/// When SteamVR started, so restarting Panorama doesn't lose count. Now, if that can't be found out.
pub fn vr_started() -> Instant {
    let now = Instant::now();
    server_started().and_then(|t| now.checked_sub(t.elapsed().ok()?)).unwrap_or(now)
}

fn server_started() -> Option<SystemTime> {
    /// FILETIMEs count 100 ns units from 1601.
    const TO_1970: u64 = 116_444_736_000_000_000;
    unsafe {
        let all = Owned::new(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?);
        let mut p = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        Process32FirstW(*all, &mut p).ok()?;
        while !p.szExeFile.starts_with(w!("vrserver.exe").as_wide()) {
            Process32NextW(*all, &mut p).ok()?;
        }
        let server = Owned::new(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, p.th32ProcessID).ok()?);
        let [mut start, mut end, mut kernel, mut user] = [FILETIME::default(); 4];
        GetProcessTimes(*server, &mut start, &mut end, &mut kernel, &mut user).ok()?;
        let units = (start.dwHighDateTime as u64) << 32 | start.dwLowDateTime as u64;
        Some(UNIX_EPOCH + Duration::from_nanos(units.checked_sub(TO_1970)? * 100))
    }
}

pub fn in_vr(time: Duration) -> String {
    match (time.as_secs() / 3600, time.as_secs() / 60 % 60) {
        (0, m) => format!("{m}m in VR"),
        (h, m) => format!("{h}h {m}m in VR"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn time_in_vr_reads_naturally() {
        let text = |minutes: u64| in_vr(Duration::from_secs(minutes * 60 + 59));
        assert_eq!([0, 59, 60, 605].map(text), ["0m in VR", "59m in VR", "1h 0m in VR", "10h 5m in VR"]);
    }
}
