//! Draws the keyboard and menus to BMP files, to look at it without a headset.
use panorama::{board::*, capture::create_device, clock, keys, menu, paint::*, settings::{Knob, Page, Part, SavedScreen, Settings}, window};
use windows::Win32::Graphics::Direct3D11::*;

fn save(device: &ID3D11Device, texture: &ID3D11Texture2D, path: &str) -> windows::core::Result<()> {
    unsafe {
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        texture.GetDesc(&mut desc);
        (desc.BindFlags, desc.MiscFlags) = (0, 0);
        (desc.Usage, desc.CPUAccessFlags) = (D3D11_USAGE_STAGING, D3D11_CPU_ACCESS_READ.0 as u32);
        let mut copy = None;
        device.CreateTexture2D(&desc, None, Some(&mut copy))?;
        let copy: ID3D11Texture2D = copy.unwrap();
        let context = device.GetImmediateContext()?;
        context.CopyResource(&copy, texture);
        let mut map = D3D11_MAPPED_SUBRESOURCE::default();
        context.Map(&copy, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
        let (w, h) = (desc.Width, desc.Height);
        let mut file = b"BM".to_vec();
        for v in [54 + w * h * 4, 0, 54, 40, w, (h as i32).wrapping_neg() as u32, 1 | 32 << 16, 0, w * h * 4, 0, 0, 0, 0] {
            file.extend(v.to_le_bytes());
        }
        for y in 0..h {
            file.extend(std::slice::from_raw_parts((map.pData as *const u8).add((y * map.RowPitch) as usize), w as usize * 4));
        }
        std::fs::write(path, file).unwrap();
    }
    Ok(())
}

fn main() -> windows::core::Result<()> {
    let folder = std::env::args().nth(1).expect("folder to save in");
    let device = create_device(None)?;
    let kit = Kit::new(&device)?;
    let mut painter = Painter::new(&kit, KEYBOARD)?;
    let mut board = Board::default();
    let labels: Vec<_> = board.keys.iter().map(|k| keys::labels(k.code, keys::layout())).collect();
    let start = std::time::Instant::now();
    for _ in 0..50 {
        painter.keyboard(&board, &labels)?;
    }
    println!("{:.2} ms to draw", start.elapsed().as_secs_f32() * 20.0);
    save(&device, &painter.keyboard(&board, &labels)?, &format!("{folder}/keyboard.bmp"))?;
    board.mods[SHIFT] = Mod::Latched;
    board.hover = [Some(20), Some(40)];
    save(&device, &painter.keyboard(&board, &labels)?, &format!("{folder}/keyboard_shift.bmp"))?;
    save(&device, &Painter::new(&kit, TAB)?.close_tab(true)?, &format!("{folder}/tab.bmp"))?;
    let full = Settings::default();
    let screen = SavedScreen { arc: 62.0, opacity: 0.6, pinned: true, ..SavedScreen::new(1) };
    for above in [false, true] {
        for step in 0..=4 {
            let mut m = menu::Menu::new(menu::BAR);
            m.out = step as f32 / 4.0;
            m.back = menu::bar_back(&full, m.eased(), above);
            m.set(menu::bar(&full, &screen, false, None, m.eased(), above));
            save(&device, &Painter::new(&kit, menu::BAR)?.menu(&m)?, &format!("{folder}/bar_{}_{step}.bmp", if above { "above" } else { "below" }))?;
        }
    }
    let icons = Settings { bar_text: false, ..Default::default() };
    for (name, tip, above) in [("", None, false), ("_wrap", Some(2), false), ("_face", Some(4), false), ("_close", Some(8), true)] {
        let mut m = menu::Menu::new(menu::BAR);
        m.back = menu::bar_back(&icons, 1.0, above);
        m.set(menu::bar(&icons, &screen, false, None, 1.0, above));
        (m.tip, m.hover[0]) = (tip, tip);
        save(&device, &Painter::new(&kit, menu::BAR)?.menu(&m)?, &format!("{folder}/bar_icons{name}.bmp"))?;
    }
    // The sliders that pop out, by themselves and being pointed at.
    for (name, text, above, hover, knob) in [
        ("icons", false, false, None, Knob::Arc),
        ("text", true, false, Some(10), Knob::Opacity),
        ("above", false, true, Some(10), Knob::Opacity),
    ] {
        let s = Settings { bar_text: text, ..Default::default() };
        let mut m = menu::Menu::new(menu::BAR);
        m.back = menu::bar_back(&s, 1.0, above);
        m.set(menu::bar(&s, &screen, false, Some(knob), 1.0, above));
        m.hover[0] = hover;
        save(&device, &Painter::new(&kit, menu::BAR)?.menu(&m)?, &format!("{folder}/bar_slider_{name}.bmp"))?;
    }
    // Some turned off, the rest moved about, and one being dragged.
    let mut few = Settings::default();
    for (part, on) in &mut few.bar {
        *on = matches!(part, Part::Pin | Part::Source | Part::Close);
    }
    few.arrange(Part::Close, 1);
    let mut one = Settings { bar_text: false, ..Default::default() };
    one.bar.iter_mut().for_each(|b| b.1 = b.0 == Part::Pin);
    for (name, s) in [("few", &few), ("one", &one)] {
        let mut m = menu::Menu::new(menu::BAR);
        m.back = menu::bar_back(s, 1.0, false);
        m.set(menu::bar(s, &screen, false, None, 1.0, false));
        save(&device, &Painter::new(&kit, menu::BAR)?.menu(&m)?, &format!("{folder}/bar_{name}.bmp"))?;
    }
    let mut m = menu::Menu::new(menu::PANEL);
    few.page = Page::Bar;
    m.set(menu::panel(&few, None));
    m.step([None; 2], [false; 2]);
    let [x, y, w, h] = m.items.iter().find(|i| i.text == "Move Pin").unwrap().rect;
    for down in [0.0, 30.0] {
        m.step([Some(glam::Vec2::new((x + w / 2.0) / m.size.0, (y + h / 2.0 + down) / m.size.1)), None], [true, false]);
    }
    save(&device, &Painter::new(&kit, menu::PANEL)?.menu(&m)?, &format!("{folder}/settings_drag.bmp"))?;
    for page in Page::ALL {
        let mut m = menu::Menu::new(menu::PANEL);
        let s = Settings { page, ..Default::default() };
        let name = format!("{page:?}").to_lowercase();
        // Each setting being pointed at, to see that its explanation fits.
        let settings: Vec<_> = menu::panel(&s, None).into_iter().enumerate().filter(|(_, i)| !matches!(i.action, None | Some(menu::Action::Page(_)))).collect();
        for (n, item) in settings {
            m.set(menu::panel(&s, item.action));
            m.hover[0] = Some(n);
            save(&device, &Painter::new(&kit, menu::PANEL)?.menu(&m)?, &format!("{folder}/settings_{name}_{n}.bmp"))?;
        }
    }
    let (time, date) = clock::now();
    let usage = ["23%", "100%", "38.2 / 64 GB", "10.4 / 16 GB"].map(String::from);
    let settings = Settings { keyboard: true, ..Default::default() };
    // Whatever's open, to see real icons, but not what they're called.
    let open = window::list();
    let start = std::time::Instant::now();
    let icons = window::icons(open.iter().map(|w| w.handle).collect()).into_iter().map(|(i, image)| {
        println!("icon for {}: {:?} after {:.0} ms", open[i].name.exe, image.size, start.elapsed().as_secs_f32() * 1000.0);
        kit.keep_picture(i, &image)
    });
    icons.collect::<windows::core::Result<Vec<_>>>()?;
    println!("{} windows", open.len());
    let sources: Vec<_> = (1..=open.len() + 2)
        .map(|i| if i < 3 { (menu::MONITOR, format!("Monitor {i}"), i == 1) } else { (menu::Icon::Picture(i - 3), ["Notes", "A page with a title that goes on for much longer than there's room for - Browser"][i % 2].into(), false) })
        .collect();
    for (name, size, items) in [
        ("wrist", menu::WRIST, menu::wrist(&time, &date, &clock::in_vr(clock::vr_started().elapsed()), &usage, true, &settings, false)),
        ("sources", menu::SOURCES, menu::sources(&sources, 0.0)),
        ("sources_end", menu::SOURCES, menu::sources(&sources, menu::most_scroll(sources.len()))),
    ] {
        let mut m = menu::Menu::new(size);
        m.set(items);
        m.hover[0] = Some(4);
        save(&device, &Painter::new(&kit, size)?.menu(&m)?, &format!("{folder}/{name}.bmp"))?;
    }
    // Every mix of what the wrist menu can show.
    for n in 0..128 {
        let s = Settings { wrist_time: n & 1 != 0, wrist_date: n & 2 != 0, wrist_timer: n & 4 != 0, gauges: [8, 16, 32, 64].map(|bit| n & bit != 0), ..Default::default() };
        let mut m = menu::Menu::new(menu::WRIST);
        m.back = menu::wrist_back(&s);
        m.set(menu::wrist(&time, &date, "1h 5m in VR", &usage, true, &s, false));
        save(&device, &Painter::new(&kit, menu::WRIST)?.menu(&m)?, &format!("{folder}/wrist_{n}.bmp"))?;
    }
    Ok(())
}
