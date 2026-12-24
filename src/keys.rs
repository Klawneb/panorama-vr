//! Types into Windows and asks it what each key says.
use crate::board::{Code, PAUSE};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

fn input(vk: u16, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(vk), wScan: scan, dwFlags: flags, ..Default::default() } },
    }
}

fn send(inputs: &[INPUT]) {
    unsafe { SendInput(inputs, size_of::<INPUT>() as i32) };
}

pub fn key(code: Code, down: bool) {
    let Code::Scan(scan, extended) = code else { return };
    if code == PAUSE {
        // By position alone, Windows would take it for Num Lock.
        return send(&[input(VK_PAUSE.0, scan, if down { KEYBD_EVENT_FLAGS(0) } else { KEYEVENTF_KEYUP })]);
    }
    let mut flags = KEYEVENTF_SCANCODE;
    if extended {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    if !down {
        flags |= KEYEVENTF_KEYUP;
    }
    send(&[input(0, scan, flags)]);
}

pub fn ctrl(letter: u8) {
    let (c, l) = (VK_CONTROL.0, letter as u16);
    let none = KEYBD_EVENT_FLAGS(0);
    send(&[input(c, 0x1D, none), input(l, 0, none), input(l, 0, KEYEVENTF_KEYUP), input(c, 0x1D, KEYEVENTF_KEYUP)]);
}

pub fn caps_on() -> bool {
    unsafe { GetKeyState(VK_CAPITAL.0 as i32) & 1 != 0 }
}

/// The user's own keyboard repeat settings: seconds before repeating, then between repeats.
pub fn repeat() -> (f32, f32) {
    let get = |what, fallback: u32| {
        let mut v = fallback;
        let _ = unsafe { SystemParametersInfoW(what, 0, Some(&mut v as *mut u32 as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) };
        v
    };
    let (delay, speed) = (get(SPI_GETKEYBOARDDELAY, 1).min(3), get(SPI_GETKEYBOARDSPEED, 31).min(31));
    ((delay + 1) as f32 * 0.25, 1.0 / (2.5 + 27.5 * speed as f32 / 31.0))
}

/// The layout of whichever window would receive the typing.
pub fn layout() -> HKL {
    unsafe { GetKeyboardLayout(GetWindowThreadProcessId(GetForegroundWindow(), None)) }
}

/// What a key types: plain, with Shift, with AltGr. Empty if nothing.
pub fn labels(code: Code, layout: HKL) -> [String; 3] {
    let Code::Scan(scan, _) = code else { return Default::default() };
    let vk = unsafe { MapVirtualKeyExW(scan as u32, MAPVK_VSC_TO_VK_EX, Some(layout)) };
    let with = |held: &[VIRTUAL_KEY]| {
        let mut state = [0u8; 256];
        held.iter().for_each(|k| state[k.0 as usize] = 0x80);
        let mut text = [0u16; 8];
        // Flag 4 leaves Windows' accent state alone. Accent keys return a negative count.
        let n = unsafe { ToUnicodeEx(vk, scan as u32, &state, &mut text, 4, Some(layout)) };
        String::from_utf16_lossy(&text[..(n.unsigned_abs() as usize).min(8)]).chars().filter(|c| !c.is_control()).collect()
    };
    [with(&[]), with(&[VK_SHIFT]), with(&[VK_CONTROL, VK_MENU])]
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::core::w;

    #[test]
    fn named_keys_are_what_they_say() {
        let expect = [
            ("Esc", VK_ESCAPE), ("F1", VK_F1), ("F2", VK_F2), ("F3", VK_F3), ("F4", VK_F4), ("F5", VK_F5), ("F6", VK_F6),
            ("F7", VK_F7), ("F8", VK_F8), ("F9", VK_F9), ("F10", VK_F10), ("F11", VK_F11), ("F12", VK_F12),
            ("PrtSc", VK_SNAPSHOT), ("ScrLk", VK_SCROLL), ("Insert", VK_INSERT), ("Home", VK_HOME), ("PgUp", VK_PRIOR),
            ("Delete", VK_DELETE), ("End", VK_END), ("PgDn", VK_NEXT), ("↑", VK_UP), ("←", VK_LEFT), ("↓", VK_DOWN), ("→", VK_RIGHT),
        ];
        let uk = unsafe { LoadKeyboardLayoutW(w!("00000809"), KLF_NOTELLSHELL) }.unwrap();
        let keys = crate::board::Board::default().keys;
        for (label, vk) in expect {
            let Code::Scan(scan, extended) = keys.iter().find(|k| k.label == label).expect(label).code else { panic!("{label}") };
            let scan = scan as u32 | if extended { 0xE000 } else { 0 };
            assert_eq!(unsafe { MapVirtualKeyExW(scan, MAPVK_VSC_TO_VK_EX, Some(uk)) }, vk.0 as u32, "{label}");
        }
    }

    #[test]
    fn uk_layout_is_labelled_correctly() {
        let uk = unsafe { LoadKeyboardLayoutW(w!("00000809"), KLF_NOTELLSHELL) }.unwrap();
        let l = |scan| labels(Code::Scan(scan, false), uk);
        assert_eq!(l(0x10)[..2], ["q", "Q"]);
        assert_eq!(l(0x03)[..2], ["2", "\""]);
        assert_eq!(l(0x04)[..2], ["3", "£"]);
        assert_eq!(l(0x05), ["4", "$", "€"]);
        assert_eq!(l(0x28)[..2], ["'", "@"]);
        assert_eq!(l(0x2B)[..2], ["#", "~"]);
        assert_eq!(l(0x56)[..2], ["\\", "|"]);
    }
}
