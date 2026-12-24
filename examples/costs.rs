//! How much CPU each SteamVR call costs, using fully transparent overlays. Doesn't touch bindings unless given `--input`.
use glam::{Quat, Vec3};
use panorama::{capture::create_device, capture::image, input::Input, interact::Pose, monitor, stats, vr::*};
use windows::Win32::System::Threading::GetCurrentThread;
use windows::Win32::System::WindowsProgramming::QueryThreadCycleTime;

fn cycles() -> u64 {
    let mut c = 0;
    unsafe { let _ = QueryThreadCycleTime(GetCurrentThread(), &mut c); }
    c
}

/// Spaced out like real frames, because calls cost more when the caches have gone cold.
fn cost(name: &str, per_us: f64, n: u32, mut f: impl FnMut()) {
    let (mut c, mut t) = (Vec::new(), Vec::new());
    for _ in 0..n {
        std::thread::sleep(std::time::Duration::from_millis(5));
        let (a, b) = (cycles(), stats::now());
        f();
        t.push((stats::now() - b) as f64 / 10.0);
        c.push((cycles() - a) as f64 / per_us);
    }
    let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
    c.sort_by(f64::total_cmp);
    println!("{name:34} cpu {:7.1} us (median {:7.1})   wall {:8.1} us", mean(&c), c[c.len() / 2], mean(&t));
}

fn main() -> Result<()> {
    let vr = Vr::connect()?;
    let result = run(&vr);
    vr.shutdown();
    result
}

fn run(vr: &Vr) -> Result<()> {
    let text = |e: windows::core::Error| e.to_string();
    let (a, t) = (cycles(), stats::now());
    while stats::now() - t < 1_000_000 {}
    let per_us = (cycles() - a) as f64 / 100_000.0;
    println!("{per_us:.0} cycles per us; worn: {:?}", vr.activity());

    let device = create_device(vr.adapter_index()).map_err(text)?;
    let o = vr.create_overlay("panorama.costs", "Panorama costs", 0, true)?;
    let pictures = [0u8, 1].map(|i| image(&device, 1920, 1080, |_, _| [i; 4]));
    let [p, q] = pictures.map(|p| p.map_err(text));
    let (p, q) = (p?, q?);
    o.set_alpha(0.0)?;
    o.set_shape(1920.0, 1080.0)?;
    o.submit(&p)?;
    let place = Pose { pos: Vec3::new(0.0, 1.5, -2.0), rot: Quat::IDENTITY };
    o.set_transform(&place.into())?;
    o.show()?;
    let n = 200;
    cost("nothing", per_us, n, || ());
    cost("PollNextEvent until empty", per_us, n, || { let _ = vr.quitting(); });
    cost("poses and controller roles", per_us, n, || { let _ = vr.tracked(); });
    cost("IsDashboardVisible", per_us, n, || { let _ = vr.dashboard_open(); });
    cost("WaitFrameSync", per_us, n, || { let _ = vr.wait_frame(); });
    for arc in [0.0, 45.0] {
        o.set_arc(arc)?;
        cost(&format!("intersection hit, arc {arc}"), per_us, n, || { let _ = o.hit(Vec3::Y * 1.5, Vec3::NEG_Z); });
        cost(&format!("intersection miss, arc {arc}"), per_us, n, || { let _ = o.hit(Vec3::Y * 1.5, Vec3::Z); });
    }
    let mut i = 0;
    cost("transform, changed", per_us, n, || { i += 1; let _ = o.set_transform(&Pose { pos: place.pos + Vec3::X * i as f32 * 1e-4, ..place }.into()); });
    cost("transform, same", per_us, n, || { let _ = o.set_transform(&place.into()); });
    cost("width, same", per_us, n, || { let _ = o.set_width(1.0); });
    cost("alpha, same", per_us, n, || { let _ = o.set_alpha(0.0); });
    cost("SetOverlayTexture, 2 in turn", per_us, n, || { i += 1; let _ = o.submit(if i % 2 == 0 { &p } else { &q }); });
    cost("finding monitors", per_us, n, || { let _ = monitor::find(1); });
    if std::env::args().any(|a| a == "--input") {
        let mut input = Input::new(*vr)?;
        cost("input, hidden", per_us, n, || input.update(false, [false; 2]));
        cost("input, open", per_us, n, || input.update(true, [false; 2]));
        cost("reading the toggle", per_us, n, || { let _ = input.toggled(); });
        cost("reading one hand", per_us, n, || { let _ = input.hand(0); });
    }
    o.destroy();
    Ok(())
}
