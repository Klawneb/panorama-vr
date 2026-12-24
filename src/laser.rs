//! Each hand's laser, and the mouse pointer where it lands.
use crate::capture;
use crate::cursor::Shape;
use crate::interact::{Hand, Pose};
use crate::stats;
use crate::vr::{Overlay, Result, Vr};
use glam::{Mat3, Quat, Vec3};
use std::rc::Rc;
use windows::Win32::Graphics::Direct3D11::{ID3D11Device, ID3D11Texture2D};

const WIDTH: f32 = 0.003;
/// Width of an ordinary pointer's picture for each metre it's away, at normal size. The arrow fills about a third of it.
const POINTER: f32 = 0.04;
pub const TEXTURE: (u32, u32) = (4, 64);

pub struct Laser {
    beam: Overlay,
    pointer: Overlay,
    device: ID3D11Device,
    line: Option<ID3D11Texture2D>,
    /// What the pointer's showing: which one, and the step of its animation. Kept because SteamVR reads it.
    pub drawn: Option<(Rc<Shape>, usize)>,
    /// The beam and the pointer.
    shown: [bool; 2],
}

/// Where a laser ends, and the pointer to put there.
pub struct End {
    pub point: Vec3,
    pub normal: Vec3,
    /// Which way is up on what it's pointing at.
    pub up: Vec3,
    /// None while Windows is hiding it.
    pub shape: Option<Rc<Shape>>,
    /// 1 is normal.
    pub size: f32,
}

impl Laser {
    pub fn new(vr: &Vr, device: &ID3D11Device, hand: &str, reach: f32) -> Result<Laser> {
        let beam = vr.create_overlay(&format!("panorama.laser.{hand}"), "Panorama laser", 10, false)?;
        let pointer = vr.create_overlay(&format!("panorama.cursor.{hand}"), "Panorama cursor", 11, false)?;
        pointer.set_premultiplied()?;
        let mut laser = Laser { beam, pointer, device: device.clone(), line: None, drawn: None, shown: [false; 2] };
        laser.set_reach(reach)?;
        Ok(laser)
    }

    pub fn set_reach(&mut self, reach: f32) -> Result<()> {
        // The texture's top row is the end touching the screen.
        let line = capture::image(&self.device, TEXTURE.0, TEXTURE.1, |_, y| [255, 255, 255, laser_alpha(1.0 - y, reach)])
            .map_err(|e| e.to_string())?;
        self.beam.submit(&line)?;
        self.line = Some(line);
        Ok(())
    }

    pub fn update(&mut self, hand: &Hand, end: Option<End>, head: Vec3) -> Result<()> {
        let (Some(pose), Some(end)) = (hand.pose, end) else { return self.hide() };
        beam(&self.beam, pose.pos, end.point, head)?;
        if let Some(shape) = &end.shape {
            let frame = (stats::now() as f64 / 1e7 / shape.frame_seconds as f64) as usize % shape.frames.len();
            if !self.drawn.as_ref().is_some_and(|(s, f)| Rc::ptr_eq(s, shape) && *f == frame) {
                self.pointer.submit(&shape.frames[frame])?;
                self.drawn = Some((shape.clone(), frame));
            }
            let (pose, width) = pointer_place(&end, shape, head);
            self.pointer.set_width(width)?;
            self.pointer.set_transform(&pose.into())?;
        }
        self.show([true, end.shape.is_some()])
    }

    pub fn hide(&mut self) -> Result<()> {
        self.show([false; 2])
    }

    fn show(&mut self, want: [bool; 2]) -> Result<()> {
        for (i, overlay) in [self.beam, self.pointer].iter().enumerate() {
            if want[i] != self.shown[i] {
                if want[i] { overlay.show()? } else { overlay.hide()? }
                self.shown[i] = want[i];
            }
        }
        Ok(())
    }
}

/// Lies flat on what it's pointing at, the right way up for it, with its tip on the spot. Looks the same size at any
/// distance. Also gives its width.
fn pointer_place(end: &End, shape: &Shape, head: Vec3) -> (Pose, f32) {
    let away = head - end.point;
    let normal = if end.normal.dot(away) < 0.0 { -end.normal } else { end.normal }.normalize_or(Vec3::Z);
    let right = end.up.cross(normal).normalize_or(normal.any_orthonormal_vector());
    let up = normal.cross(right);
    let width = (away.length().clamp(0.2, 10.0) * POINTER * end.size * shape.scale).max(0.004);
    let middle = right * (0.5 - shape.hot.x) + up * (shape.hot.y - 0.5) * shape.tall;
    // Just off the surface, so it can't sink in.
    (Pose { pos: end.point + middle * width + normal * 0.002, rot: Quat::from_mat3(&Mat3::from_cols(right, up, normal)) }, width)
}

/// Brightest at the hand, fading all the way along to nothing at `reach`. `along` is 0 at the hand and 1 at the screen.
fn laser_alpha(along: f32, reach: f32) -> u8 {
    let left = (1.0 - along / reach.max(1e-3)).clamp(0.0, 1.0);
    (150.0 * left * left * (3.0 - 2.0 * left)) as u8
}

/// Stretches an overlay from one point to another, turned to face the viewer.
pub fn beam(overlay: &Overlay, from: Vec3, to: Vec3, head: Vec3) -> Result<()> {
    let length = from.distance(to).max(0.01);
    let along = (to - from) / length;
    let middle = (from + to) / 2.0;
    let side = along.cross(head - middle).normalize_or(along.any_orthonormal_vector());
    let rot = Quat::from_mat3(&Mat3::from_cols(side, along, side.cross(along)));
    let (w, h) = (TEXTURE.0 as f32, TEXTURE.1 as f32);
    overlay.set_width(WIDTH)?;
    overlay.set_texel_aspect(WIDTH * h / (w * length))?;
    overlay.set_transform(&Pose { pos: middle, rot }.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn laser_fades_steadily_and_stops_short() {
        let a: Vec<u8> = (0..=20).map(|i| laser_alpha(i as f32 / 20.0, 0.7)).collect();
        assert!(a[0] == 150 && a.windows(2).all(|w| w[1] <= w[0]));
        assert!(a[2] < 150 && a[7] > 60 && a[14..].iter().all(|v| *v == 0), "{a:?}");
        assert!((1..=20).all(|i| laser_alpha(i as f32 / 20.0, 0.0) == 0));
    }

    #[test]
    fn the_pointers_tip_is_on_the_spot_and_upright() {
        let shape = Rc::new(Shape { frames: Vec::new(), frame_seconds: 1.0, hot: glam::Vec2::new(0.2, 0.1), tall: 1.5, scale: 1.0 });
        let turn = Quat::from_rotation_y(0.6) * Quat::from_rotation_z(0.3);
        let end = End { point: Vec3::new(0.4, 1.2, -1.0), normal: turn * Vec3::Z, up: turn * Vec3::Y, shape: None, size: 1.0 };
        let head = end.point + turn * Vec3::new(0.1, 0.2, 1.5);
        let (pose, width) = pointer_place(&end, &shape, head);
        assert!(pose.rot.angle_between(turn) < 1e-3);
        // From the middle of the picture to its hot spot.
        let tip = pose.pos + pose.rot * Vec3::new(0.2 - 0.5, (0.5 - 0.1) * 1.5, 0.0) * width;
        assert!(tip.distance(end.point) < 0.0021, "{tip}");
        let (_, further) = pointer_place(&end, &shape, end.point + (head - end.point) * 2.0);
        assert!((further / width - 2.0).abs() < 1e-3);
    }
}
