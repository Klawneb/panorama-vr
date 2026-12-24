//! Checks what we assume about SteamVR, using fully transparent overlays.
use glam::{Quat, Vec3};
use panorama::{capture::create_device, capture::image, input::Input, interact::{Hand, Placement, Pose}, laser, monitor, mouse, stats, vr::*};
use panorama::{board::SIZE, menu, paint::Kit, settings::Settings, typing::{self, Feel, Typing}};
use windows::Win32::Foundation::POINT;
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

fn main() -> Result<()> {
    let vr = Vr::connect()?;
    let result = check(&vr);
    vr.shutdown();
    result
}

fn check(vr: &Vr) -> Result<()> {
    let text = |e: windows::core::Error| e.to_string();
    let device = create_device(vr.adapter_index()).map_err(text)?;
    println!("head tracked: {}, dashboard open: {}", vr.head().is_some(), vr.dashboard_open());

    let screen = vr.create_overlay("panorama.check", "Panorama check", 0, true)?;
    let wide = image(&device, 192, 108, |_, _| [255; 4]).map_err(text)?;
    screen.set_alpha(0.0)?;
    screen.submit(&wide)?;
    screen.show()?;
    screen.set_width(1.92)?;
    screen.set_shape(1920.0, 1080.0)?;
    let centre = Vec3::new(0.0, 1.5, -2.0);
    screen.set_transform(&Pose { pos: centre, rot: Quat::IDENTITY }.into())?;
    let eye = Vec3::new(0.0, 1.5, 0.0);
    settle();
    for arc in [0.0, 90.0] {
        screen.set_arc(arc)?;
        settle();
        for (name, at) in [("centre", Vec3::ZERO), ("up 0.4", Vec3::Y * 0.4), ("right 0.8", Vec3::X * 0.8), ("up 0.6 (off)", Vec3::Y * 0.6)] {
            let hit = screen.hit(eye, (centre + at - eye).normalize());
            println!("curve {arc}, {name}: {:?}", hit.map(|h| (h.uv, h.point, h.normal)));
        }
    }
    println!("pointing away: {:?}", screen.hit(eye, Vec3::Z).map(|h| h.uv));

    let laser = vr.create_overlay("panorama.check.laser", "Panorama check", 1, false)?;
    laser.set_alpha(0.0)?;
    laser.show()?;
    laser.submit(&image(&device, laser::TEXTURE.0, laser::TEXTURE.1, |_, _| [255; 4]).map_err(text)?)?;
    laser::beam(&laser, Vec3::new(0.0, 1.0, 0.0), Vec3::new(0.0, 1.0, -2.0), Vec3::new(0.0, 1.6, 0.0))?;
    laser.set_shape(laser::TEXTURE.0 as f32, laser::TEXTURE.1 as f32)?;
    settle();
    let ends: Vec<_> = [-0.05f32, 0.05, 1.0, 1.95, 2.05].iter().map(|d| laser.hit(Vec3::new(0.0, 1.6, -d), Vec3::NEG_Y).is_some()).collect();
    println!("2 m laser present at -0.05, 0.05, 1, 1.95, 2.05 m: {ends:?}");

    if let Err(e) = keyboard(vr, &device) {
        println!("keyboard check skipped: {e}");
    }

    wrist(vr, &device)?;

    // The rest takes over the cursor and bindings, so skip it while Panorama is in use.
    if std::env::args().any(|a| a == "--pointing") {
        return Ok(());
    }

    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let monitor = monitor::find(1).unwrap();
        let mut before = POINT::default();
        let _ = GetCursorPos(&mut before);
        let landed = [(0.1, 0.2), (0.503, 0.777), (0.999, 0.5)].map(|(u, v)| {
            let want = mouse::pixel(&monitor.rect, u, v);
            mouse::move_to(want.0, want.1);
            let mut got = POINT::default();
            let _ = GetCursorPos(&mut got);
            (want, (got.x, got.y))
        });
        mouse::move_to(before.x, before.y);
        println!("cursor wanted and got: {landed:?}");
    }

    let mut input = Input::new(*vr)?;
    let (mut frames, start) = (0, stats::now());
    let mut bound = (false, [false; 2]);
    let mut tracked = [false; 2];
    while stats::now() - start < 20_000_000 {
        if !vr.wait_frame() {
            println!("WaitFrameSync failed");
            break;
        }
        input.update(true, [false; 2]);
        bound = input.bound();
        tracked = [0, 1].map(|i| input.hand(i).pose.is_some());
        frames += 1;
    }
    println!("{:.1} headset frames per second", frames as f64 / ((stats::now() - start) as f64 / 1e7));
    println!("toggle bound: {}, click bound: {:?}, hands tracked: {tracked:?}", bound.0, bound.1);
    Ok(())
}

fn settle() {
    std::thread::sleep(std::time::Duration::from_millis(100));
}

/// Points two made-up hands at keys on a transparent keyboard. Never presses anything.
fn keyboard(vr: &Vr, device: &windows::Win32::Graphics::Direct3D11::ID3D11Device) -> Result<()> {
    let mut t = Typing::new(vr, &Kit::new(device).map_err(|e| e.to_string())?, "panorama.check.keyboard", 0.35)?;
    t.overlay.set_alpha(0.0)?;
    let place = Pose { pos: Vec3::new(0.1, 1.1, -0.6), rot: Quat::from_rotation_x(-0.6) };
    t.place(place)?;
    t.open()?;
    settle();
    let (width, height) = (typing::WIDTH, typing::WIDTH * SIZE.1 / SIZE.0);
    let mut wrong = Vec::new();
    for i in 0..t.board.keys.len() {
        // The left hand checks keys in order while the right goes backwards.
        let targets = [i, t.board.keys.len() - 1 - i];
        let hands = targets.map(|k| {
            let [x, y, w, h] = t.board.keys[k].rect;
            let local = Vec3::new(((x + w / 2.0) / SIZE.0 - 0.5) * width, (0.5 - (y + h / 2.0) / SIZE.1) * height, 0.0);
            let from = Vec3::new(0.3, 1.3, 0.0);
            let rot = Quat::from_rotation_arc(Vec3::NEG_Z, (place.pos + place.rot * local - from).normalize());
            let pose = Pose { pos: from, rot };
            Hand { pose: Some(pose), hit: t.overlay.hit(pose.pos, pose.forward()), ..Default::default() }
        });
        t.frame(0.014, &hands, Default::default(), &Feel { sound: 0.0, buzz: 0.0 }, |_, _| ())?;
        if t.board.hover != targets.map(Some) {
            wrong.push((targets, t.board.hover));
        }
    }
    println!("keyboard: {} keys pointed at with each hand, wrong: {wrong:?}", t.board.keys.len());
    t.close()?;
    Ok(())
}

/// Whether our idea of where something attached to a controller is matches SteamVR's.
fn wrist(vr: &Vr, device: &windows::Win32::Graphics::Direct3D11::ID3D11Device) -> Result<()> {
    let saved = Settings::default();
    let (w, h) = menu::WRIST;
    let placement = Placement { pose: saved.wrist_place, width: saved.wrist_width };
    for side in 0..2 {
        let Some((id, _)) = vr.tracked().1[side] else {
            println!("wrist {side}: controller not tracked");
            continue;
        };
        let o = vr.create_overlay(&format!("panorama.check.wrist.{side}"), "Panorama check", 1, false)?;
        o.set_alpha(0.0)?;
        o.submit(&image(device, w / 10, h / 10, |_, _| [255; 4]).map_err(|e| e.to_string())?)?;
        o.set_shape(w as f32, h as f32)?;
        o.set_width(placement.width)?;
        o.attach(id, &placement.pose)?;
        o.show()?;
        settle();
        // The hand moves between reading its position and asking SteamVR, so the closest of several tries counts.
        let mut best = f32::INFINITY;
        for i in 0..200 {
            let (x, y) = ([-0.4, 0.4][i % 2], [-0.3, 0.3][i / 2 % 2]);
            let Some((_, controller)) = vr.tracked().1[side] else { continue };
            let aim = placement.pose.then(&Pose { pos: Vec3::new(x * placement.width, y * placement.width * h as f32 / w as f32, 0.3), rot: Quat::IDENTITY });
            let ours = placement.meet(w as f32 / h as f32, &aim).unwrap();
            let world = controller.then(&aim);
            if let Some(theirs) = o.hit(world.pos, world.forward()) {
                best = best.min(theirs.uv.distance(ours.uv));
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        println!("wrist {side}: SteamVR agrees to within {:.1} mm", best * placement.width * 1000.0);
        o.destroy();
    }
    Ok(())
}
