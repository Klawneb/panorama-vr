//! One monitor in VR, with the bar of controls that belongs to it.
use crate::capture::Capture;
use crate::floating::Panel;
use crate::interact::{Interaction, Placement, Pose};
use crate::menu::BAR;
use crate::monitor::Monitor;
use crate::paint::Kit;
use crate::settings::SavedScreen;
use crate::stats::{self, Stats};
use crate::vr::{Overlay, Result, Vr};
use glam::{Quat, Vec3};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use windows::Win32::Graphics::Direct3D11::ID3D11Device;

pub struct Screen {
    pub overlay: Overlay,
    /// Which monitor it's for. What it's showing can differ while Windows has that one unplugged.
    pub number: usize,
    pub monitor: Option<Monitor>,
    capture: Option<Capture>,
    pub placement: Placement,
    /// Whether it's been put somewhere since it was last hidden.
    pub placed: bool,
    pub interaction: Interaction,
    pub bar: Panel,
    pub bar_linger: f32,
    pub bar_above: bool,
    /// Whether Windows' own pointer is left out of the picture, because a laser's showing a bigger one.
    pub pointer_out: bool,
}

impl Screen {
    pub fn new(vr: &Vr, kit: &Rc<Kit>, saved: &SavedScreen, glide: f32) -> Result<Screen> {
        let overlay = vr.create_overlay(&format!("panorama.monitor.{}", saved.monitor), "Panorama", 0, true)?;
        overlay.set_width(saved.width)?;
        overlay.set_arc(saved.arc)?;
        Ok(Screen {
            overlay,
            number: saved.monitor,
            monitor: None,
            capture: None,
            placement: Placement { pose: Pose { pos: Vec3::new(0.0, 1.5, 0.0), rot: Quat::IDENTITY }.then(&saved.place), width: saved.width },
            placed: false,
            interaction: Interaction::new(glide),
            bar: Panel::new(vr, kit, &format!("panorama.bar.{}", saved.monitor), BAR, 1)?,
            bar_linger: 0.0,
            bar_above: false,
            pointer_out: false,
        })
    }

    pub fn aspect(&self) -> f32 {
        self.monitor.map_or(16.0 / 9.0, |m| (m.rect.right - m.rect.left) as f32 / (m.rect.bottom - m.rect.top).max(1) as f32)
    }

    pub fn start(&mut self, device: &ID3D11Device, monitor: Monitor, stats: &Arc<Mutex<Stats>>) -> Result<()> {
        self.capture = None;
        self.monitor = None;
        let r = monitor.rect;
        self.overlay.set_shape((r.right - r.left) as f32, (r.bottom - r.top) as f32)?;
        let (overlay, stats, number) = (self.overlay, stats.clone(), self.number);
        let started = Capture::monitor(device, monitor.handle, move |texture, due| match overlay.submit(texture) {
            Ok(()) => {
                let mut stats = stats.lock().unwrap();
                if stats.source == number {
                    stats.add(due, stats::now());
                }
            }
            Err(e) => crate::log::note(e),
        });
        self.capture = Some(started.map_err(|e| format!("Windows couldn't capture monitor {number}: {e}"))?);
        self.monitor = Some(monitor);
        self.pointer_out = false;
        self.overlay.show()
    }

    /// Takes Windows' own pointer out of the picture, or puts it back.
    pub fn leave_pointer_out(&mut self, out: bool) {
        let Some(capture) = &self.capture else { return };
        if std::mem::replace(&mut self.pointer_out, out) != out {
            if let Err(e) = capture.show_cursor(!out) {
                crate::log::note(format!("Couldn't change whether the pointer is captured: {e}"));
            }
        }
    }

    /// Also stops capture, so a hidden screen costs next to nothing.
    pub fn stop(&mut self) -> Result<()> {
        self.capture = None;
        self.monitor = None;
        self.bar.hide()?;
        self.overlay.hide()
    }

    pub fn destroy(mut self) {
        self.capture = None;
        self.bar.overlay.destroy();
        self.overlay.destroy();
    }
}

/// Hanging from the bottom of the screen, or standing on top of it.
pub fn bar_place(screen: &Placement, aspect: f32, above: bool) -> Placement {
    let width = (screen.width * 0.584).clamp(0.34, 1.565);
    let height = width * BAR.1 as f32 / BAR.0 as f32;
    // Overlaps by a hair, so no gap can show.
    let y = screen.width / aspect / 2.0 + height / 2.0 - width * 2.0 / BAR.0 as f32;
    let local = Pose { pos: Vec3::new(0.0, if above { y } else { -y }, 0.005), rot: Quat::IDENTITY };
    Placement { pose: screen.pose.then(&local), width }
}

/// Whether something in front hides any of a bar from where the viewer's head is.
pub fn covered(bar: &Placement, head: Vec3, front: &Placement, front_aspect: f32) -> bool {
    let (w, h) = (front.width / 2.0, front.width / front_aspect / 2.0);
    // Room above for its close tab.
    let top = h + front.width * 0.075;
    let mut low = glam::Vec2::INFINITY;
    let mut high = glam::Vec2::NEG_INFINITY;
    for corner in [(-w, -h), (w, -h), (-w, top), (w, top)] {
        let at = front.pose.pos + front.pose.rot * Vec3::new(corner.0, corner.1, 0.0);
        let sight = Pose { pos: head, rot: Quat::from_rotation_arc(Vec3::NEG_Z, (at - head).normalize_or(Vec3::NEG_Z)) };
        let Some(hit) = bar.meet(BAR.0 as f32 / BAR.1 as f32, &sight) else { return false };
        (low, high) = (low.min(hit.uv), high.max(hit.uv));
    }
    low.x < 1.0 && high.x > 0.0 && low.y < 1.0 && high.y > 0.0
}

/// Which screen has the mouse. `on` is the screen each hand points at, `pressed` whether it has just pressed a button.
pub fn focus(now: usize, dragging: bool, on: [Option<usize>; 2], pressed: [bool; 2]) -> usize {
    if dragging {
        return now;
    }
    let pressing = (0..2).find_map(|h| on[h].filter(|_| pressed[h]));
    pressing.or(on.contains(&Some(now)).then_some(now)).or(on[0]).or(on[1]).unwrap_or(now)
}

/// The nth place around the viewer beside `first`: right, left, further right and so on.
pub fn beside(first: &SavedScreen, n: usize) -> Pose {
    let distance = first.place.pos.length().max(0.3);
    let step = (2.0 * (first.width / 2.0 / distance).atan() + 0.09).min(std::f32::consts::FRAC_PI_2);
    let side = n.div_ceil(2) as f32 * if n % 2 == 1 { -1.0 } else { 1.0 };
    let around = Quat::from_rotation_y(step * side);
    Pose { pos: around * first.place.pos, rot: around * first.place.rot }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mouse_stays_with_one_screen() {
        assert_eq!(focus(0, false, [Some(0), Some(1)], [false; 2]), 0);
        assert_eq!(focus(0, false, [Some(0), Some(1)], [false, true]), 1);
        assert_eq!(focus(0, true, [Some(1), Some(1)], [true, true]), 0);
        assert_eq!(focus(0, false, [None, Some(1)], [false; 2]), 1);
        assert_eq!(focus(1, false, [None; 2], [true; 2]), 1);
    }

    #[test]
    fn new_screens_go_either_side_without_overlapping() {
        let first = SavedScreen::new(1);
        let (right, left) = (beside(&first, 1), beside(&first, 2));
        assert!(right.pos.x > 1.0 && left.pos.x < -1.0);
        // Still facing the viewer.
        assert!((right.rot * Vec3::Z).angle_between(-right.pos) < 1e-3);
        let edge = |p: &Pose, x: f32| p.pos + p.rot * Vec3::X * x * first.width / 2.0;
        let bearing = |v: Vec3| v.x.atan2(-v.z);
        assert!(bearing(edge(&right, -1.0)) > bearing(edge(&first.place, 1.0)));
    }

    #[test]
    fn the_bar_makes_way_for_the_keyboard() {
        // As the user has them: the keyboard is tucked right up under the screen.
        let s = crate::settings::Settings::parse("width = 1.4371036\nposition = 0.037453562 0.7311637 -1.2780254\nrotation = -0.22945537 -0.014679343 0.003461011 -0.97320235\nkeyboard_width = 0.93163395\nkeyboard_position = 0.029886454 0.1636501 -1.4149426\nkeyboard_rotation = -0.044796355 -0.059024185 0.0026513617 -0.99724746");
        let screen = Placement { pose: s.screens[0].place, width: s.screens[0].width };
        let keyboard = Placement { pose: s.keyboard_place.unwrap(), width: s.keyboard_width };
        let aspect = crate::board::SIZE.0 / crate::board::SIZE.1;
        let covered = |above| covered(&bar_place(&screen, 16.0 / 9.0, above), Vec3::ZERO, &keyboard, aspect);
        assert!(covered(false) && !covered(true));
        let far = Placement { pose: Pose { pos: Vec3::new(0.0, -0.8, -0.6), ..keyboard.pose }, ..keyboard };
        assert!(!super::covered(&bar_place(&screen, 16.0 / 9.0, false), Vec3::ZERO, &far, aspect));
    }
}
