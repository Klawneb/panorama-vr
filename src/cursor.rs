//! Windows' own mouse pointers, big and sharp enough for the end of a laser.
use crate::capture;
use glam::Vec2;
use std::collections::HashMap;
use std::rc::Rc;
use windows::core::{w, Result, HSTRING, PCWSTR};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Graphics::Direct3D11::{ID3D11Device, ID3D11Texture2D};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ};
use windows::Win32::UI::WindowsAndMessaging::*;

/// Pixels across. Cursor files hold several sizes, and this is one of the usual ones.
const SIZE: u32 = 96;
/// Apps can make their own of any size. Bigger than this many times a normal one would only be in the way.
const BIGGEST: f32 = 3.0;

/// Windows' standard ones, and what the registry calls the files for them.
const STANDARD: [(PCWSTR, PCWSTR); 13] = [
    (IDC_ARROW, w!("Arrow")),
    (IDC_HAND, w!("Hand")),
    (IDC_IBEAM, w!("IBeam")),
    (IDC_WAIT, w!("Wait")),
    (IDC_APPSTARTING, w!("AppStarting")),
    (IDC_CROSS, w!("Crosshair")),
    (IDC_SIZEALL, w!("SizeAll")),
    (IDC_SIZENS, w!("SizeNS")),
    (IDC_SIZEWE, w!("SizeWE")),
    (IDC_SIZENWSE, w!("SizeNWSE")),
    (IDC_SIZENESW, w!("SizeNESW")),
    (IDC_NO, w!("No")),
    (IDC_HELP, w!("Help")),
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pointer {
    Arrow,
    Hand,
    /// Whichever one Windows is showing now.
    Current,
}

/// Pixels of a pointer, with their colours already multiplied by alpha.
pub struct Picture {
    pub size: (u32, u32),
    /// The spot that does the clicking, 0 to 1 across and down.
    pub hot: Vec2,
    /// More than one if it's animated.
    pub frames: Vec<Vec<[u8; 4]>>,
    pub frame_seconds: f32,
    /// How wide it is next to an arrow, counting the empty space around both.
    pub scale: f32,
}

/// A pointer ready to show.
pub struct Shape {
    pub frames: Vec<ID3D11Texture2D>,
    pub frame_seconds: f32,
    pub hot: Vec2,
    /// Height divided by width.
    pub tall: f32,
    pub scale: f32,
}

pub struct Cursors {
    device: ID3D11Device,
    /// Windows' handles for the standard ones, in the same order.
    handles: Vec<HCURSOR>,
    standard: HashMap<usize, Option<Rc<Shape>>>,
    /// The last one that an app made itself.
    custom: Option<(HCURSOR, Option<Rc<Shape>>)>,
}

impl Cursors {
    pub fn new(device: &ID3D11Device) -> Cursors {
        let handles = STANDARD.iter().map(|(id, _)| unsafe { LoadCursorW(None, *id) }.unwrap_or_default()).collect();
        Cursors { device: device.clone(), handles, standard: HashMap::new(), custom: None }
    }

    /// None while an app is hiding it, as games and videos do.
    pub fn get(&mut self, pointer: Pointer) -> Option<Rc<Shape>> {
        match pointer {
            Pointer::Arrow => self.standard(0),
            Pointer::Hand => self.standard(1).or_else(|| self.standard(0)),
            Pointer::Current => {
                let Some(handle) = current() else { return self.standard(0) };
                if handle.is_invalid() {
                    return None;
                }
                match self.handles.iter().position(|h| *h == handle) {
                    Some(i) => self.standard(i),
                    None => self.custom(handle),
                }
                .or_else(|| self.standard(0))
            }
        }
    }

    fn standard(&mut self, i: usize) -> Option<Rc<Shape>> {
        let (device, handle) = (&self.device, self.handles[i]);
        self.standard.entry(i).or_insert_with(|| ready(device, standard(i).or_else(|_| picture(handle)))).clone()
    }

    fn custom(&mut self, handle: HCURSOR) -> Option<Rc<Shape>> {
        if self.custom.as_ref().is_none_or(|c| c.0 != handle) {
            self.custom = Some((handle, ready(&self.device, picture(handle))));
        }
        self.custom.as_ref().and_then(|c| c.1.clone())
    }
}

/// What Windows is showing. Null if an app is hiding it, and None if Windows won't say.
fn current() -> Option<HCURSOR> {
    let mut info = CURSORINFO { cbSize: size_of::<CURSORINFO>() as u32, ..Default::default() };
    unsafe { GetCursorInfo(&mut info) }.ok()?;
    match info.flags {
        CURSOR_SHOWING => Some(info.hCursor),
        // Put away because of a touch screen or pen, not by an app.
        CURSOR_SUPPRESSED => None,
        _ => Some(HCURSOR::default()),
    }
}

fn ready(device: &ID3D11Device, picture: Result<Picture>) -> Option<Rc<Shape>> {
    let p = picture.ok()?;
    let (w, h) = p.size;
    let texture = |f: &Vec<[u8; 4]>| capture::image(device, w, h, |x, y| f[(y * h as f32) as usize * w as usize + (x * w as f32) as usize]);
    let frames = p.frames.iter().map(texture).collect::<Result<Vec<_>>>().ok()?;
    Some(Rc::new(Shape { frames, frame_seconds: p.frame_seconds, hot: p.hot, tall: h as f32 / w as f32, scale: p.scale }))
}

/// One of the standard pointers, from the file chosen in Windows' settings so that it's sharp.
pub fn standard(i: usize) -> Result<Picture> {
    let (id, name) = STANDARD[i];
    let size = SIZE as i32;
    let file = file(name);
    let (handle, frames, frame_seconds) = unsafe {
        match file.as_ref().and_then(|f| LoadImageW(None, f, IMAGE_CURSOR, size, size, LR_LOADFROMFILE).ok()) {
            Some(h) => {
                let (frames, seconds) = std::fs::read(file.unwrap().to_os_string()).ok().and_then(|b| animation(&b)).unwrap_or((1, 1.0));
                (h, frames, seconds)
            }
            // No file means the one built into Windows.
            None => (CopyImage(HANDLE(LoadCursorW(None, id)?.0), IMAGE_CURSOR, size, size, LR_COPYFROMRESOURCE)?, 1, 1.0),
        }
    };
    let handle = HCURSOR(handle.0);
    let drawn = draw(handle, frames, frame_seconds);
    let _ = unsafe { DestroyCursor(handle) };
    drawn.map(|p| Picture { scale: 1.0, ..p })
}

/// An app's icon, which Windows keeps the same way as a pointer.
pub fn icon(handle: HICON) -> Option<Picture> {
    draw(HCURSOR(handle.0), 1, 1.0).ok()
}

/// Any other pointer, at the size it was made.
fn picture(handle: HCURSOR) -> Result<Picture> {
    draw(handle, 1, 1.0)
}

fn file(name: PCWSTR) -> Option<HSTRING> {
    let mut path = [0u16; 520];
    let mut bytes = size_of_val(&path) as u32;
    // Fills in things like %SystemRoot% by itself.
    let found = unsafe { RegGetValueW(HKEY_CURRENT_USER, w!("Control Panel\\Cursors"), name, RRF_RT_REG_SZ, None, Some(path.as_mut_ptr() as _), Some(&mut bytes)) };
    let length = path.iter().position(|c| *c == 0)?;
    (found.is_ok() && length > 0).then(|| HSTRING::from_wide(&path[..length]))
}

/// How many steps an animated cursor file has, and how long each lasts.
fn animation(file: &[u8]) -> Option<(u32, f32)> {
    if file.get(..4)? != b"RIFF" || file.get(8..12)? != b"ACON" {
        return None;
    }
    let header = file.windows(4).position(|w| w == b"anih")? + 8;
    let field = |i: usize| Some(u32::from_le_bytes(file.get(header + i * 4..header + i * 4 + 4)?.try_into().ok()?));
    // Rates are in sixtieths of a second.
    Some((field(2)?.clamp(1, 64), field(7)?.max(1) as f32 / 60.0))
}

fn draw(handle: HCURSOR, frames: u32, frame_seconds: f32) -> Result<Picture> {
    unsafe {
        let mut info = ICONINFO::default();
        GetIconInfo(handle.into(), &mut info)?;
        let mut b = BITMAP::default();
        let both = info.hbmColor.is_invalid();
        let of = if both { info.hbmMask } else { info.hbmColor };
        GetObjectW(of.into(), size_of::<BITMAP>() as i32, Some(&mut b as *mut _ as _));
        let _ = (DeleteObject(info.hbmMask.into()), DeleteObject(info.hbmColor.into()));
        // Black and white ones keep both their masks in one picture, one above the other.
        let (w, h) = (b.bmWidth, if both { b.bmHeight / 2 } else { b.bmHeight });
        if !(1..=512).contains(&w) || !(1..=512).contains(&h) {
            return Err(windows::Win32::Foundation::E_INVALIDARG.into());
        }
        let frames = (0..frames).map_while(|i| pixels(handle, w, h, i).ok()).collect::<Vec<_>>();
        if frames.is_empty() {
            return Err(windows::Win32::Foundation::E_FAIL.into());
        }
        let hot = Vec2::new((info.xHotspot as f32 + 0.5) / w as f32, (info.yHotspot as f32 + 0.5) / h as f32);
        let scale = (w as f32 / GetSystemMetrics(SM_CXCURSOR).max(1) as f32).min(BIGGEST);
        Ok(Picture { size: (w as u32, h as u32), hot, frames, frame_seconds, scale })
    }
}

/// Draws it on black and on white. The difference says how see-through it is, whatever kind of cursor it is.
fn pixels(handle: HCURSOR, w: i32, h: i32, step: u32) -> Result<Vec<[u8; 4]>> {
    let count = (w * h) as usize;
    unsafe {
        let dc = CreateCompatibleDC(None);
        let header = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() };
        let mut bits = std::ptr::null_mut();
        let bitmap = CreateDIBSection(Some(dc), &BITMAPINFO { bmiHeader: header, ..Default::default() }, DIB_RGB_COLORS, &mut bits, None, 0);
        let on = |shade: u8| -> Result<Vec<[u8; 4]>> {
            std::ptr::write_bytes(bits as *mut u8, shade, count * 4);
            DrawIconEx(dc, 0, 0, handle.into(), w, h, step, None, DI_NORMAL)?;
            let _ = GdiFlush();
            Ok(std::slice::from_raw_parts(bits as *const [u8; 4], count).to_vec())
        };
        let drawn = bitmap.and_then(|bitmap| {
            let old = SelectObject(dc, bitmap.into());
            let both = on(0).and_then(|black| Ok((black, on(255)?)));
            SelectObject(dc, old);
            let _ = DeleteObject(bitmap.into());
            both
        });
        let _ = DeleteDC(dc);
        let (black, white) = drawn?;
        Ok(cut_out(&black, &white, w as usize))
    }
}

/// From BGR on black and on white to RGBA. Parts that would invert what's behind them can't do that in VR,
/// so they become black with a white edge, which shows up on anything.
fn cut_out(black: &[[u8; 4]], white: &[[u8; 4]], w: usize) -> Vec<[u8; 4]> {
    let inverts: Vec<bool> = black.iter().zip(white).map(|(b, w)| b[1] as i32 - w[1] as i32 > 128).collect();
    let mut out: Vec<[u8; 4]> = black.iter().zip(white).zip(&inverts).map(|((b, w), inverts)| {
        let clear = (0..3).map(|c| w[c].saturating_sub(b[c])).max().unwrap();
        if *inverts { [0, 0, 0, 255] } else { [b[2], b[1], b[0], 255 - clear] }
    }).collect();
    if inverts.contains(&true) {
        let edge = (w as i32 / 40).max(1);
        let h = (out.len() / w) as i32;
        for i in 0..out.len() {
            let (x, y) = ((i % w) as i32, (i / w) as i32);
            let near = |dx: i32, dy: i32| {
                let (x, y) = (x + dx, y + dy);
                (0..w as i32).contains(&x) && (0..h).contains(&y) && inverts[y as usize * w + x as usize]
            };
            if out[i][3] == 0 && (-edge..=edge).any(|dy| (-edge..=edge).any(|dx| near(dx, dy))) {
                out[i] = [255; 4];
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cuts_pointers_out_of_what_they_were_drawn_on() {
        // Nothing, solid red, half see-through blue, and inverting.
        let black = [[0, 0, 0, 0], [0, 0, 255, 0], [128, 0, 0, 0], [255, 255, 255, 0]];
        let white = [[255, 255, 255, 0], [0, 0, 255, 0], [255, 127, 127, 0], [0, 0, 0, 0]];
        let edge = [255; 4];
        assert_eq!(cut_out(&black[..3], &white[..3], 3), [[0; 4], [255, 0, 0, 255], [0, 0, 128, 128]]);
        let row = |a: &[[u8; 4]; 4]| [a[0], a[3], a[0], a[0]];
        assert_eq!(cut_out(&row(&black), &row(&white), 4), [edge, [0, 0, 0, 255], edge, [0; 4]]);
    }

    #[test]
    fn standard_pointers_load_sharp_with_their_tips_in_the_right_place() {
        for (i, (_, name)) in STANDARD.iter().enumerate() {
            let p = standard(i).unwrap();
            let name = unsafe { name.to_string() }.unwrap();
            assert_eq!(p.size, (SIZE, SIZE), "{name}");
            assert!(p.hot.cmpgt(Vec2::ZERO).all() && p.hot.cmplt(Vec2::ONE).all(), "{name} {}", p.hot);
            for f in &p.frames {
                assert!(f.iter().any(|c| c[3] > 250) && f.iter().any(|c| c[3] == 0), "{name}");
                assert!(f.iter().all(|c| c[..3].iter().all(|v| *v <= c[3].saturating_add(2))), "{name}");
            }
        }
    }

    #[test]
    fn reads_how_long_animations_last() {
        let mut file = b"RIFF\0\0\0\0ACONanih\x24\0\0\0".to_vec();
        for v in [36u32, 18, 18, 0, 0, 0, 0, 3, 1] {
            file.extend(v.to_le_bytes());
        }
        assert_eq!(animation(&file), Some((18, 0.05)));
        assert_eq!(animation(&file[..30]), None);
        assert_eq!(animation(b"\0\0\x02\0"), None);
    }
}
