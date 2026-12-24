//! Drives the Windows mouse.
use windows::Win32::Foundation::RECT;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

fn send(flags: MOUSE_EVENT_FLAGS, dx: i32, dy: i32, data: i32) {
    let input = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 { mi: MOUSEINPUT { dx, dy, mouseData: data as u32, dwFlags: flags, ..Default::default() } },
    };
    unsafe { SendInput(&[input], size_of::<INPUT>() as i32) };
}

/// Pixel to SendInput's 0..65536 range across all monitors, aimed at the pixel's centre.
fn absolute(pixel: i32, origin: i32, size: i32) -> i32 {
    (((pixel - origin) as i64 * 65536 + 32768) / size.max(1) as i64) as i32
}

/// (0, 0) to (1, 1) across a monitor, as a pixel inside it.
pub fn pixel(rect: &RECT, u: f32, v: f32) -> (i32, i32) {
    let at = |lo: i32, hi: i32, t: f32| (lo + ((hi - lo) as f32 * t) as i32).clamp(lo, hi - 1);
    (at(rect.left, rect.right, u), at(rect.top, rect.bottom, v))
}

pub fn move_to(x: i32, y: i32) {
    let m = |i| unsafe { GetSystemMetrics(i) };
    send(
        MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
        absolute(x, m(SM_XVIRTUALSCREEN), m(SM_CXVIRTUALSCREEN)),
        absolute(y, m(SM_YVIRTUALSCREEN), m(SM_CYVIRTUALSCREEN)),
        0,
    );
}

/// 0 left, 1 right, 2 middle.
pub fn button(which: usize, down: bool) {
    let (d, u) = [
        (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
        (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
        (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
    ][which];
    send(if down { d } else { u }, 0, 0, 0);
}

pub fn wheel(amount: i32) {
    send(MOUSEEVENTF_WHEEL, 0, 0, amount);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_pixel_survives_the_round_trip() {
        // A 1080p monitor left of a 1440p one, as Windows reports it.
        let (origin, size) = (-1920, 1920 + 2560);
        for x in origin..origin + size {
            let back = (absolute(x, origin, size) as i64 * size as i64 / 65536) as i32 + origin;
            assert_eq!(back, x);
        }
    }

    #[test]
    fn edges_stay_on_the_monitor() {
        let r = RECT { left: -1920, top: 278, right: 0, bottom: 1358 };
        assert_eq!(pixel(&r, 0.0, 0.0), (-1920, 278));
        assert_eq!(pixel(&r, 1.0, 1.0), (-1, 1357));
    }
}
