//! Draws the keyboard and menus to BMP files, to look at it without a headset.
use panorama::{board::*, capture::create_device, clock, keys, menu, paint::*, settings::Settings};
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
    for above in [false, true] {
        for step in 0..=4 {
            let mut m = menu::Menu::new(menu::BAR);
            m.out = step as f32 / 4.0;
            m.back = menu::bar_back(m.eased(), above);
            m.set(menu::bar(62.0, true, false, m.eased(), above));
            save(&device, &Painter::new(&kit, menu::BAR)?.menu(&m)?, &format!("{folder}/bar_{}_{step}.bmp", if above { "above" } else { "below" }))?;
        }
    }
    let (time, date) = clock::now();
    let settings = Settings { keyboard: true, ..Default::default() };
    for (name, size, items) in [
        ("wrist", menu::WRIST, menu::wrist(&time, &date, &clock::in_vr(clock::vr_started().elapsed()), true, &settings, false, false)),
        ("settings", menu::PANEL, menu::panel(&settings)),
    ] {
        let mut m = menu::Menu::new(size);
        m.set(items);
        m.hover[0] = Some(4);
        save(&device, &Painter::new(&kit, size)?.menu(&m)?, &format!("{folder}/{name}.bmp"))?;
    }
    Ok(())
}
