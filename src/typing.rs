//! The keyboard as it exists in VR: where it is, how it's drawn, and passing its keys to Windows.
use crate::board::{Board, Out};
use crate::interact::{Effect, Hand, Interaction, Placement, Pose, Upright};
use crate::paint::{Kit, Painter, KEYBOARD, TAB};
use crate::sound::Clicker;
use crate::vr::{Overlay, Result, Vr};
use crate::keys;
use glam::{Mat3, Quat, Vec3};
use std::rc::Rc;
use windows::Win32::UI::Input::KeyboardAndMouse::HKL;

pub const WIDTH: f32 = 0.8;
/// Seconds without being pointed at before sound shuts down. Long enough for the last click to finish.
const QUIET_AFTER: f32 = 3.0;

/// How it feels, from settings.
pub struct Feel {
    pub sound: f32,
    pub buzz: f32,
}

pub struct Typing {
    pub overlay: Overlay,
    painter: Painter,
    pub board: Board,
    layout: HKL,
    labels: Vec<[String; 3]>,
    clicker: Option<Clicker>,
    pub mover: Interaction,
    pub placement: Placement,
    pub open: bool,
    /// This hand's trigger was used for resizing, so it doesn't type until it's been let go.
    spent: [bool; 2],
    /// Seconds since it was last pointed at.
    unused: f32,
}

impl Typing {
    pub fn new(vr: &Vr, kit: &Rc<Kit>, key: &str, glide: f32) -> Result<Typing> {
        let overlay = vr.create_overlay(key, "Panorama keyboard", 1, false)?;
        overlay.set_premultiplied()?;
        overlay.set_shape(KEYBOARD.0 as f32, KEYBOARD.1 as f32)?;
        let clicker = Clicker::new().map_err(|e| crate::log::note(format!("No key sounds: {e}"))).ok();
        Ok(Typing {
            overlay,
            painter: Painter::new(kit, KEYBOARD).map_err(|e| e.to_string())?,
            board: Board::default(),
            layout: HKL::default(),
            labels: Vec::new(),
            clicker,
            mover: Interaction::new(glide),
            placement: Placement { pose: Pose { pos: Vec3::ZERO, rot: Quat::IDENTITY }, width: WIDTH },
            open: false,
            spent: [false; 2],
            unused: QUIET_AFTER,
        })
    }

    pub fn place(&mut self, pose: Pose) -> Result<()> {
        self.placement.pose = pose;
        self.overlay.set_width(self.placement.width)?;
        self.overlay.set_transform(&pose.into())
    }

    pub fn open(&mut self) -> Result<()> {
        self.board.caps = keys::caps_on();
        self.board.repeat = keys::repeat();
        self.relabel();
        self.redraw()?;
        self.overlay.show()?;
        self.open = true;
        Ok(())
    }

    /// True if it was still gliding somewhere, and is now there.
    pub fn close(&mut self) -> Result<bool> {
        let placed = self.stop();
        self.open = false;
        self.overlay.hide()?;
        Ok(placed)
    }

    /// Lets go of every key and of the keyboard itself.
    pub fn stop(&mut self) -> bool {
        if let Some(c) = &mut self.clicker {
            c.awake(false);
        }
        for o in self.board.cancel() {
            if let (Out::Up(code), false) = (o, self.overlay.vr.ghost) {
                keys::key(code, false);
            }
        }
        self.mover.cancel(&mut self.placement).contains(&Effect::Placed)
    }

    /// The hand must stay with the keyboard until it lets go.
    pub fn has(&self, hand: usize) -> bool {
        self.mover.busy_hand() == Some(hand) || self.board.holding(hand)
    }

    /// Follows the layout of the window being typed into.
    pub fn relabel(&mut self) {
        let layout = keys::layout();
        if layout != self.layout || self.labels.is_empty() {
            self.layout = layout;
            self.labels = self.board.keys.iter().map(|k| keys::labels(k.code, layout)).collect();
            self.board.dirty = true;
        }
    }

    fn redraw(&mut self) -> Result<()> {
        if self.board.dirty {
            let t = self.painter.keyboard(&self.board, &self.labels).map_err(|e| e.to_string())?;
            self.overlay.submit(&t)?;
            self.board.dirty = false;
        }
        Ok(())
    }

    /// `hands` only have a hit if they're pointing at the keyboard. True once it's come to rest somewhere new.
    pub fn frame(&mut self, dt: f32, hands: &[Hand; 2], upright: Upright, feel: &Feel, buzz: impl Fn(usize, f32)) -> Result<bool> {
        let mut placed = false;
        let before = self.placement;
        let held = self.mover.busy_hand();
        // The mover only hears about the trigger while it's holding the keyboard, when it means resize.
        let moving = [0, 1].map(|i| Hand { buttons: [hands[i].buttons[0] && held == Some(i), false, false], ..hands[i] });
        for e in self.mover.step(dt, &moving, upright, &mut self.placement) {
            match e {
                Effect::Haptic(h, s) => buzz(h, s * feel.buzz),
                Effect::Placed => placed = true,
                _ => {}
            }
        }
        if before.width != self.placement.width {
            self.overlay.set_width(self.placement.width)?;
        }
        if before.pose != self.placement.pose {
            self.overlay.set_transform(&self.placement.pose.into())?;
        }
        let held = self.mover.busy_hand();
        let aim = [0, 1].map(|i| hands[i].hit.filter(|_| held != Some(i)).map(|h| h.uv));
        // Pointing comes before pressing, so sound is ready by the first key.
        self.unused = if aim.iter().any(Option::is_some) { 0.0 } else { self.unused + dt };
        if let Some(c) = &mut self.clicker {
            c.awake(self.unused < QUIET_AFTER);
        }
        for i in 0..2 {
            self.spent[i] = held == Some(i) || (self.spent[i] && hands[i].typing);
        }
        let trigger = [0, 1].map(|i| hands[i].typing && !self.spent[i]);
        for o in self.board.step(dt, aim, trigger) {
            match o {
                Out::Down(_) | Out::Up(_) | Out::Ctrl(_) if self.overlay.vr.ghost => {}
                Out::Down(code) => keys::key(code, true),
                Out::Up(code) => keys::key(code, false),
                Out::Ctrl(letter) => keys::ctrl(letter),
                Out::Hover(h) => buzz(h, 0.08 * feel.buzz),
                Out::Press(h) => {
                    if let Some(c) = &mut self.clicker {
                        c.play(feel.sound);
                    }
                    buzz(h, 0.3 * feel.buzz);
                }
            }
        }
        self.redraw()?;
        Ok(placed)
    }
}

/// Within arm's reach, just under the screen and facing the viewer.
pub fn default_place(head: &Pose, screen: &Placement, aspect: f32) -> Pose {
    let up = screen.pose.rot * Vec3::Y;
    let bottom = screen.pose.pos - up * (screen.width / aspect / 2.0);
    let sight = bottom - head.pos;
    let distance = (sight.length() * 0.9).clamp(0.25, 0.7);
    let direction = sight.normalize_or(Vec3::NEG_Z);
    // Half the keyboard's height, plus some air, below the line of sight to the screen's edge.
    let height = WIDTH * KEYBOARD.1 as f32 / KEYBOARD.0 as f32;
    let down = (up.reject_from(direction)).normalize_or(up);
    let pos = head.pos + direction * distance - down * (height * 0.5 + 0.06);
    let normal = (head.pos - pos).normalize_or(Vec3::Z);
    let right = up.cross(normal).normalize_or(screen.pose.rot * Vec3::X);
    Pose { pos, rot: Quat::from_mat3(&Mat3::from_cols(right, normal.cross(right), normal)) }
}

/// A close tab stands on its owner's top edge, near the right corner and off the keys. Also gives its width.
/// `aspect` is the owner's width over height, and `pixels` how wide it's drawn.
pub fn closer_place(owner: &Placement, aspect: f32, pixels: u32) -> (Pose, f32) {
    let pixel = owner.width / pixels as f32;
    let top = owner.width / aspect / 2.0;
    // Overlaps by the outline's thickness, just in front, so the two look like one piece.
    let corner = Vec3::new(owner.width / 2.0 - (28.0 + TAB.0 as f32 / 2.0) * pixel, top + (TAB.1 as f32 / 2.0 - 2.0) * pixel, 0.0005);
    (owner.pose.then(&Pose { pos: corner, rot: Quat::IDENTITY }), TAB.0 as f32 * pixel)
}

#[cfg(test)]
mod tests {
    use crate::board::SIZE;
    use super::*;

    #[test]
    fn keyboard_starts_in_reach_below_the_screen_and_faces_you() {
        let upright = (Pose { pos: Vec3::new(0.0, 1.6, 0.0), rot: Quat::IDENTITY }, Pose { pos: Vec3::new(0.0, 1.6, -1.5), rot: Quat::IDENTITY });
        // Lying back, with the screen up above.
        let tilt = Quat::from_rotation_x(0.7);
        let lying = (Pose { pos: Vec3::new(0.0, 0.6, 0.0), rot: tilt }, Pose { pos: Vec3::new(0.0, 0.6, 0.0) + tilt * Vec3::new(0.0, 0.0, -1.5), rot: tilt });
        for (head, screen) in [upright, lying] {
            let p = default_place(&head, &Placement { pose: screen, width: 1.6 }, 16.0 / 9.0);
            let local = head.to_local(&p);
            assert!(p.pos.distance(head.pos) < 0.85, "{local:?}");
            let half = WIDTH * SIZE.1 / SIZE.0 / 2.0;
            // Its top edge appears lower than the screen's bottom edge.
            let top = head.to_local(&p.then(&Pose { pos: Vec3::Y * half, rot: Quat::IDENTITY })).pos;
            assert!(top.y / -top.z < -0.3, "{top}");
            assert!(local.pos.x.abs() < 1e-4 && (p.rot * Vec3::Z).dot((head.pos - p.pos).normalize()) > 0.999);
        }
    }

    #[test]
    fn close_tab_never_covers_a_key() {
        let k = Placement { pose: Pose { pos: Vec3::ZERO, rot: Quat::IDENTITY }, width: 0.7 };
        let (tab, width) = closer_place(&k, SIZE.0 / SIZE.1, KEYBOARD.0);
        let top = 0.7 * SIZE.1 / SIZE.0 / 2.0;
        let height = width * TAB.1 as f32 / TAB.0 as f32;
        // It meets the edge, and the first key starts 15 pixels in from that.
        assert!((0.0..0.002).contains(&(top - (tab.pos.y - height / 2.0))) && tab.pos.x + width / 2.0 < 0.35);
    }
}
