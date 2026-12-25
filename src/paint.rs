//! Draws the keyboard and menus.
use crate::board::{Board, Kind, ALTGR, SHIFT, SIZE};
use crate::menu::{Icon, Look, Menu, LIST, SLIDER_INSET};
use glam::{Affine2, Vec2};
use crate::window::Image;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use windows::core::{w, Interface, Result, BOOL, PCWSTR};
use windows_numerics::{Matrix3x2, Vector2};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::{IDXGIDevice, IDXGISurface};

/// In Windows' icon font.
const CLOSE: char = '\u{E711}';
const TICK: char = '\u{E73E}';

/// Pixels per key unit.
const UNIT: f32 = 100.0;
pub const KEYBOARD: (u32, u32) = ((SIZE.0 * UNIT + 0.5) as u32, (SIZE.1 * UNIT + 0.5) as u32);
/// Includes the curves either side where it joins what it closes.
pub const TAB: (u32, u32) = (156, 70);

// One look for everything: dark panels with a thin outline, holding rounded tiles. Green means on, or how much.
const BACK: u32 = 0x15181D;
const EDGE: u32 = 0x414954;
const KEY: u32 = 0x282D35;
const SPECIAL: u32 = 0x1F232A;
const HOVER: u32 = 0x56626F;
const DOWN: u32 = 0xE8ECEF;
const LATCHED: u32 = 0x2C7F6E;
const ACCENT: u32 = 0x55CDB1;
const TEXT: u32 = 0xF2F4F5;
const DIM: u32 = 0x9AA5B0;
const DARK: u32 = 0x15181D;

/// Corners of panels, and of the tiles on them.
const PANEL_ROUND: f32 = 26.0;
const ROUND: f32 = 14.0;
/// Outline thickness.
const LINE: f32 = 2.0;
/// Radius of the curve where a tab meets an edge.
const FLARE: f32 = 18.0;

fn color(hex: u32) -> D2D1_COLOR_F {
    let c = |shift: u32| ((hex >> shift) & 255) as f32 / 255.0;
    D2D1_COLOR_F { r: c(16), g: c(8), b: c(0), a: 1.0 }
}

/// Direct2D and the fonts, shared by everything that's drawn.
pub struct Kit {
    device: ID3D11Device,
    context: ID2D1DeviceContext,
    brush: ID2D1SolidColorBrush,
    clock: IDWriteTextFormat,
    big: IDWriteTextFormat,
    menu: IDWriteTextFormat,
    left: IDWriteTextFormat,
    right: IDWriteTextFormat,
    word: IDWriteTextFormat,
    small: IDWriteTextFormat,
    /// Explanations, which can take several lines.
    about: IDWriteTextFormat,
    /// Under the icons on tall buttons.
    caption: IDWriteTextFormat,
    /// The names of gauges.
    label: IDWriteTextFormat,
    title: IDWriteTextFormat,
    date: IDWriteTextFormat,
    date_right: IDWriteTextFormat,
    icon: IDWriteTextFormat,
    icon_big: IDWriteTextFormat,
    fonts: IDWriteFactory,
    factory: ID2D1Factory1,
    /// Lines without spikes at sharp corners.
    soft: ID2D1StrokeStyle1,
    /// Apps' icons, for the list that's open.
    pictures: RefCell<HashMap<usize, ID2D1Bitmap1>>,
}

impl Kit {
    pub fn new(device: &ID3D11Device) -> Result<Rc<Kit>> {
        unsafe {
            let factory: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_MULTI_THREADED, None)?;
            let context = factory.CreateDevice(&device.cast::<IDXGIDevice>()?)?.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            // Coloured-fringe smoothing assumes a flat monitor. This gets viewed at an angle through a lens.
            context.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let fonts: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            // Windows 11's icons, or Windows 10's, which have the same numbers.
            let (mut all, mut at, mut found) = (None, 0, BOOL(0));
            fonts.GetSystemFontCollection(&mut all, false)?;
            all.unwrap().FindFamilyName(w!("Segoe Fluent Icons"), &mut at, &mut found)?;
            let icons = if found.as_bool() { w!("Segoe Fluent Icons") } else { w!("Segoe MDL2 Assets") };
            let face = |family: PCWSTR, px: f32, weight, align| -> Result<IDWriteTextFormat> {
                let f = fonts.CreateTextFormat(family, None, weight, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, px, PCWSTR(w!("en-GB").0))?;
                f.SetTextAlignment(align)?;
                f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
                f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                Ok(f)
            };
            let font = |px, weight, align| face(w!("Segoe UI"), px, weight, align);
            let (normal, bold, centre) = (DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER);
            // Window titles can be too long for where they go, so they end in dots.
            let left = font(34.0, bold, DWRITE_TEXT_ALIGNMENT_LEADING)?;
            let trim = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() };
            left.SetTrimming(&trim, &fonts.CreateEllipsisTrimmingSign(&left)?)?;
            let about = font(26.0, normal, DWRITE_TEXT_ALIGNMENT_LEADING)?;
            about.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP)?;
            about.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR)?;
            Ok(Rc::new(Kit {
                device: device.clone(),
                brush: context.CreateSolidColorBrush(&color(TEXT), None)?,
                clock: font(64.0, bold, DWRITE_TEXT_ALIGNMENT_LEADING)?,
                big: font(44.0, normal, centre)?,
                menu: font(34.0, bold, centre)?,
                left,
                right: font(34.0, normal, DWRITE_TEXT_ALIGNMENT_TRAILING)?,
                word: font(28.0, bold, centre)?,
                small: font(26.0, normal, centre)?,
                about,
                caption: font(22.0, bold, centre)?,
                label: font(22.0, normal, DWRITE_TEXT_ALIGNMENT_LEADING)?,
                title: font(44.0, bold, DWRITE_TEXT_ALIGNMENT_LEADING)?,
                date: font(28.0, normal, DWRITE_TEXT_ALIGNMENT_LEADING)?,
                date_right: font(28.0, normal, DWRITE_TEXT_ALIGNMENT_TRAILING)?,
                icon: face(icons, 32.0, normal, centre)?,
                icon_big: face(icons, 42.0, normal, centre)?,
                fonts,
                soft: factory.CreateStrokeStyle(&D2D1_STROKE_STYLE_PROPERTIES1 { lineJoin: D2D1_LINE_JOIN_ROUND, ..Default::default() }, None)?,
                factory,
                context,
                pictures: RefCell::default(),
            }))
        }
    }

    /// Gets a picture ready to be drawn as `Icon::Picture(number)`.
    pub fn keep_picture(&self, number: usize, image: &Image) -> Result<()> {
        let (width, height) = image.size;
        let properties = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_R8G8B8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: 96.0,
            dpiY: 96.0,
            ..Default::default()
        };
        let bitmap = unsafe { self.context.CreateBitmap(D2D_SIZE_U { width, height }, Some(image.pixels.as_ptr() as _), width * 4, &properties)? };
        self.pictures.borrow_mut().insert(number, bitmap);
        Ok(())
    }

    pub fn forget_pictures(&self) {
        self.pictures.borrow_mut().clear();
    }

    fn tile(&self, [x, y, w, h]: [f32; 4], radius: f32, fill: u32) {
        let rect = D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h };
        unsafe {
            self.brush.SetColor(&color(fill));
            self.context.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect, radiusX: radius, radiusY: radius }, &self.brush);
        }
    }

    /// Draws from here on turned by some degrees, squashed to `tall` of its height, and moved by (x, y).
    fn transform(&self, degrees: f32, tall: f32, x: f32, y: f32) {
        let [a, b, c, d, e, f] = Affine2::from_scale_angle_translation(Vec2::new(1.0, tall), degrees.to_radians(), Vec2::new(x, y)).to_cols_array();
        unsafe { self.context.SetTransform(&Matrix3x2 { m11: a, m12: b, m21: c, m22: d, m31: e, m32: f }) }
    }

    /// A panel's background.
    fn plate(&self, [x, y, w, h]: [f32; 4]) {
        self.tile([x, y, w, h], PANEL_ROUND, EDGE);
        self.tile([x + LINE, y + LINE, w - LINE * 2.0, h - LINE * 2.0], PANEL_ROUND - LINE, BACK);
    }

    /// Something that hangs from an edge at its top, turning out into it at both sides.
    fn hanging(&self, [x, y, w, h]: [f32; 4]) -> Result<ID2D1PathGeometry1> {
        let (r, f, right, bottom) = (PANEL_ROUND, FLARE, x + w, y + h);
        unsafe {
            let shape = self.factory.CreatePathGeometry()?;
            let pen = shape.Open()?;
            let arc = |x: f32, y: f32, radius: f32, clockwise: bool| {
                pen.AddArc(&D2D1_ARC_SEGMENT {
                    point: Vector2 { x, y },
                    size: D2D_SIZE_F { width: radius, height: radius },
                    rotationAngle: 0.0,
                    sweepDirection: if clockwise { D2D1_SWEEP_DIRECTION_CLOCKWISE } else { D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE },
                    arcSize: D2D1_ARC_SIZE_SMALL,
                })
            };
            pen.BeginFigure(Vector2 { x: x - f, y }, D2D1_FIGURE_BEGIN_FILLED);
            pen.AddLine(Vector2 { x: right + f, y });
            arc(right, y + f, f, false);
            pen.AddLine(Vector2 { x: right, y: bottom - r });
            arc(right - r, bottom, r, true);
            pen.AddLine(Vector2 { x: x + r, y: bottom });
            arc(x, bottom - r, r, true);
            pen.AddLine(Vector2 { x, y: y + f });
            arc(x - f, y, f, false);
            pen.EndFigure(D2D1_FIGURE_END_CLOSED);
            pen.Close()?;
            Ok(shape)
        }
    }

    /// Backgrounds of things that hang from an edge or each other, as one shape with one outline.
    fn hang(&self, all: &[[f32; 4]]) -> Result<()> {
        let shapes = all.iter().map(|r| self.hanging(*r)).collect::<Result<Vec<_>>>()?;
        unsafe {
            self.brush.SetColor(&color(EDGE));
            shapes.iter().for_each(|s| self.context.DrawGeometry(s, &self.brush, LINE * 2.0, &self.soft));
            self.brush.SetColor(&color(BACK));
            shapes.iter().for_each(|s| self.context.FillGeometry(s, &self.brush, None));
        }
        Ok(())
    }

    /// The button on a tab. Gives the colour for what's on it.
    fn pill(&self, [x, y, w, h]: [f32; 4], hover: bool, down: bool) -> u32 {
        if hover || down {
            self.tile([x + 8.0, y + 8.0, w - 16.0, h - 16.0], ROUND, if down { DOWN } else { HOVER });
        }
        if down { DARK } else { TEXT }
    }

    fn arrow(&self, [x, y, w, h]: [f32; 4], degrees: f32, ink: u32) {
        for side in [-1.0f32, 1.0] {
            let middle = Affine2::from_angle(degrees.to_radians()).transform_point2(Vec2::new(side * 11.0, 0.0));
            self.transform(degrees - 40.0 * side, 1.0, x + w / 2.0 + middle.x, y + h / 2.0 + middle.y);
            self.tile([-17.5, -3.5, 35.0, 7.0], 3.5, ink);
        }
        self.transform(0.0, 1.0, 0.0, 0.0);
    }

    fn icon(&self, icon: Icon, big: bool, [x, y, w, h]: [f32; 4], ink: u32) {
        match icon {
            Icon::Glyph(c) => self.text(c.encode_utf8(&mut [0; 4]), if big { &self.icon_big } else { &self.icon }, [x, y, w, h], ink),
            Icon::Picture(n) => {
                let pictures = self.pictures.borrow();
                let Some(picture) = pictures.get(&n) else { return };
                let size = unsafe { picture.GetSize() };
                // Fitted to a square in the middle, a little bigger than the other icons.
                let scale = 44.0 / size.width.max(size.height);
                let (w2, h2) = (size.width * scale / 2.0, size.height * scale / 2.0);
                let (cx, cy) = (x + w / 2.0, y + h / 2.0);
                let rect = D2D_RECT_F { left: cx - w2, top: cy - h2, right: cx + w2, bottom: cy + h2 };
                unsafe { self.context.DrawBitmap(picture, Some(&rect), 1.0, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None) };
            }
            // A curved screen from the front: its sides are nearer, so they're taller.
            Icon::Curve => {
                let (cx, cy) = (x + w / 2.0, y + h / 2.0 - 1.5);
                for i in -34..=34 {
                    let across = i as f32 / 34.0;
                    let tall = 8.0 + 5.0 * across * across;
                    for up in [-tall, tall] {
                        self.tile([cx + across * 17.0 - 1.4, cy + up - 1.4, 2.8, 2.8], 1.4, ink);
                    }
                }
                for side in [-17.0, 17.0] {
                    self.tile([cx + side - 1.4, cy - 14.4, 2.8, 28.8], 1.4, ink);
                }
            }
            // A screen with the squares that stand for see-through in picture editors, over half of it.
            Icon::Opacity => {
                let (left, top) = (x + w / 2.0 - 18.0, y + h / 2.0 - 15.0);
                for [x, y, w, h] in [[0.0, 0.0, 36.0, 2.8], [0.0, 24.2, 36.0, 2.8], [0.0, 0.0, 2.8, 27.0], [33.2, 0.0, 2.8, 27.0]] {
                    self.tile([left + x, top + y, w, h], 1.4, ink);
                }
                for i in (0..12).filter(|i| (i / 3 + i % 3) % 2 == 0) {
                    self.tile([left + 17.6 + (i % 3) as f32 * 5.2, top + 2.8 + (i / 3) as f32 * 5.35, 5.2, 5.35], 0.0, ink);
                }
            }
            // A wristwatch.
            Icon::Watch => {
                let (cx, cy) = (x + w / 2.0, y + h / 2.0);
                let rect = D2D_RECT_F { left: cx - 11.0, top: cy - 10.0, right: cx + 11.0, bottom: cy + 10.0 };
                unsafe {
                    self.brush.SetColor(&color(ink));
                    self.context.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect, radiusX: 5.0, radiusY: 5.0 }, &self.brush, 2.8, None);
                }
                // The strap, then the hands.
                for up in [-15.5, 15.5] {
                    self.tile([cx - 6.0, cy + up - 3.5, 12.0, 7.0], 2.0, ink);
                }
                self.tile([cx - 1.3, cy - 5.5, 2.6, 7.0], 1.3, ink);
                self.tile([cx - 1.3, cy - 1.1, 6.5, 2.6], 1.3, ink);
            }
            // A curved screen and someone in the middle of it, from above.
            Icon::Wrap => {
                let (cx, cy) = (x + w / 2.0, y + h / 2.0 + 6.0);
                for i in -40..=40 {
                    let a = (i as f32 * 2.0).to_radians();
                    self.tile([cx + a.sin() * 17.0 - 1.4, cy - a.cos() * 17.0 - 1.4, 2.8, 2.8], 1.4, ink);
                }
                self.tile([cx - 4.5, cy - 3.5, 9.0, 9.0], 4.5, ink);
            }
        }
    }

    fn width(&self, text: &str, font: &IDWriteTextFormat) -> f32 {
        let text: Vec<u16> = text.encode_utf16().collect();
        let mut m = DWRITE_TEXT_METRICS::default();
        let measured = unsafe { self.fonts.CreateTextLayout(&text, font, 1000.0, 100.0).and_then(|l| l.GetMetrics(&mut m)) };
        measured.map_or(0.0, |_| m.width)
    }

    fn text(&self, text: &str, font: &IDWriteTextFormat, [x, y, w, h]: [f32; 4], fill: u32) {
        let text: Vec<u16> = text.encode_utf16().collect();
        let rect = D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h };
        unsafe {
            self.brush.SetColor(&color(fill));
            self.context.DrawText(&text, font, &rect, &self.brush, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
        }
    }
}

/// Something to draw on, sized for one overlay.
pub struct Painter {
    kit: Rc<Kit>,
    /// A few, because SteamVR may still be reading the last one.
    targets: Vec<(ID3D11Texture2D, ID2D1Bitmap1)>,
    next: usize,
    size: (u32, u32),
}

impl Painter {
    pub fn new(kit: &Rc<Kit>, size: (u32, u32)) -> Result<Painter> {
        unsafe {
            let desc = D3D11_TEXTURE2D_DESC {
                Width: size.0,
                Height: size.1,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
                CPUAccessFlags: 0,
                MiscFlags: D3D11_RESOURCE_MISC_SHARED.0 as u32,
            };
            let mut targets = Vec::new();
            for _ in 0..3 {
                let mut t = None;
                kit.device.CreateTexture2D(&desc, None, Some(&mut t))?;
                let t: ID3D11Texture2D = t.unwrap();
                let properties = D2D1_BITMAP_PROPERTIES1 {
                    pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                    dpiX: 96.0,
                    dpiY: 96.0,
                    bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                    ..Default::default()
                };
                let bitmap = kit.context.CreateBitmapFromDxgiSurface(&t.cast::<IDXGISurface>()?, Some(&properties))?;
                targets.push((t, bitmap));
            }
            Ok(Painter { kit: kit.clone(), targets, next: 0, size })
        }
    }

    fn draw(&mut self, contents: impl Fn(&Kit) -> Result<()>) -> Result<ID3D11Texture2D> {
        self.next = (self.next + 1) % self.targets.len();
        let (texture, bitmap) = self.targets[self.next].clone();
        let kit = &self.kit;
        unsafe {
            kit.context.SetTarget(&bitmap);
            kit.context.BeginDraw();
            kit.context.Clear(Some(&D2D1_COLOR_F::default()));
            let drawn = contents(kit);
            kit.context.EndDraw(None, None)?;
            drawn?;
            kit.device.GetImmediateContext()?.Flush();
        }
        Ok(texture)
    }

    pub fn keyboard(&mut self, board: &Board, labels: &[[String; 3]]) -> Result<ID3D11Texture2D> {
        self.draw(|p| {
            p.plate([0.0, 0.0, KEYBOARD.0 as f32, KEYBOARD.1 as f32]);
            for (i, k) in board.keys.iter().enumerate() {
                let [x, y, w, h] = k.rect.map(|v| v * UNIT);
                let tile = [x + 4.0, y + 4.0, w - 8.0, h - 8.0];
                let lit = match k.kind {
                    Kind::Mod(m) => board.active(m),
                    _ => k.label == "Caps" && board.caps,
                };
                let (fill, ink) = if board.is_down(i) {
                    (DOWN, DARK)
                } else if board.hover.contains(&Some(i)) {
                    (HOVER, TEXT)
                } else if lit {
                    (LATCHED, TEXT)
                } else {
                    (if k.kind == Kind::Char || k.label.is_empty() { KEY } else { SPECIAL }, TEXT)
                };
                p.tile(tile, ROUND, fill);
                if k.kind != Kind::Char {
                    let arrow = "←↑↓→".contains(k.label) && !k.label.is_empty();
                    p.text(k.label, if arrow { &p.big } else { &p.word }, tile, ink);
                    continue;
                }
                let [plain, shifted, altgr] = &labels[i];
                let letter = plain.chars().all(char::is_alphabetic);
                let shift = board.active(SHIFT) ^ (letter && board.caps);
                let main = if board.active(ALTGR) { altgr } else if shift { shifted } else { plain };
                p.text(main, &p.big, tile, ink);
                if !letter && !board.active(ALTGR) {
                    let other = if shift { plain } else { shifted };
                    let corner = [tile[0] + 6.0, tile[1] + 2.0, 30.0, 34.0];
                    p.text(other, &p.small, corner, if board.is_down(i) { DARK } else { DIM });
                }
            }
            Ok(())
        })
    }

    /// Stands on the top edge of what it closes.
    pub fn close_tab(&mut self, hover: bool) -> Result<ID3D11Texture2D> {
        let (w, h) = (self.size.0 as f32, self.size.1 as f32);
        self.draw(|p| {
            // Drawn upside down, as tabs hang.
            p.transform(0.0, -1.0, 0.0, h);
            p.hang(&[[FLARE + LINE, 0.0, w - (FLARE + LINE) * 2.0, h - LINE]])?;
            p.transform(0.0, 1.0, 0.0, 0.0);
            let button = [FLARE + LINE, LINE, w - (FLARE + LINE) * 2.0, h - LINE];
            let ink = p.pill(button, hover, false);
            p.icon(Icon::Glyph(CLOSE), false, button, ink);
            Ok(())
        })
    }

    pub fn menu(&mut self, menu: &Menu) -> Result<ID3D11Texture2D> {
        self.draw(|p| {
            let arrow = menu.items.iter().enumerate().find_map(|(i, item)| match item.look {
                Look::Arrow(degrees) => Some((i, item.rect, degrees)),
                _ => None,
            });
            if let Some((i, [x, y, w, h], degrees)) = arrow {
                let [left, top, wide, tall] = menu.back;
                // Drawn hanging down, so turned over if it stands up.
                if y > top { p.transform(0.0, 1.0, 0.0, top) } else { p.transform(0.0, -1.0, 0.0, top + tall) }
                p.hang(&[[left, 0.0, wide, tall], [x, tall, w, h - LINE]])?;
                p.transform(0.0, 1.0, 0.0, 0.0);
                let ink = p.pill([x, y, w, h], menu.hover.contains(&Some(i)), menu.is_down(i));
                p.arrow([x, y, w, h], degrees, ink);
            } else {
                p.plate(menu.back);
            }
            // What's being dragged goes over the rest.
            let all = || 0..menu.items.len();
            for i in all().filter(|i| !menu.lifted(*i)).chain(all().filter(|i| menu.lifted(*i))) {
                let (item, rect) = (&menu.items[i], menu.rect(i));
                let hover = menu.hover.contains(&Some(i));
                let [x, y, w, h] = rect;
                let listed = matches!(item.look, Look::Choice { .. });
                if listed && (y + h <= LIST[1] || y >= LIST[1] + LIST[3]) {
                    continue;
                }
                if listed {
                    let [left, top, wide, tall] = LIST;
                    let rect = D2D_RECT_F { left, top, right: left + wide, bottom: top + tall };
                    unsafe { p.context.PushAxisAlignedClip(&rect, D2D1_ANTIALIAS_MODE_ALIASED) };
                }
                let inset = SLIDER_INSET;
                let inside = [x + inset, y, w - inset * 2.0, h];
                match item.look {
                    Look::Arrow(_) => {}
                    Look::Clock => p.text(&item.text, &p.clock, rect, TEXT),
                    Look::Date { right } => p.text(&item.text, if right { &p.date_right } else { &p.date }, rect, DIM),
                    Look::Gauge => {
                        p.text(&item.text, &p.label, [x, y, w, 28.0], DIM);
                        p.text(&item.value, &p.date, [x, y + 28.0, w, h - 28.0], TEXT);
                    }
                    Look::Title => p.text(&item.text, &p.title, rect, TEXT),
                    Look::About => {
                        p.tile([x, y, w, LINE], 0.0, EDGE);
                        p.text(&item.text, &p.left, [x, y + 12.0, w, 44.0], TEXT);
                        p.text(&item.value, &p.about, [x, y + 58.0, w, h - 58.0], DIM);
                    }
                    Look::Page { icon, lit } => {
                        // Only the open one has a tile, so they don't look like more settings.
                        let (fill, ink) = match () {
                            _ if menu.is_down(i) => (Some(DOWN), DARK),
                            _ if lit => (Some(LATCHED), TEXT),
                            _ if hover => (Some(HOVER), TEXT),
                            _ => (None, TEXT),
                        };
                        if let Some(fill) = fill {
                            p.tile(rect, ROUND, fill);
                        }
                        let down = if matches!(icon, Icon::Glyph(_)) { 3.0 } else { 0.0 };
                        p.icon(icon, false, [x + 16.0, y + down, 44.0, h], ink);
                        p.text(&item.text, &p.left, [x + 72.0, y, w - 76.0, h], ink);
                    }
                    Look::Button { icon, lit } | Look::Bare { icon, lit } | Look::Choice { icon, lit } => {
                        let (fill, ink) = match () {
                            _ if menu.is_down(i) => (DOWN, DARK),
                            _ if hover => (HOVER, TEXT),
                            _ if lit => (LATCHED, TEXT),
                            _ => (KEY, TEXT),
                        };
                        p.tile(rect, ROUND, fill);
                        if listed {
                            // The font's icons sit a little high.
                            let down = if matches!(icon, Icon::Picture(_)) { 0.0 } else { 3.0 };
                            p.icon(icon, false, [inside[0], y + down, 44.0, h], ink);
                            p.text(&item.text, &p.left, [inside[0] + 62.0, y, inside[2] - 62.0, h], ink);
                        } else if matches!(item.look, Look::Bare { .. }) {
                            p.icon(icon, false, [x, y + 3.0, w, h], ink);
                        } else if h > 100.0 {
                            p.icon(icon, true, [x, y + 12.0, w, 50.0], ink);
                            p.text(&item.text, &p.caption, [x, y + h - 42.0, w, 34.0], ink);
                        } else {
                            // Both together in the middle.
                            let words = p.width(&item.text, &p.menu);
                            let left = x + (w - words - 48.0) / 2.0;
                            p.icon(icon, false, [left, y + 3.0, 34.0, h], ink);
                            p.text(&item.text, &p.menu, [left + 48.0, y, words, h], ink);
                        }
                    }
                    Look::Handle => {
                        if let Some(row) = menu.items.get(i + 1).filter(|_| menu.lifted(i)) {
                            let wide = row.rect[0] + row.rect[2] - x;
                            p.tile([x - 5.0, y - 5.0, wide + 10.0, h + 10.0], ROUND + 5.0, DIM);
                            p.tile([x - 3.0, y - 3.0, wide + 6.0, h + 6.0], ROUND + 3.0, BACK);
                        }
                        let (fill, ink) = if menu.is_down(i) { (DOWN, DARK) } else if hover { (HOVER, TEXT) } else { (KEY, DIM) };
                        p.tile(rect, ROUND, fill);
                        for dot in 0..6 {
                            let (dx, dy) = ((dot % 2) as f32 * 16.0 - 8.0, (dot / 2) as f32 * 16.0 - 16.0);
                            p.tile([x + w / 2.0 + dx - 3.5, y + h / 2.0 + dy - 3.5, 7.0, 7.0], 3.5, ink);
                        }
                    }
                    Look::Check { icon, on } => {
                        p.tile(rect, ROUND, if hover { HOVER } else { KEY });
                        let ink = if on { TEXT } else { DIM };
                        p.icon(icon, false, [inside[0], y + 3.0, 44.0, h], ink);
                        p.text(&item.text, &p.left, [inside[0] + 62.0, y, inside[2] - 62.0, h], ink);
                        let tick = [x + w - inset - 42.0, y + h / 2.0 - 21.0, 42.0, 42.0];
                        p.tile(tick, 9.0, if on { ACCENT } else { DIM });
                        if on {
                            p.icon(Icon::Glyph(TICK), false, [tick[0], tick[1] + 2.0, 42.0, 42.0], DARK);
                        } else {
                            p.tile([tick[0] + 3.0, tick[1] + 3.0, 36.0, 36.0], 6.0, BACK);
                        }
                    }
                    Look::Thumb => p.tile(rect, w / 2.0, HOVER),
                    Look::Popup => {
                        p.tile(rect, ROUND, EDGE);
                        p.tile([x + LINE, y + LINE, w - LINE * 2.0, h - LINE * 2.0], ROUND - LINE, KEY);
                    }
                    Look::Slider(v) => {
                        p.tile(rect, ROUND, if hover { HOVER } else { KEY });
                        let words = [inside[0], y + 6.0, inside[2], h * 0.6];
                        p.text(&item.text, &p.left, words, TEXT);
                        p.text(&item.value, &p.right, words, TEXT);
                        let (line, at) = (y + h * 0.77, inside[0] + inside[2] * v);
                        p.tile([inside[0], line - 4.0, inside[2], 8.0], 4.0, BACK);
                        p.tile([inside[0], line - 4.0, inside[2] * v, 8.0], 4.0, ACCENT);
                        p.tile([at - 11.0, line - 11.0, 22.0, 22.0], 11.0, TEXT);
                    }
                    Look::Switch(on) => {
                        p.tile(rect, ROUND, if hover { HOVER } else { KEY });
                        p.text(&item.text, &p.left, inside, TEXT);
                        let (sx, sy) = (x + w - inset - 76.0, y + h / 2.0 - 21.0);
                        p.tile([sx, sy, 76.0, 42.0], 21.0, if on { ACCENT } else { BACK });
                        p.tile([if on { sx + 39.0 } else { sx + 5.0 }, sy + 5.0, 32.0, 32.0], 16.0, if on { DARK } else { DIM });
                    }
                }
                if listed {
                    unsafe { p.context.PopAxisAlignedClip() };
                }
            }
            // On the side the arrow's on, and over it if need be.
            if let Some((item, (_, tab, _))) = menu.tip.and_then(|i| menu.items.get(i)).zip(arrow) {
                let [_, top, _, tall] = menu.back;
                let w = p.width(&item.text, &p.menu) + 44.0;
                let x = (item.rect[0] + (item.rect[2] - w) / 2.0).clamp(0.0, menu.size.0 - w);
                let (y, h) = (if tab[1] > top { top + tall + 6.0 } else { top - 62.0 }, 56.0);
                p.tile([x, y, w, h], ROUND, EDGE);
                p.tile([x + LINE, y + LINE, w - LINE * 2.0, h - LINE * 2.0], ROUND - LINE, KEY);
                p.text(&item.text, &p.menu, [x, y, w, h], TEXT);
            }
            Ok(())
        })
    }
}
